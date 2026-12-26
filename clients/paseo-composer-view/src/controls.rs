//! The buttons for what the user can choose for the agent: its model, how much it thinks, its mode
//! and the options of its provider.

mod button;
mod gathered;
pub(crate) mod look;
mod model_picker;
mod models;
mod profiles;
mod rows;
mod sheet;

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, Pixels, SharedString, WeakEntity, Window, canvas, div, px,
};
use paseo_client::directory::Choice;
use paseo_composer::controls::{
    Controls, Density, Presentation, Room, SelectOption, Shape, density, short_model_label,
    thinking_fits,
};
use paseo_composer::models::Offer;
use paseo_shortcuts::Action;
use paseo_ui::control::Press;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::picker::{self, Finds, Opens, Picker, PickerEvent};
use paseo_ui::pointer::Pointer;
use paseo_ui::popover::{Popover, PopoverEvent};
use paseo_ui::sheet::Done;
use paseo_ui::shell::Shell;
use paseo_ui::theme::ActiveTheme;

use self::button::Button;
pub(crate) use self::button::tooltip;
pub use self::button::{mode_icon, option_icon};
use self::gathered::Gathered;
pub use self::model_picker::{ModelPicked, ModelPicker};
use self::models::{ModelList, size_for};
pub use self::profiles::ProfileAct;
use self::sheet::Sheet;
use crate::names;
use crate::sizes::Sizes;

/// With more levels than this there is a search.
const FEW_LEVELS: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RowEvent {
    Pick {
        provider: String,
        model: String,
    },
    Choose(Choice),
    Profile(ProfileAct),
    /// Look again whether this provider works.
    Retry(String),
    /// The user is done here, and goes on writing.
    Done,
}

/// What a list or a sheet asks of the one that opened it.
pub(crate) enum Asked {
    Pick {
        provider: String,
        model: String,
    },
    Choose(Choice),
    Profile(ProfileAct),
    /// Look again whether this provider works.
    Retry(String),
    CloseList,
    /// The sheet begins to leave.
    SheetLeft,
}

/// It does nothing once that one is gone.
pub(crate) type Hear = Rc<dyn Fn(Asked, &mut Window, &mut App)>;

/// By the IDs of what can be picked.
type List = Entity<Picker<String>>;

fn list(
    (name, title): (Name, &str),
    refine: impl FnOnce(Picker<String>) -> Picker<String>,
    choice: impl Fn(String) -> Choice + 'static,
    cx: &mut Context<Row>,
) -> List {
    let list = cx.new(|cx| refine(Picker::new(name, title.to_owned(), Opens::Above, cx)));
    let hear = move |_: &mut Row, _: List, event: &PickerEvent<String>, cx: &mut Context<Row>| {
        match event {
            PickerEvent::Opened => {}
            PickerEvent::Picked(id) => cx.emit(RowEvent::Choose(choice(id.clone()))),
            PickerEvent::Closed => cx.emit(RowEvent::Done),
        }
        cx.notify();
    };
    cx.subscribe(&list, hear).detach();
    list
}

/// The buttons in a row. They fold together as it gets narrower.
pub(crate) struct Row {
    controls: Option<Controls>,
    is_connected: bool,
    /// How wide it was drawn.
    width: Option<f32>,
    /// All is behind the model, whatever has room.
    is_narrow: bool,
    density: Density,
    models: Entity<Popover>,
    /// What is in it while it is open.
    model_list: WeakEntity<ModelList>,
    /// What is open while the buttons are folded.
    sheet: Option<WeakEntity<Sheet>>,
    /// The options that have no room of their own, while they are open.
    gathered: Option<WeakEntity<Gathered>>,
    /// The daemon looks at a provider again.
    is_retrying: bool,
    levels: List,
    modes: List,
    /// By the keys of the options that have a list.
    options: BTreeMap<String, List>,
}

impl EventEmitter<RowEvent> for Row {}

