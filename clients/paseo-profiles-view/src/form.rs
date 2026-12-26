//! The form for one profile. A drawer or a sheet is around it.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FocusHandle, Pixels, SharedString, Window, div,
    px,
};
use paseo_client::providers::Catalog;
use paseo_composer::models::Offer;
use paseo_composer::profiles::roster::Change;
use paseo_composer::profiles::{Field, Form, FormChoice, Look, Row, RowValue};
use paseo_composer_view::{ModelPicked, ModelPicker, draw_look};
use paseo_protocol::AgentProfile;
use paseo_ui::card::{Density, Detail, Room, card, detail_row, line, row, rows};
use paseo_ui::dropdown::dropdown;
use paseo_ui::form::{Chosen, State, WRONG, area, field, hint, labeled, labeled_with};
use paseo_ui::form::{lines_of, select};
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent};
use paseo_ui::names::{Name, Named};
use paseo_ui::picker::{Choice, Finds, Picker, PickerEvent};
use paseo_ui::popover::{Opens, Popover, PopoverEvent};
use paseo_ui::segments::{Segment, close_segments};
use paseo_ui::switch::switch;
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, icon};

use crate::look::{self, LookPicker};
use crate::names;
use crate::store::ProfileStore;

/// With more choices than this, there is a search.
const MANY: usize = 6;

/// The daemon has the profile now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved;

pub struct ProfileForm {
    form: Form,
    /// `None` for a new one.
    id: Option<String>,
    store: Rc<dyn ProfileStore>,
    providers: Option<Catalog>,
    name: Entity<TextField>,
    prompt: Entity<TextField>,
    notes: Entity<TextField>,
    models: Entity<ModelPicker>,
    modes: Entity<Picker<String>>,
    levels: Entity<Picker<String>>,
    look: Entity<Popover>,
    /// Of the options that have several values, by their keys.
    menus: BTreeMap<String, Entity<Menu<String>>>,
    problem: Option<SharedString>,
    is_saving: bool,
    is_unfolded: bool,
    /// What can have the keyboard around the form, from the inside out. A sheet is not among them.
    pub(crate) around: Vec<FocusHandle>,
}

impl EventEmitter<Saved> for ProfileForm {}

impl ProfileForm {
    /// Without a profile, it makes a new one.
    pub fn new(
        profile: Option<&AgentProfile>,
        providers: Option<Catalog>,
        store: Rc<dyn ProfileStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let form = match profile {
            Some(profile) => Form::edit(profile, providers.clone()),
            None => Form::add(providers.clone()),
        };
        let several = lines_of(3, cx);
        let mut text =
            |named, kind, text: &str| cx.new(|cx| written(named, kind, text, window, cx));
        let name = text((names::NAME, "Name", "UI work"), Kind::Line, form.name());
        let example = "Focus on layout, accessibility, and design tokens.";
        let named = (names::PROMPT, "System prompt", example);
        let prompt = text(named, several, form.system_prompt());
        let example = "Use for UI work — components, layout and design tokens.";
        let notes = text(
            (names::NOTES, "When to use", example),
            several,
            form.notes(),
        );
        for field in [&name, &prompt, &notes] {
            cx.subscribe_in(field, window, Self::hear_text).detach();
        }
        let models = cx.new(ModelPicker::new);
        cx.observe(&models, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&models, window, Self::hear_model).detach();
        let modes = "This provider has no modes to choose from";
        let modes = picker((names::MODES, "Mode", modes), Form::set_mode, cx);
        let levels = "This model has no thinking levels";
        let levels = picker((names::LEVELS, "Thinking", levels), Form::set_thinking, cx);
        let own = cx.weak_entity();
        let look = cx.new(|cx| {
            let make = move |_: &mut Window, cx: &mut Context<LookPicker>| {
                LookPicker::new(own.clone(), cx)
            };
            Popover::fitting(names::LOOK_POPOVER, "Icon", Opens::Below, make, cx)
        });
        cx.subscribe(&look, |_, _, _: &PopoverEvent, cx| cx.notify())
            .detach();
        let mut own = Self {
            form,
            id: profile.map(|profile| profile.id.clone()),
            store,
            providers,
            name,
            prompt,
            notes,
            models,
            modes,
            levels,
            look,
            menus: BTreeMap::new(),
            problem: None,
            is_saving: false,
            is_unfolded: false,
            around: vec![],
        };
        own.changed(cx);
        own
    }

    pub fn is_new(&self) -> bool {
        self.id.is_none()
    }

    /// Whether something would be lost without saving it.
    pub fn is_changed(&self) -> bool {
        self.form.is_changed()
    }

    /// Goes up with each change of the user.
    pub fn revision(&self) -> u32 {
        self.form.revision()
    }

    pub fn is_saving(&self) -> bool {
        self.is_saving
    }

    pub(crate) fn can_save(&self) -> bool {
        self.form.is_complete() && !self.is_saving
    }

    /// The name, or what the form does.
    pub(crate) fn title(&self) -> SharedString {
        let name = self.form.name().trim();
        if name.is_empty() {
            self.about().into()
        } else {
            name.to_owned().into()
        }
    }

    pub(crate) fn about(&self) -> &'static str {
        if self.is_new() {
            "Add agent profile"
        } else {
            "Edit agent profile"
        }
    }

    /// The provider and the model.
    pub(crate) fn subtitle(&self) -> SharedString {
        let parts = [self.form.provider_label(), self.form.model_label()];
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        if parts.is_empty() {
            "Select a model".into()
        } else {
            parts.join(" · ").into()
        }
    }

    pub(crate) fn look(&self) -> Look {
        self.form.look()
    }

    pub(crate) fn provider(&self) -> &str {
        self.form.provider()
    }

    /// What the daemon says about its providers now.
    pub fn follow(&mut self, providers: Option<Catalog>, cx: &mut Context<Self>) {
        if let Some(providers) = &providers {
            self.form.follow(providers.clone());
        }
        self.providers = providers;
        self.changed(cx);
    }

    /// Nobody answers any more what was asked.
    pub fn disconnected(&mut self) {
        self.form.disconnected();
    }

    fn hear_text(
        &mut self,
        field: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                if *field == self.name {
                    self.form.set_name(&text);
                } else if *field == self.prompt {
                    self.form.set_system_prompt(&text);
                } else {
                    self.form.set_notes(&text);
                }
            }
            TextFieldEvent::Focused | TextFieldEvent::Blurred => {}
            // Only the name has a single line.
            TextFieldEvent::Return => {
                let mut around = self.around.iter();
                match around.find(|around| around.contains_focused(window, cx)) {
                    Some(around) => around.focus(window, cx),
                    None => window.blur(cx),
                }
            }
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => return,
        }
        cx.notify();
    }

    fn hear_model(
        &mut self,
        _: &Entity<ModelPicker>,
        event: &ModelPicked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ModelPicked::Model { provider, model } => {
                let before = self.form.name().to_owned();
                self.form.pick_model(provider, model);
                let name = self.form.name();
                if name != before {
                    self.name
                        .update(cx, |field, cx| field.set_text(name, window, cx));
                }
                self.changed(cx);
            }
            ModelPicked::Retry(provider) => {
                let looked = self.store.look_again(provider, cx);
                let models = self.models.downgrade();
                cx.spawn(async move |_, cx| {
                    // What was found comes with the providers.
                    let _ = looked.await;
                    let _ = models.update(cx, ModelPicker::retried);
                })
                .detach();
            }
        }
    }

    pub(crate) fn change_look(
        &mut self,
        change: impl FnOnce(&mut Form),
        closes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(&mut self.form);
        if closes {
            self.look.update(cx, |look, cx| look.close(window, cx));
        }
        cx.notify();
    }

    /// Something other than a text is another one.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.ask(cx);
        let model = Some(self.form.model_id());
        let offer = Offer::all(self.providers.as_deref(), self.form.provider(), model);
        self.models.update(cx, |models, cx| models.show(offer, cx));
        let mode = self.form.mode();
        self.modes
            .update(cx, |modes, cx| offer_choices(modes, mode, names::mode, cx));
        let thinking = self.form.thinking();
        self.levels.update(cx, |levels, cx| {
            offer_choices(levels, thinking, names::level, cx);
        });
        self.fit_menus(cx);
        cx.notify();
    }

    fn fit_menus(&mut self, cx: &mut Context<Self>) {
        let options = self.form.options();
        self.menus
            .retain(|key, _| options.iter().any(|option| option.key == *key));
        for option in options {
            let RowValue::Select { chosen, choices } = option.value else {
                self.menus.remove(&option.key);
                continue;
            };
            let key = option.key;
            let entries = choices.into_iter().map(|choice| {
                let name = names::option_choice(&key, &choice.value);
                let is_chosen = choice.value == chosen;
                let item = Item::new(name, choice.label, choice.value);
                Entry::from(item.chosen(is_chosen))
            });
            let entries = entries.collect();
            let menu = self.menus.entry(key.clone()).or_insert_with(|| {
                let name = Name::of(names::option_control(&key).as_str(), "menu");
                let menu = cx.new(|cx| Menu::new(name, Opens::BelowAtEnd, cx).width(px(220.)));
                let own = key.clone();
                let hear =
                    move |form: &mut Self, _, event: &MenuEvent<String>, cx: &mut Context<Self>| {
                        if let MenuEvent::Chosen(value) = event {
                            form.form.set_option(&own, value.clone().into());
                            form.changed(cx);
                        } else {
                            cx.notify();
                        }
                    };
                cx.subscribe(&menu, hear).detach();
                menu
            });
            menu.update(cx, |menu, cx| menu.show(entries, cx));
        }
    }

    /// Asks the daemon for the options of what is chosen.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = self.form.question() else {
            return;
        };
        let answer = self.store.options(setup.clone(), cx);
        cx.spawn(async move |form, cx| {
            let answer = answer.await;
            // It may be closed.
            let _ = form.update(cx, |form, cx| {
                match answer {
                    Ok(told) => form.form.told(setup, told),
                    Err(_) => form.form.failed(setup),
                }
                form.changed(cx);
            });
        })
        .detach();
    }

    pub(crate) fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_saving {
            return;
        }
        let id = self.id.clone().unwrap_or_else(|| self.store.new_id());
        let Some(profile) = self.form.profile(id) else {
            return;
        };
        let change = if self.is_new() {
            Change::Add(profile)
        } else {
            Change::Replace(profile)
        };
        let saved = self.store.change(change, cx);
        self.problem = None;
        self.set_saving(true, cx);
        cx.spawn(async move |form, cx| {
            let saved = saved.await;
            let _ = form.update(cx, |form, cx| {
                form.set_saving(false, cx);
                match saved {
                    Ok(_) => cx.emit(Saved),
                    Err(why) => form.problem = Some(why.into()),
                }
            });
        })
        .detach();
    }

    fn set_saving(&mut self, is_saving: bool, cx: &mut Context<Self>) {
        self.is_saving = is_saving;
        for field in [&self.name, &self.prompt, &self.notes] {
            field.update(cx, |field, cx| field.set_disabled(is_saving, cx));
        }
        cx.notify();
    }

    const fn state(&self) -> State {
        State::disabled(self.is_saving)
    }

    fn model_field(
        &self,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let provider = self.form.provider();
        let is_chosen = !provider.is_empty();
        let glyph = is_chosen
            .then(|| draw_look(Look::default(), provider, icon::SM, cx.theme()).into_any_element());
        let label = self.form.model_label().or(self.form.provider_label());
        let label: SharedString = match label {
            Some(label) if is_chosen => label.to_owned().into(),
            _ => "Select a model".into(),
        };
        let chosen = Chosen {
            leading: glyph,
            text: label.clone(),
            is_placeholder: !is_chosen,
        };
        let is_open = self.models.read(cx).is_open(cx);
        let models = self.models.clone();
        let button = select(
            names::MODEL,
            spoken("Model", &label),
            chosen,
            is_open,
            self.is_saving,
            sizing,
            cx,
        )
        .on_click(Box::new(move |_, window, cx| {
            models.update(cx, |models, cx| models.toggle(window, cx));
        }));
        let field = below(button, self.models.clone());
        labeled("Model", field, None, window, cx).named(names::MODEL_FIELD)
    }

    /// The button for the look, which opens what there is to choose from.
    pub(crate) fn look_button(
        &self,
        shape: look::Shape,
        sizing: Sizing,
        cx: &Context<Self>,
    ) -> Div {
        let is_open = self.look.read(cx).is_open();
        let look = self.look.clone();
        let button = look::button(self, shape, is_open, sizing, cx).on_click(Box::new(
            move |_, window, cx| look.update(cx, |look, cx| look.toggle(window, cx)),
        ));
        below(button, self.look.clone())
    }

    fn name_field(
        &self,
        has_look: bool,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let frame = Name::of(names::NAME.as_str(), "frame");
        let name = field(frame, &self.name, self.state(), sizing, window, cx);
        let look = has_look.then(|| self.look_button(look::Shape::Field, sizing, cx).flex_none());
        let line = div().flex().items_center().gap_2().children(look);
        let line = line.child(div().flex_1().min_w_0().child(name));
        labeled("Name", line, None, window, cx).named(names::NAME_FIELD)
    }

    fn choice_field(
        &self,
        what: &Which,
        field: Field,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let is_chosen = field.label().is_some();
        let text: SharedString = field.label().unwrap_or(what.label).to_owned().into();
        let list = match what.kind {
            ChoiceKind::Mode => &self.modes,
            ChoiceKind::Thinking => &self.levels,
        };
        let spoken = if is_chosen {
            spoken(what.label, &text)
        } else {
            what.label.into()
        };
        let chosen = Chosen {
            leading: None,
            text,
            is_placeholder: !is_chosen,
        };
        let is_open = list.read(cx).is_open();
        let opened = list.clone();
        let trigger = what.trigger.clone();
        let button = select(trigger, spoken, chosen, is_open, self.is_saving, sizing, cx).on_click(
            Box::new(move |_, window, cx| {
                opened.update(cx, |list, cx| list.toggle(window, cx));
            }),
        );
        let own = field.chosen.as_ref();
        let own = field.choices.iter().find(|choice| Some(&choice.id) == own);
        let about = own.and_then(|choice| choice.description.clone());
        let about = about.filter(|about| !about.is_empty());
        let about = about.map(|about| hint(what.hint.clone(), about, cx));
        labeled(what.label, below(button, list.clone()), None, window, cx)
            .children(about)
            .named(what.field.clone())
            .into_any_element()
    }

    fn thinking_field(
        &self,
        field: Field,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if !field.is_short() {
            return self.choice_field(&THINKING, field, sizing, window, cx);
        }
        let segments = field.choices.iter().map(|choice| {
            let id = choice.id.clone();
            Segment {
                name: names::level(&id),
                label: choice.label.clone().into(),
                icon: None,
                is_selected: field.chosen.as_ref() == Some(&id),
                why_not: None,
                tooltip: None,
                is_disabled: self.is_saving,
                on_choose: Box::new(cx.listener(move |form, _, _, cx| {
                    form.form.set_thinking(&id);
                    form.changed(cx);
                })),
            }
        });
        let segments = close_segments(names::THINKING, segments, sizing, window, cx);
        let segments = div().flex().child(segments);
        labeled("Thinking", segments, None, window, cx)
            .named(names::THINKING_FIELD)
            .into_any_element()
    }

    fn text_area(
        &self,
        (label, about): (&'static str, &'static str),
        (own, field, hint_name): (Name, Name, Name),
        text: &Entity<TextField>,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let frame = Name::of(field.as_str(), "frame");
        let area = area(frame, text, self.state(), sizing, window, cx).min_h(px(80.));
        labeled(label, area, None, window, cx)
            .child(hint(hint_name, about, cx))
            .named(own)
            .into_any_element()
    }

    fn option(
        &self,
        option: Row,
        is_disabled: bool,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Row {
            key,
            label,
            description,
            value,
        } = option;
        let name = names::option_control(&key);
        let control = match value {
            RowValue::Toggle(is_on) => {
                let own = key.clone();
                let turn = (!is_disabled).then(|| {
                    Box::new(cx.listener(move |form, _, _, cx| {
                        form.form.set_option(&own, (!is_on).into());
                        form.changed(cx);
                    })) as _
                });
                let label = label.clone();
                switch(name, label, is_on, turn, sizing, window, cx).into_any_element()
            }
            RowValue::Select { chosen, choices } => {
                let known = choices.iter().find(|choice| choice.value == chosen);
                let text = known.map_or_else(|| chosen.clone(), |choice| choice.label.clone());
                let spoken = format!("{label}: {text}");
                let button = dropdown(name, spoken, text, sizing, window, cx);
                let button = button.disabled(is_disabled);
                match self.menus.get(&key).cloned() {
                    Some(menu) => {
                        let opened = menu.clone();
                        let button = button.on_click(Box::new(move |_, window, cx| {
                            opened.update(cx, |menu, cx| menu.toggle(window, cx));
                        }));
                        below(button, menu).into_any_element()
                    }
                    None => button.into_any_element(),
                }
            }
        };
        let texts = (label.into(), description.map(Into::into));
        let control = (control, Room::Own);
        row(texts, control, sizing, cx.theme(), window)
            .named(names::option(&key))
            .into_any_element()
    }

    fn options(
        &self,
        options: Vec<Row>,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_waiting = self.form.is_waiting();
        let is_disabled = is_waiting || self.is_saving;
        let all: Vec<_> = options
            .into_iter()
            .map(|option| self.option(option, is_disabled, sizing, window, cx))
            .collect();
        let theme = cx.theme();
        let card = rows(all, theme).named(names::OPTIONS);
        let card = div().when(is_waiting, |card| card.opacity(0.5)).child(card);
        let muted = theme.colors.foreground_muted;
        let waits =
            is_waiting.then(|| spinner_of(names::WAITING, icon::SM, muted).into_any_element());
        let label: SharedString = match self.form.provider_label() {
            Some(provider) => format!("{provider} options").into(),
            None => "Features".into(),
        };
        labeled_with(label, waits, card, None, window, cx)
            .named(names::OPTIONS_FIELD)
            .into_any_element()
    }

    /// All but the model and the name.
    fn more(&self, sizing: Sizing, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mode = Some(self.form.mode()).filter(Field::is_shown);
        let mode = mode.map(|field| self.choice_field(&MODE, field, sizing, window, cx));
        let thinking = Some(self.form.thinking()).filter(Field::is_shown);
        let thinking = thinking.map(|field| self.thinking_field(field, sizing, window, cx));
        let texts = ("System prompt", "Applies to new agents only");
        let named = (names::PROMPT_FIELD, names::PROMPT, names::PROMPT_HINT);
        let prompt = self.text_area(texts, named, &self.prompt, sizing, window, cx);
        let texts = ("When to use", "Tells agents when to pick this profile");
        let named = (names::NOTES_FIELD, names::NOTES, names::NOTES_HINT);
        let notes = self.text_area(texts, named, &self.notes, sizing, window, cx);
        let options = Some(self.form.options()).filter(|options| !options.is_empty());
        let options = options.map(|options| self.options(options, sizing, window, cx));
        let texts = [prompt, notes];
        let all = mode.into_iter().chain(thinking).chain(texts);
        all.chain(options).collect()
    }

    /// The fields. `has_look` is for one that has no other place for the look. One that folds shows
    /// only the most important fields at first.
    pub(crate) fn fields(
        &self,
        has_look: bool,
        folds: bool,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let model = self.model_field(sizing, window, cx);
        let name = self.name_field(has_look, sizing, window, cx);
        let fields = column().child(model).child(name);
        let fields = if folds {
            fields.child(self.folded(sizing, window, cx))
        } else {
            fields.children(self.more(sizing, window, cx))
        };
        let size = cx.theme().font_sizes.sm;
        let problem = self.problem.clone().map(|why| {
            div()
                .named(names::PROBLEM)
                .text_size(size)
                .line_height(line(size, window))
                .text_color(WRONG)
                .child(why)
        });
        fields.children(problem)
    }

    fn folded(&self, sizing: Sizing, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let more = self.is_unfolded.then(|| self.more(sizing, window, cx));
        let turn = cx.listener(|form, _, _, cx| {
            form.is_unfolded = !form.is_unfolded;
            cx.notify();
        });
        let summary = Some(self.form.summary()).filter(|summary| !summary.is_empty());
        let theme = cx.theme();
        let detail = Detail {
            label: "Customize settings".into(),
            summary: summary.map(Into::into),
            is_open: more.is_some(),
            ..Detail::default()
        };
        let turn = Some(Box::new(turn) as _);
        let density = Density::Page(sizing);
        let row = detail_row(
            names::CUSTOMIZE_TOGGLE,
            detail,
            turn,
            density,
            theme,
            window,
        );
        let row = paseo_ui::card::round(row, (true, more.is_none()));
        let line = theme.colors.border;
        let more = more.map(|more| {
            let fields = column().p_4().children(more);
            div().border_t_1().border_color(line).child(fields)
        });
        let own = div().named(names::CUSTOMIZE).child(row).children(more);
        card(theme).child(own)
    }
}