impl Row {
    pub(crate) fn new(
        controls: Option<Controls>,
        is_connected: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let levels = |list: Picker<_>| list.least_width(px(200.));
        let modes = |list: Picker<_>| {
            let list = list.search("Search modes...", Finds::InOrder);
            list.least_width(px(260.))
        };
        let mut row = Self {
            controls: None,
            is_connected,
            width: None,
            is_narrow: false,
            density: Density::default(),
            models: Self::models(cx),
            model_list: WeakEntity::new_invalid(),
            sheet: None,
            gathered: None,
            is_retrying: false,
            levels: list((names::LEVELS, "Thinking"), levels, Choice::Thinking, cx),
            modes: list((names::MODES, "Mode"), modes, Choice::Mode, cx),
            options: BTreeMap::new(),
        };
        row.show(controls, is_connected, cx);
        row
    }

    fn models(cx: &mut Context<Self>) -> Entity<Popover> {
        let row = cx.weak_entity();
        let make = move |window: &mut Window, cx: &mut Context<ModelList>| {
            let list = cx.weak_entity();
            let now = row.update(cx, |row, _| {
                row.model_list = list;
                let offer = row
                    .controls
                    .as_ref()
                    .map(|controls| controls.models.clone());
                (offer.unwrap_or_default(), row.is_retrying)
            });
            // The row has the box that it is in.
            let (offer, is_retrying) = now.unwrap_or_default();
            ModelList::new(offer, is_retrying, Self::hears(row.clone()), window, cx)
        };
        let size = size_for(&Offer::default());
        let models = cx.new(|cx| Popover::new(names::MODEL_BOX, Opens::Above, size, make, cx));
        let hear =
            |_: &mut Self, _: Entity<Popover>, event: &PopoverEvent, cx: &mut Context<Self>| {
                if *event == PopoverEvent::Closed {
                    cx.emit(RowEvent::Done);
                }
                cx.notify();
            };
        cx.subscribe(&models, hear).detach();
        models
    }

    pub(crate) fn set_narrow(&mut self, is_narrow: bool, cx: &mut Context<Self>) {
        if self.is_narrow != is_narrow {
            self.is_narrow = is_narrow;
            cx.notify();
        }
    }

    const fn densest(&self) -> Density {
        if self.is_narrow {
            Density::Compact
        } else {
            Density::Full
        }
    }

    /// The list of models, if it can open.
    pub(crate) fn list_of_models(&self) -> Option<Entity<Popover>> {
        let is_there = self.is_connected && !self.density.presentation().folds;
        let is_there = is_there && self.controls.is_some();
        is_there.then(|| self.models.clone())
    }

    /// Whether all is behind the button of the model.
    pub(crate) fn is_folded(&self) -> bool {
        let is_there = self.is_connected && self.controls.is_some();
        is_there && self.density.presentation().folds
    }

    /// Whether the list of models is to see, or the sheet that has it too.
    pub(crate) fn has_open_models(&self, cx: &App) -> bool {
        self.sheet.is_some() || self.models.read(cx).is_open()
    }

    /// The list of models. The sheet has it instead if all is folded.
    pub(crate) fn models_outside_sheet(&self) -> Option<Entity<Popover>> {
        let is_in_sheet = self.is_folded() || self.sheet.is_some();
        (!is_in_sheet).then(|| self.models.clone())
    }

    /// Opens or closes the sheet with all controls.
    pub(crate) fn toggle_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_some() {
            self.close_sheet(cx);
            return;
        }
        let shell = window.root::<Shell>().flatten();
        let (Some(shell), Some(controls)) = (shell, self.controls.clone()) else {
            return;
        };
        if Pointer::of(cx).is_finger() {
            // The keyboard of the phone leaves, and does not come back when the sheet has left.
            window.blur(cx);
        }
        let (row, is_retrying) = (cx.entity(), self.is_retrying);
        let hear = Self::hears(row.downgrade());
        let sheet = cx.new(|cx| Sheet::new(controls, is_retrying, &row, hear, cx));
        self.sheet = Some(sheet.downgrade());
        shell.update(cx, |shell, cx| {
            shell.open_sheet(names::SHEET, sheet, window, cx);
        });
        cx.notify();
    }

    fn close_sheet(&self, cx: &mut Context<Self>) {
        if let Some(sheet) = &self.sheet {
            // It tells when it leaves.
            let _ = sheet.update(cx, |_, cx| cx.emit(Done));
        }
    }

    /// The sheet begins to leave.
    fn sheet_left(&mut self, cx: &mut Context<Self>) {
        self.sheet = None;
        cx.emit(RowEvent::Done);
        cx.notify();
    }

    /// Opens the sheet with the options that have no room in the row.
    fn open_gathered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = window.root::<Shell>().flatten();
        let (Some(shell), Some(controls), None) = (shell, &self.controls, &self.gathered) else {
            return;
        };
        let row = cx.entity();
        let sheet = cx.new(|cx| Gathered::new(controls, &row, cx));
        self.gathered = Some(sheet.downgrade());
        if Pointer::of(cx).is_finger() {
            window.blur(cx);
        }
        shell.update(cx, |shell, cx| {
            shell.open_sheet(names::GATHERED, sheet, window, cx);
        });
        cx.notify();
    }

    fn close_gathered(&self, cx: &mut Context<Self>) {
        if let Some(gathered) = &self.gathered {
            let _ = gathered.update(cx, |_, cx| cx.emit(Done));
        }
    }

    fn gathered_left(&mut self, cx: &mut Context<Self>) {
        self.gathered = None;
        cx.emit(RowEvent::Done);
        cx.notify();
    }

    fn hears(row: WeakEntity<Self>) -> Hear {
        Rc::new(move |asked, window, cx| {
            let _ = row.update(cx, |row, cx| row.hear(asked, window, cx));
        })
    }

    fn hear(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<Self>) {
        match asked {
            Asked::Pick { provider, model } => cx.emit(RowEvent::Pick { provider, model }),
            Asked::Choose(choice) => cx.emit(RowEvent::Choose(choice)),
            Asked::Profile(act) => cx.emit(RowEvent::Profile(act)),
            Asked::Retry(provider) => {
                self.is_retrying = true;
                cx.emit(RowEvent::Retry(provider));
            }
            Asked::CloseList => self
                .models
                .update(cx, |models, cx| models.close(window, cx)),
            Asked::SheetLeft => self.sheet_left(cx),
        }
    }

    /// The daemon has looked again.
    pub(crate) fn retried(&mut self, cx: &mut Context<Self>) {
        self.is_retrying = false;
        if let Some(controls) = &self.controls {
            self.show_models(controls, cx);
            self.show_sheet(controls, cx);
        }
    }

    fn show_sheet(&self, controls: &Controls, cx: &mut Context<Self>) {
        let (is_connected, is_retrying) = (self.is_connected, self.is_retrying);
        if let Some(sheet) = &self.sheet {
            // It is only there while it is open.
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.show(controls.clone(), is_connected, is_retrying, cx);
            });
        }
        if let Some(gathered) = &self.gathered {
            let _ = gathered.update(cx, |gathered, cx| gathered.show(controls, is_connected, cx));
        }
    }

    pub(crate) fn show(
        &mut self,
        controls: Option<Controls>,
        is_connected: bool,
        cx: &mut Context<Self>,
    ) {
        if self.controls == controls && self.is_connected == is_connected {
            return;
        }
        self.is_connected = is_connected;
        if let Some(controls) = &controls {
            self.show_models(controls, cx);
            self.show_levels(controls, cx);
            self.show_modes(controls, cx);
            self.show_options(controls, cx);
            self.show_sheet(controls, cx);
        } else {
            self.close_sheet(cx);
            self.close_gathered(cx);
        }
        self.controls = controls;
        cx.notify();
    }

    fn show_models(&self, controls: &Controls, cx: &mut Context<Self>) {
        let offer = &controls.models;
        self.models
            .update(cx, |models, cx| models.set_size(size_for(offer), cx));
        // It is only there while the list is open.
        let _ = self.model_list.update(cx, |list, cx| {
            list.show(offer.clone(), self.is_retrying, cx);
        });
    }

    fn show_levels(&self, controls: &Controls, cx: &mut Context<Self>) {
        let levels = &controls.chosen.levels;
        let choices = levels.iter().map(|level| {
            let choice = picker::Choice::new(level.id.clone(), level.label.clone());
            choice.icon(Icon::Brain)
        });
        let is_known = |id: &&String| levels.iter().any(|level| level.id == **id);
        let chosen = controls.chosen.level.as_ref().filter(is_known);
        let chosen = chosen.or(levels.first().map(|level| &level.id));
        let search = levels.len() > FEW_LEVELS;
        let search = search.then(|| ("Search...".into(), Finds::BestFirst));
        self.levels.update(cx, |list, cx| {
            list.set_search(search);
            list.show(choices.collect(), chosen.cloned(), cx);
        });
    }

    fn show_modes(&self, controls: &Controls, cx: &mut Context<Self>) {
        let choices = controls.modes.iter().map(|mode| {
            let choice = picker::Choice::new(mode.id.clone(), mode.label.clone());
            choice.icon(mode_icon(mode.sign))
        });
        let chosen = controls.mode().map(|mode| mode.id.clone());
        self.modes
            .update(cx, |list, cx| list.show(choices.collect(), chosen, cx));
    }

    fn show_options(&mut self, controls: &Controls, cx: &mut Context<Self>) {
        let selects = || {
            controls.options.iter().filter_map(|option| match option {
                Shape::Select(option) => Some(option),
                Shape::Toggle(_) => None,
            })
        };
        self.options
            .retain(|key, _| selects().any(|option| option.key == *key));
        for option in selects() {
            let own = if let Some(own) = self.options.get(&option.key) {
                own.clone()
            } else {
                let name = Name::of(names::OPTION_CHOICES.as_str(), &option.key);
                let key = option.key.clone();
                let choose = move |id: String| Choice::Option(key.clone(), id.into());
                let own = list((name, &option.label), |list| list, choose, cx);
                self.options.insert(option.key.clone(), own.clone());
                own
            };
            own.update(cx, |list, cx| {
                list.show(choices_of(option), option.chosen.clone(), cx);
            });
        }
    }

    /// Takes over how wide it was drawn, and folds or unfolds.
    fn fit(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(controls) = &self.controls else {
            return;
        };
        let (least, sizes) = (self.densest(), Sizes::now(window, cx));
        let next = density(width, self.density, least, &controls.parts(), room(sizes));
        if self.width == Some(width) && self.density == next {
            return;
        }
        let (before, after) = (self.density.presentation(), next.presentation());
        self.width = Some(width);
        self.density = next;
        // What was open belongs to a button that is gone.
        if before.folds != after.folds {
            self.models
                .update(cx, |models, cx| models.close(window, cx));
            for list in [&self.levels, &self.modes] {
                list.update(cx, |list, cx| list.close(window, cx));
            }
            self.close_sheet(cx);
        }
        if before.gathers_options != after.gathers_options || after.folds {
            self.close_gathered(cx);
            for list in self.options.values() {
                list.update(cx, |list, cx| list.close(window, cx));
            }
        }
        cx.notify();
    }

    /// The buttons to draw, and what a press on them does.
    fn buttons(
        &self,
        controls: &Controls,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<(Button, Option<Press>)> {
        let shown = self.density.max(self.densest()).presentation();
        if shown.folds {
            let has_level = shown.thinking && level_fits(controls, self.width, window, cx);
            let model = Button {
                is_open: self.sheet.is_some(),
                ..model(controls, shown, has_level)
            };
            let press = cx.listener(|own, _, window, cx| own.toggle_sheet(window, cx));
            return vec![(model, Some(Box::new(press)))];
        }
        let model = Button {
            is_open: self.models.read(cx).is_open(),
            opens: Some(self.models.clone().into_any_element()),
            ..model(controls, shown, false)
        };
        let models = self.models.clone();
        let press: Press = Box::new(move |_, window, cx| {
            models.update(cx, |models, cx| models.toggle(window, cx));
        });
        let model = Some((model, Some(press)));
        let level = thinking(controls, shown).map(|button| opening(button, &self.levels, cx));
        let mode = mode(controls, shown).map(|button| opening(button, &self.modes, cx));
        let mut buttons: Vec<_> = model.into_iter().chain(level).chain(mode).collect();
        if !shown.gathers_options {
            let all = controls.options.iter();
            buttons.extend(all.map(|shape| match shape {
                Shape::Toggle(toggle) => {
                    let choice = Choice::Option(toggle.key.clone(), (!toggle.is_on).into());
                    let press = cx.listener(move |_, _, _, cx| {
                        cx.emit(RowEvent::Choose(choice.clone()));
                        cx.emit(RowEvent::Done);
                    });
                    (option(shape), Some(Box::new(press) as Press))
                }
                Shape::Select(select) => opening(option(shape), &self.options[&select.key], cx),
            }));
        } else if !controls.options.is_empty() {
            let press = cx.listener(|own, _, window, cx| own.open_gathered(window, cx));
            buttons.push((options(), Some(Box::new(press))));
        }
        buttons
    }

    /// Hears how wide the row is.
    fn measure(cx: &Context<Self>) -> impl IntoElement + use<> {
        let own = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                // It counts from the next frame on, because this one is being drawn.
                window.defer(cx, move |window, cx| {
                    let _ = own.update(cx, |own, cx| own.fit(bounds.size.width.into(), window, cx));
                });
            },
            |_, (), _, _| {},
        );
        measure.absolute().size_full()
    }
}