/// A field with this text in it, and with an example while it is empty.
fn written(
    (name, label, example): (Name, &'static str, &'static str),
    kind: Kind,
    text: &str,
    window: &mut Window,
    cx: &mut Context<TextField>,
) -> TextField {
    let mut field = TextField::new(name, label, kind, window, cx).clear_placeholder();
    field.set_placeholder(example, cx);
    field.set_text(text, window, cx);
    field
}

#[derive(Clone, Copy)]
enum ChoiceKind {
    Mode,
    Thinking,
}

/// One of the two fields that open a list.
struct Which {
    kind: ChoiceKind,
    label: &'static str,
    field: Name,
    trigger: Name,
    hint: Name,
}

static MODE: Which = Which {
    kind: ChoiceKind::Mode,
    label: "Mode",
    field: names::MODE_FIELD,
    trigger: names::MODE,
    hint: names::MODE_HINT,
};

static THINKING: Which = Which {
    kind: ChoiceKind::Thinking,
    label: "Thinking",
    field: names::THINKING_FIELD,
    trigger: names::THINKING,
    hint: names::THINKING_HINT,
};

/// What a screen reader calls a field with something chosen.
fn spoken(label: &str, chosen: &str) -> SharedString {
    format!("{label} ({chosen})").into()
}

const GAP: Pixels = px(16.);