impl Render for Row {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizes = Sizes::now(window, cx);
        let controls = self.controls.as_ref();
        let buttons = controls.map(|controls| self.buttons(controls, window, cx));
        let buttons = buttons.into_iter().flatten().map(|(button, press)| {
            let button = button.draw(!self.is_connected, sizes, window, cx);
            match press {
                Some(press) => button.on_click(press),
                None => button,
            }
        });
        // What does not fit is cut off.
        let row = div()
            .size_full()
            .flex()
            .items_center()
            .gap(sizes.gap)
            .overflow_hidden()
            .children(buttons);
        div()
            .named(names::CONTROLS)
            .relative()
            .flex_1()
            .min_w_0()
            .h(sizes.row)
            .child(Self::measure(cx))
            .child(row)
    }
}

fn choices_of(option: &SelectOption) -> Vec<picker::Choice<String>> {
    let choices = option.choices.iter().map(|choice| {
        let own = picker::Choice::new(choice.value.clone(), choice.label.clone());
        match &choice.description {
            Some(description) => own.description(description.clone()),
            None => own,
        }
    });
    choices.collect()
}

fn room(sizes: Sizes) -> Room {
    Room {
        button: sizes.disc.into(),
        icon: sizes.glyph.into(),
        gap: sizes.gap.into(),
    }
}

/// Lets a button open a list.
fn opening(button: Button, list: &List, cx: &App) -> (Button, Option<Press>) {
    let button = Button {
        is_open: list.read(cx).is_open(),
        opens: Some(list.clone().into_any_element()),
        ..button
    };
    let list = list.clone();
    let press: Press = Box::new(move |_, window, cx| {
        list.update(cx, |list, cx| list.toggle(window, cx));
    });
    (button, Some(press))
}

fn model(controls: &Controls, shown: Presentation, has_level: bool) -> Button {
    let text = shown.model.then(|| short_model_label(&controls.model));
    let level = controls.chosen.level_name().filter(|_| has_level);
    Button {
        name: names::MODEL,
        label: format!("Select model ({})", controls.model).into(),
        tooltip: Some(tooltip("Change model").shortcut(Action::ToggleModels)),
        icon: controls
            .has_provider
            .then(|| Icon::of_provider(&controls.models.provider)),
        highlight: None,
        text: text.map(|text| text.to_owned().into()),
        more: level.map(|level| level.to_owned().into()),
        has_arrow: shown.arrows,
        is_open: false,
        opens: None,
    }
}

fn thinking(controls: &Controls, shown: Presentation) -> Option<Button> {
    let level: SharedString = controls.chosen.level_name()?.to_owned().into();
    let hint = tooltip("Thinking mode");
    Some(Button {
        name: names::THINKING,
        label: format!("Select thinking option ({level})").into(),
        tooltip: Some(match controls.next_level() {
            Some(_) => hint.shortcut(Action::NextEffort),
            None => hint,
        }),
        icon: Some(Icon::Brain),
        highlight: None,
        text: shown.thinking.then_some(level),
        more: None,
        has_arrow: shown.arrows,
        is_open: false,
        opens: None,
    })
}