fn column() -> Div {
    div().flex().flex_col().gap(GAP)
}

/// A button with what it opens, which needs its place.
fn below(button: impl IntoElement, opens: impl IntoElement) -> Div {
    div().relative().child(button).child(opens)
}

fn picker(
    (name, title, nothing): (Name, &'static str, &'static str),
    set: fn(&mut Form, &str),
    cx: &mut Context<ProfileForm>,
) -> Entity<Picker<String>> {
    let picker: Entity<Picker<String>> =
        cx.new(|cx| Picker::new(name, title, Opens::Below, cx).nothing_found(nothing));
    cx.subscribe(&picker, move |form: &mut ProfileForm, _, event, cx| {
        if let PickerEvent::Picked(id) = event {
            set(&mut form.form, id);
            form.changed(cx);
        } else {
            cx.notify();
        }
    })
    .detach();
    picker
}

fn offer_choices(
    picker: &mut Picker<String>,
    field: Field,
    named: fn(&str) -> Name,
    cx: &mut Context<Picker<String>>,
) {
    let has_search = field.choices.len() > MANY;
    picker.set_search(has_search.then(|| ("Search...".into(), Finds::BestFirst)));
    let choices = field.choices.into_iter().map(|choice: FormChoice| {
        let own = Choice::new(choice.id.clone(), choice.label).named(named(&choice.id));
        match choice.description {
            Some(about) => own.description(about),
            None => own,
        }
    });
    picker.show(choices.collect(), field.chosen, cx);
}