fn mode(controls: &Controls, shown: Presentation) -> Option<Button> {
    let mode = controls.mode()?;
    let label: SharedString = mode.label.clone().into();
    let hint = tooltip("Change mode");
    Some(Button {
        name: names::MODE,
        label: format!("Select agent mode ({label})").into(),
        tooltip: Some(match controls.next_mode() {
            Some(_) => hint.shortcut(Action::NextMode),
            None => hint,
        }),
        icon: Some(mode_icon(mode.sign)),
        highlight: None,
        text: shown.mode.then_some(label),
        more: None,
        has_arrow: shown.arrows,
        is_open: false,
        opens: None,
    })
}

fn option(option: &Shape) -> Button {
    let (hint, icon, text) = match option {
        Shape::Toggle(option) => (&option.tooltip, &option.icon, None),
        Shape::Select(option) => {
            let text = (!option.is_icon).then(|| option.name().to_owned().into());
            (&option.tooltip, &option.icon, text)
        }
    };
    Button {
        name: names::option(option.key()),
        label: hint.clone().into(),
        tooltip: Some(tooltip(hint.clone())),
        icon: Some(option_icon(icon.as_deref())),
        highlight: option.highlight(),
        text,
        more: None,
        has_arrow: false,
        is_open: false,
        opens: None,
    }
}

/// All options behind one button.
fn options() -> Button {
    Button {
        name: names::OPTIONS,
        label: "Open agent features".into(),
        tooltip: None,
        icon: Some(Icon::Sliders),
        highlight: None,
        text: None,
        more: None,
        has_arrow: false,
        is_open: false,
        opens: None,
    }
}

fn text_width(text: &str, window: &Window, cx: &App) -> Pixels {
    let run = window.text_style().to_run(text.len());
    let size = cx.theme().font_sizes.base;
    let line = window
        .text_system()
        .shape_line(text.to_owned().into(), size, &[run], None);
    line.width()
}

/// Whether the level of thinking has room beside the whole name of the model.
fn level_fits(controls: &Controls, width: Option<f32>, window: &Window, cx: &App) -> bool {
    let (Some(level), Some(width)) = (controls.chosen.level_name(), width) else {
        return false;
    };
    let sizes = Sizes::now(window, cx);
    let gap = px(4.);
    let texts = [short_model_label(&controls.model), level];
    let texts = texts.map(|text| gap + text_width(text, window, cx));
    let full = px(16.) + sizes.glyph + texts[0] + texts[1];
    thinking_fits(width, full.into())
}
