//! The AI providers of a host: a list of all, and a page for each with its models.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, Role, SharedString, Stateful, Subscription,
    Task, Toggled, WeakEntity, Window, div, px,
};
use jiff::{Timestamp, Zoned};
use paseo_settings::host::{Change, HostSettings};
use paseo_settings::providers::{
    Choices, Chosen, Lists, Model, Provider, ProviderChange, Status, Summary, UNKNOWN, count_shown,
    shown_first, toggled,
};
use paseo_text_match::{Leniency, Search, Text};
use paseo_ui::ago::ago;
use paseo_ui::alert::{Alert, Kind, Size};
use paseo_ui::button::{Place, icon_button};
use paseo_ui::card::{
    Beside, Density, Detail, Hint, Room, card, detail_row, line, round, row, rows, section,
    section_with, text_name,
};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::form::filter;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::pulsing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::shell::Shell;
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{self, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::toast::{self, Toast};
use paseo_ui::{color::Color, font};

use crate::add_model::AddModel;
use crate::heading::{Parent, Subject, heading};
use crate::names;
use crate::tools::{HostStore, unavailable};

/// How long the message stays that takes a reset back.
const UNDO: Duration = Duration::from_secs(6);

/// What the daemon told last about its providers. An error is what a person reads.
type Told = Option<Result<Vec<Provider>, SharedString>>;

/// What belongs to the page of one provider, until the person leaves it.
struct Opened {
    id: String,
    search: Option<(Entity<TextField>, Subscription)>,
    /// The chosen models that come first. A check moves nothing under the mouse, so this is only
    /// taken anew when the page opens, a search begins or ends, or all of them change.
    first: Vec<String>,
    was_searching: bool,
    /// The daemon was asked to look again.
    looking: Option<Task<()>>,
    /// The added model that is being removed.
    removing: Option<String>,
    /// Draws the page again when it says a time that is over.
    tick: Option<Task<()>>,
}

/// Where the providers are to see.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    /// In the settings.
    Page,
    /// One of them in a sheet, which has its name and leads back.
    Sheet,
    /// All of them as a step of the first setup. Each opens in a sheet over it.
    Setup,
}

/// The user wants to see the provider with this ID, over the first setup.
pub(crate) struct Wanted(pub(crate) String);

impl EventEmitter<Wanted> for ProvidersPage {}

pub(crate) struct ProvidersPage {
    surface: Surface,
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn HostStore>>,
    told: Told,
    choices: Choices,
    /// The last models of each provider. They stay to see while the daemon looks again.
    models: BTreeMap<String, Vec<Model>>,
    /// The provider that is being turned on or off.
    turning: Option<String>,
    /// The chosen models of a provider while they are being saved.
    saving: BTreeMap<String, Vec<String>>,
    opened: Option<Opened>,
    is_online: bool,
    is_compact: bool,
    sizing: Sizing,
}

impl ProvidersPage {
    pub(crate) fn new(shell: &Entity<Shell>, surface: Surface) -> Self {
        Self {
            surface,
            shell: shell.downgrade(),
            store: None,
            told: None,
            choices: Choices::default(),
            models: BTreeMap::new(),
            turning: None,
            saving: BTreeMap::new(),
            opened: None,
            is_online: false,
            is_compact: false,
            sizing: Sizing::Pointer,
        }
    }

    /// For another host.
    pub(crate) fn set_store(&mut self, store: Option<Rc<dyn HostStore>>, cx: &mut Context<Self>) {
        self.store = store;
        self.told = None;
        self.choices = Choices::default();
        self.models.clear();
        self.turning = None;
        self.saving.clear();
        self.opened = None;
        cx.notify();
    }

    pub(crate) fn set_settings(&mut self, settings: &HostSettings, cx: &mut Context<Self>) {
        let had_shown = self.choices.has_shown;
        self.choices.clone_from(&settings.providers);
        if self.choices.has_shown != had_shown {
            self.arrange();
        }
        cx.notify();
    }

    pub(crate) fn set_providers(
        &mut self,
        told: Result<Vec<Provider>, String>,
        cx: &mut Context<Self>,
    ) {
        match told {
            Ok(all) => {
                let with_models = all.iter().filter(|own| !own.models.is_empty());
                let with_models = with_models.map(|own| (own.id.clone(), own.models.clone()));
                self.models.extend(with_models);
                self.told = Some(Ok(all));
            }
            // What was told before stays to see.
            Err(_) if matches!(self.told, Some(Ok(_))) => {}
            Err(why) => self.told = Some(Err(why.into())),
        }
        cx.notify();
    }

    pub(crate) fn set_online(&mut self, is_online: bool, cx: &mut Context<Self>) {
        self.is_online = is_online;
        cx.notify();
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, is_compact: bool, sizing: Sizing) {
        self.is_compact = is_compact;
        self.sizing = sizing;
    }

    pub(crate) const fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    /// The page of this provider, or the list.
    pub(crate) fn open(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.opened = id.map(|id| Opened {
            first: self.shown(&id),
            id,
            search: None,
            was_searching: false,
            looking: None,
            removing: None,
            tick: None,
        });
        cx.notify();
    }

    fn press_open(id: Option<String>, cx: &Context<Self>) -> Press {
        Box::new(cx.listener(move |this, _, _, cx| match &id {
            Some(id) if this.surface == Surface::Setup => cx.emit(Wanted(id.clone())),
            _ => this.open(id.clone(), cx),
        }))
    }

    /// The models of a provider that come first, also while that is being saved.
    fn shown(&self, id: &str) -> Vec<String> {
        let saved = || self.choices.of.get(id).map(|own| own.shown.clone());
        let saving = self.saving.get(id).cloned();
        saving.or_else(saved).unwrap_or_default()
    }

    fn arrange(&mut self) {
        let Some(id) = self.opened.as_ref().map(|opened| opened.id.clone()) else {
            return;
        };
        let first = self.shown(&id);
        if let Some(opened) = &mut self.opened {
            opened.first = first;
        }
    }

    fn turn(&mut self, id: String, is_on: bool, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let change = Change::Provider(id.clone(), ProviderChange::Turn(is_on));
        let saved = store.change(change, cx);
        self.turning = Some(id.clone());
        cx.spawn(async move |page, cx| {
            // Where Paseo runs in a browser, as its desktop app does, a failure is not to see.
            let _ = saved.await;
            let _ = page.update(cx, |page, cx| {
                page.turning.take_if(|turning| *turning == id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_first(&mut self, id: String, next: Vec<String>, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let change = Change::Provider(id.clone(), ProviderChange::Show(next.clone()));
        let saved = store.change(change, cx);
        self.saving.insert(id.clone(), next.clone());
        cx.spawn(async move |page, cx| {
            let saved = saved.await;
            let _ = page.update(cx, |page, cx| {
                // Somebody may have changed it again meanwhile.
                if page.saving.get(&id) == Some(&next) {
                    page.saving.remove(&id);
                    if saved.is_ok() {
                        // The daemon tells it right after this.
                        page.choices.of.entry(id).or_default().shown = next;
                    }
                }
                if let Err(why) = saved {
                    let none = "Couldn't save shown models";
                    let why = if why.is_empty() { none.into() } else { why };
                    toast::show(Toast::error(why), cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reset(&mut self, id: String, cx: &mut Context<Self>) {
        let before = self.shown(&id);
        self.show_first(id.clone(), vec![], cx);
        self.arrange();
        let page = cx.weak_entity();
        let undo = toast::Button::new(names::UNDO_RESET, "Undo", move |toast, _, cx| {
            toast::dismiss(toast, cx);
            let (id, before) = (id.clone(), before.clone());
            let _ = page.update(cx, |page, cx| {
                page.show_first(id, before, cx);
                page.arrange();
            });
        });
        let toast = Toast::new("Showing all models").button(undo).stays(UNDO);
        toast::show(toast.named(names::RESET_TOAST), cx);
    }

    fn look_again(&mut self, cx: &mut Context<Self>) {
        let (Some(store), Some(opened)) = (&self.store, &mut self.opened) else {
            return;
        };
        let looked = store.look_again(&opened.id, cx);
        opened.looking = Some(cx.spawn(async move |page, cx| {
            // How the provider is then comes on its own.
            let _ = looked.await;
            let _ = page.update(cx, |page, cx| {
                let looking = page.opened.as_mut();
                if let Some(done) = looking.and_then(|opened| opened.looking.take()) {
                    done.detach();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn remove(&mut self, model: String, cx: &mut Context<Self>) {
        let (Some(store), Some(opened)) = (&self.store, &mut self.opened) else {
            return;
        };
        let remove = ProviderChange::RemoveModel(model.clone());
        let saved = store.change(Change::Provider(opened.id.clone(), remove), cx);
        opened.removing = Some(model.clone());
        cx.spawn(async move |page, cx| {
            // Paseo says nothing about a failure.
            let _ = saved.await;
            let _ = page.update(cx, |page, cx| {
                if let Some(opened) = &mut page.opened {
                    opened.removing.take_if(|removing| *removing == model);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn add(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(store), Some(opened)) = (self.store.clone(), &self.opened) else {
            return;
        };
        let id = opened.id.clone();
        let known = self.choices.of.get(&id);
        let known = known.iter().flat_map(|own| &own.added);
        let known = known.map(|model| model.id.clone()).collect();
        let sheet = cx.new(|cx| AddModel::new(id, known, store, window, cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::ADD_MODEL_SHEET, sheet, window, cx);
        });
    }

    fn switch(
        &self,
        provider: &Provider,
        name: Name,
        label: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_free = self.turning.as_ref() != Some(&provider.id);
        let (id, is_on) = (provider.id.clone(), provider.is_on);
        let turn = cx.listener(move |this, _, _, cx| this.turn(id.clone(), !is_on, cx));
        let turn = is_free.then(|| Box::new(turn) as Press);
        switch(name, label, is_on, turn, self.sizing, window, cx).into_any_element()
    }

    fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let content = if !self.is_online {
            unavailable(names::NO_PROVIDERS, window, cx).into_any_element()
        } else if let Some(Ok(all)) = &self.told {
            let last = all.len().saturating_sub(1);
            let own = all.iter().enumerate().map(|(at, provider)| {
                let own = self.row(provider, window, cx);
                round(own, (at == 0, at == last))
            });
            let own: Vec<_> = own.collect();
            let list = rows(own, cx.theme()).named(names::PROVIDER_LIST);
            list.into_any_element()
        } else {
            self.skeleton(cx).into_any_element()
        };
        section("Providers", content, cx.theme(), window).named(names::PROVIDERS)
    }

    fn row(&self, provider: &Provider, window: &mut Window, cx: &mut Context<Self>) -> Control {
        let summary = provider.summary();
        let label: SharedString = provider.label.clone().into();
        let control = summary.has_switch().then(|| {
            let name = names::provider_switch(&provider.id);
            self.switch(provider, name, format!("Enable {label}").into(), window, cx)
        });
        let theme = cx.theme();
        let glyph = Icon::of_provider(&provider.id).draw(icon::MD, Sizing::Pointer);
        let glyph = glyph.text_color(theme.colors.foreground);
        let detail = Detail {
            spoken: Some(format!("{label} provider details").into()),
            label,
            hint: Some(hint(summary)),
            icon: Some(glyph.into_any_element()),
            control,
            ..Detail::default()
        };
        let open = Some(Self::press_open(Some(provider.id.clone()), cx));
        let name = names::provider(&provider.id);
        detail_row(
            name,
            detail,
            open,
            Density::Page(self.sizing),
            theme,
            window,
        )
    }

    fn skeleton(&self, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let color = theme.colors.surface2;
        let name =
            |at: usize, part| Name::of(names::NO_PROVIDERS_YET.as_str(), format!("{at}-{part}"));
        let least = match self.sizing {
            Sizing::Pointer => px(52.),
            Sizing::Touch => px(58.),
        };
        let own = (0..4).map(|at| {
            let icon = div().size(icon::MD).rounded(radius::MD).bg(color);
            let title = div().w(px(160.)).h_3().rounded(radius::SM).bg(color);
            let switch = div().w(px(36.)).h_5().rounded(radius::FULL).bg(color);
            div()
                .p_4()
                .min_h(least)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(pulsing(name(at, "icon"), icon))
                        .child(pulsing(name(at, "title"), title)),
                )
                .child(pulsing(name(at, "switch"), switch))
        });
        rows(own, theme)
            .named(names::NO_PROVIDERS_YET)
            .aria_label("Loading...")
    }

    /// How the provider is called whose page is open.
    pub(crate) fn label(&self) -> String {
        let id = || self.opened.as_ref().map(|opened| opened.id.clone());
        let label = self.found().map(|own| own.label).or_else(id);
        label.unwrap_or_default()
    }

    fn found(&self) -> Option<Provider> {
        let id = &self.opened.as_ref()?.id;
        let Some(Ok(all)) = &self.told else {
            return None;
        };
        let mut found = all.iter().find(|own| own.id == *id)?.clone();
        if found.models.is_empty() && found.status == Status::Loading {
            found.models = self.models.get(id).cloned().unwrap_or_default();
        }
        Some(found)
    }

    fn page(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let provider = self.found();
        if self.surface == Surface::Sheet {
            let content = match provider {
                Some(provider) => self.detail(&provider, window, cx).into_any_element(),
                None => self.nothing(window, cx).into_any_element(),
            };
            return div().child(content).named(names::PROVIDER_PAGE);
        }
        let label = provider.as_ref().map_or(id, |provider| &provider.label);
        let size = if self.is_compact {
            icon::MD
        } else {
            cx.theme().font_sizes.xl4
        };
        let glyph = Icon::of_provider(id).draw(size, Sizing::Pointer);
        let subject = Subject {
            name: names::PROVIDER_TITLE,
            label: label.to_owned().into(),
            icon: Some(
                glyph
                    .text_color(cx.theme().colors.foreground)
                    .into_any_element(),
            ),
            end: None,
        };
        let parent = Parent {
            name: names::PROVIDER_BACK,
            label: "Providers",
            spoken: "Back to providers",
            back: Self::press_open(None, cx),
        };
        let title = heading(parent, Some(subject), self.is_compact, window, cx);
        let page = div().flex().flex_col().child(title);
        let content = match provider {
            Some(provider) => self.detail(&provider, window, cx).into_any_element(),
            None => self.nothing(window, cx).into_any_element(),
        };
        page.child(content).named(names::PROVIDER_PAGE)
    }

    /// The provider is not there, or not yet.
    fn nothing(&self, window: &Window, cx: &Context<Self>) -> Div {
        let text = match &self.told {
            _ if !self.is_online => names::NO_PROVIDERS.into(),
            Some(Ok(_)) => "This provider isn't on this host".into(),
            Some(Err(why)) => why.clone(),
            None => "Loading...".into(),
        };
        unavailable(text, window, cx)
    }

    fn detail(
        &mut self,
        provider: &Provider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let failure = provider.failure().map(|why| {
            let title = format!("{} isn't available", provider.label);
            let look = (Kind::Error, Size::Medium);
            let alert = Alert::new(names::PROVIDER_PROBLEM, look, title, why.to_owned());
            div().mb_6().child(alert.draw(window, cx))
        });
        let control = self.switch(provider, names::PROVIDER_ON, "Enabled".into(), window, cx);
        let texts: (SharedString, _) = ("Enabled".into(), None);
        let theme = cx.theme();
        let on = row(texts, (control, Room::Own), self.sizing, theme, window);
        let on = div().mb_6().child(card(theme).child(on));
        let lists = provider.lists();
        let own = (lists == Lists::All).then(|| self.models(provider, window, cx));
        let added = (lists != Lists::None).then(|| self.added(provider, window, cx));
        let models = added.map(|added| {
            let both = div().children(own).child(added);
            both.named(names::MODELS_SECTION)
        });
        let help = self.help(provider, lists == Lists::All, window, cx);
        div()
            .children(failure)
            .child(on)
            .children(models)
            .children(help)
            .named(names::PROVIDER_DETAIL)
    }

    /// What is typed into the search, without spaces around it.
    fn searched(&self, cx: &Context<Self>) -> String {
        let search = self.opened.as_ref().and_then(|own| own.search.as_ref());
        let text = search.map(|(field, _)| field.read(cx).text().trim().to_owned());
        text.unwrap_or_default()
    }

    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let opened = self.opened.as_mut()?;
        let (field, _) = opened.search.get_or_insert_with(|| {
            let kind = text_field::Kind::Line;
            let label = "Search models";
            let field = cx.new(|cx| {
                let mut field = TextField::new(names::MODEL_SEARCH, label, kind, window, cx)
                    .clear_placeholder();
                field.set_placeholder(label, cx);
                field
            });
            let heard = cx.subscribe(&field, |this, _, event, cx| {
                if matches!(event, TextFieldEvent::Changed) {
                    let is_searching = !this.searched(cx).is_empty();
                    let opened = this.opened.as_mut();
                    let changed = opened.is_some_and(|opened| {
                        std::mem::replace(&mut opened.was_searching, is_searching) != is_searching
                    });
                    if changed {
                        this.arrange();
                    }
                }
                cx.notify();
            });
            (field, heard)
        });
        let own = field.clone();
        let clear: Press = Box::new(move |_, window, cx| {
            own.update(cx, |field, cx| field.set_text("", window, cx));
        });
        let around = names::container(&names::MODEL_SEARCH);
        let named = (around, names::CLEAR_MODEL_SEARCH);
        Some(filter(named, field, clear, self.sizing, window, cx))
    }

    /// Those that the provider told.
    fn models(&mut self, provider: &Provider, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let search = self.search(window, cx);
        let searched = self.searched(cx);
        let shown = self.shown(&provider.id);
        let has_shown = self.choices.has_shown;
        let order = match &self.opened {
            Some(opened) if has_shown => opened.first.clone(),
            _ => vec![],
        };
        let found = if searched.is_empty() {
            shown_first(&provider.models, &order)
        } else {
            find(&provider.models, &searched)
        };
        let has_bar = has_shown && !provider.models.is_empty();
        let list = if provider.models.is_empty() {
            let is_waiting = provider.status == Status::Loading;
            let text = if is_waiting {
                "Loading models..."
            } else {
                "No models detected"
            };
            vec![muted(text, window, cx)]
        } else if found.is_empty() {
            vec![muted(NO_MATCH, window, cx)]
        } else {
            let last = found.len() - 1;
            let own = found.into_iter().enumerate().map(|(at, model)| {
                let line = model_line(self.sizing, cx.theme());
                let texts = texts(model, window, cx);
                if !has_shown {
                    return line.children(texts).into_any_element();
                }
                let is_shown = shown.contains(&model.id);
                let next = toggled(&shown, &model.id);
                let id = provider.id.clone();
                let turn = cx.listener(move |this, _, _, cx| {
                    this.show_first(id.clone(), next.clone(), cx);
                });
                let row = line.child(mark(is_shown, cx.theme())).children(texts);
                let row = check_row(model, is_shown, row, cx.theme());
                let row = row.on_click(Box::new(turn));
                round(row, (at == 0 && !has_bar, at == last)).into_any_element()
            });
            own.collect()
        };
        let bar = has_bar.then(|| {
            let count = count_shown(&provider.models, &shown);
            self.bar(&provider.id, count, window, cx)
        });
        let theme = cx.theme();
        let border = theme.colors.border;
        let list = list.into_iter().enumerate().map(|(at, row)| {
            let row = div().child(row);
            row.when(at > 0, |row| row.border_t_1().border_color(border))
        });
        // Nine rows and a part of the tenth, so that a longer list goes on to see.
        let list = div()
            .named(names::MODELS)
            .max_h(px(320.))
            .overflow_y_scroll()
            .when(has_bar, |list| list.border_t_1().border_color(border))
            .children(list);
        let content = div()
            .flex()
            .flex_col()
            .gap_3()
            .children(search)
            .child(card(theme).children(bar).child(list));
        let info = has_shown.then_some((
            names::info_of(&names::MODELS),
            "Checked models show first in pickers. Search still finds the rest.",
        ));
        let end = self.facts(provider, window, cx);
        let beside = Beside {
            icon: None,
            info,
            end: Some(end),
        };
        section_with("Models", beside, content, cx.theme(), window)
    }

    /// How many models there are, when the provider answered, and a button to ask again.
    fn facts(
        &mut self,
        provider: &Provider,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = provider.models.len();
        let count = (count > 0).then(|| count.to_string());
        let checked = self.checked(provider, cx);
        let facts: Vec<_> = count.into_iter().chain(checked).collect();
        let facts = (!facts.is_empty()).then(|| small(facts.join(" · "), window, cx).truncate());
        let label = self.look_label(provider);
        let button = TextButton::of_icon(names::LOOK_AGAIN, label, Icon::RotateCw);
        let button = self.look_button(button, provider, window, cx);
        beside_title()
            .children(facts)
            .child(button)
            .into_any_element()
    }

    fn look_button(
        &self,
        button: TextButton,
        provider: &Provider,
        window: &Window,
        cx: &Context<Self>,
    ) -> Control {
        button
            .running(self.is_looking(provider))
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.look_again(cx))))
    }

    fn look_label(&self, provider: &Provider) -> &'static str {
        if self.is_looking(provider) {
            "Refreshing..."
        } else {
            "Refresh"
        }
    }

    fn is_looking(&self, provider: &Provider) -> bool {
        let opened = self.opened.as_ref();
        let asked = opened.is_some_and(|opened| opened.looking.is_some());
        asked || provider.status == Status::Loading
    }

    /// When the provider answered, which gets older.
    fn checked(&mut self, provider: &Provider, cx: &mut Context<Self>) -> Option<String> {
        let answered: Timestamp = provider.answered.as_ref()?.parse().ok()?;
        let (text, rest) = ago(answered, &Zoned::now());
        if let Some(opened) = &mut self.opened {
            opened.tick = rest.map(|rest| {
                cx.spawn(async move |page, cx| {
                    cx.background_executor().timer(rest).await;
                    let _ = page.update(cx, |_, cx| cx.notify());
                })
            });
        }
        Some(format!("Checked {text}"))
    }

    fn bar(&self, id: &str, count: usize, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let title: SharedString = match count {
            0 => "All models shown".into(),
            count => format!("Shown ({count})").into(),
        };
        let id = id.to_owned();
        let reset = TextButton::new(names::RESET_SHOWN, "Reset", Look::Second)
            .spoken("Show all models in pickers")
            .disabled(count == 0)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(move |this, _, _, cx| {
                this.reset(id.clone(), cx);
            })));
        let control = (reset.into_any_element(), Room::Own);
        let texts = (title, None);
        row(texts, control, self.sizing, cx.theme(), window).named(names::SHOWN_BAR)
    }

    /// Those that a person added.
    fn added(&self, provider: &Provider, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let none = Chosen::default();
        let added = &self.choices.of.get(&provider.id).unwrap_or(&none).added;
        // Without the models of the provider there is no search.
        let searched = match provider.lists() {
            Lists::All => self.searched(cx),
            Lists::Added | Lists::None => String::new(),
        };
        let found = find(added, &searched);
        let list = if added.is_empty() {
            vec![muted("No custom models", window, cx)]
        } else if found.is_empty() {
            vec![muted(NO_MATCH, window, cx)]
        } else {
            let own = found.into_iter();
            own.map(|model| self.added_row(model, window, cx)).collect()
        };
        let count = (!added.is_empty()).then(|| small(added.len().to_string(), window, cx));
        let add = TextButton::of_icon(names::ADD_MODEL, "Add model", Icon::Plus)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(
                cx.listener(|this, _, window, cx| this.add(window, cx)),
            ));
        let beside = Beside {
            end: Some(beside_title().children(count).child(add).into_any_element()),
            ..Beside::default()
        };
        let theme = cx.theme();
        section_with("Custom models", beside, rows(list, theme), theme, window)
    }

    fn added_row(&self, model: &Model, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let opened = self.opened.as_ref();
        let removing = opened.and_then(|opened| opened.removing.as_ref());
        let is_going = removing == Some(&model.id);
        let label = format!("Remove {}", model.id);
        let name = names::remove_model(&model.id);
        let color = theme.colors.destructive;
        let own = model.id.clone();
        let remove = cx.listener(move |this, _, _, cx| this.remove(own.clone(), cx));
        let button = icon_button(
            (name, label),
            Icon::Trash,
            color,
            Place::Row,
            self.sizing,
            theme,
        );
        let button = if is_going {
            button.inert(true)
        } else {
            button.on_click(Box::new(remove))
        };
        let [title, id] = title_and_id(model, window, cx);
        div()
            .py_2()
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .child(title.min_w_0())
            .child(id.min_w_0())
            .child(div().flex_1())
            .child(button)
            .into_any_element()
    }

    /// What helps when something is wrong.
    fn help(
        &mut self,
        provider: &Provider,
        has_models: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // Where its models are listed, the button to look again is there.
        let status = (!has_models).then(|| {
            let checked = self.checked(provider, cx).map(Into::into);
            let label = self.look_label(provider);
            let button = TextButton::new(names::LOOK_AGAIN, label, Look::Outlined);
            let button = self.look_button(button, provider, window, cx);
            let control = (button.into_any_element(), Room::Own);
            let texts = ("Provider status".into(), checked);
            row(texts, control, self.sizing, cx.theme(), window).into_any_element()
        });
        let is_first = status.is_none();
        let docs = provider.docs.clone().map(|page| {
            let detail = Detail {
                label: "Docs".into(),
                ..Detail::default()
            };
            let open: Press = Box::new(move |_, _, cx| cx.open_url(&page));
            let density = Density::Page(self.sizing);
            let name = names::PROVIDER_DOCS;
            let row = detail_row(name, detail, Some(open), density, cx.theme(), window);
            round(row, (is_first, true)).into_any_element()
        });
        let list: Vec<_> = status.into_iter().chain(docs).collect();
        let theme = cx.theme();
        let help = || section("Troubleshooting", rows(list, theme), theme, window);
        (!is_first || provider.docs.is_some()).then(help)
    }
}

const NO_MATCH: &str = "No models match your search";

fn hint(summary: Summary) -> Hint {
    match summary {
        Summary::Pending => Hint::Pending,
        Summary::Ready(0) => "Available".into(),
        Summary::Ready(1) => "1 model".into(),
        Summary::Ready(count) => format!("{count} models").into(),
        Summary::Failing(why) => Hint::Wrong(why.map_or(UNKNOWN.into(), Into::into)),
        Summary::NotInstalled => "Not installed".into(),
        Summary::Off => "Disabled".into(),
    }
}

/// The best first.
fn find<'a>(models: &'a [Model], searched: &str) -> Vec<&'a Model> {
    if searched.is_empty() {
        return models.iter().collect();
    }
    let searched = Search::new(searched);
    let scored = models.iter().filter_map(|model| {
        let about = model.description.as_deref().unwrap_or_default();
        let texts = [&*model.label, &*model.id, about].map(Text::new);
        Some((searched.score(&texts, Leniency::SCATTERED)?, model))
    });
    let mut scored: Vec<_> = scored.collect();
    scored.sort_by_key(|(score, _)| *score);
    scored.into_iter().map(|(_, model)| model).collect()
}

/// What stands at the end of the title of a section.
fn beside_title() -> Div {
    div().flex().items_center().min_w_0().gap_1()
}

fn small(text: impl Into<SharedString>, window: &Window, cx: &gpui::App) -> Stateful<Div> {
    let theme = cx.theme();
    let (text, size) = (text.into(), theme.font_sizes.sm);
    div()
        .named(text_name(&text))
        .text_size(size)
        .line_height(line(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(text)
}

fn muted(text: &'static str, window: &Window, cx: &gpui::App) -> AnyElement {
    let text = small(text, window, cx);
    div().py_2().px_4().child(text).into_any_element()
}

/// The row of a model that a person can check, or of all if nobody can.
fn model_line(sizing: Sizing, _: &Theme) -> Div {
    let row = div().py_2().px_4().flex().items_center().gap_3();
    match sizing {
        Sizing::Pointer => row,
        Sizing::Touch => row.min_h(px(44.)),
    }
}

fn check_row(model: &Model, is_shown: bool, row: Div, theme: &Theme) -> Control {
    let name = names::shown_model(&model.id);
    let (hovered, pressed) = (theme.colors.surface2, theme.colors.surface3);
    let row = row
        .named(name.clone())
        .role(Role::CheckBox)
        .aria_label(model.label.clone())
        .aria_toggled(Toggled::from(is_shown))
        .hover(move |row| row.bg(hovered))
        .active(move |row| row.bg(pressed));
    Control::new(name, row, Ring::Inside(px(0.)))
}

fn mark(is_checked: bool, theme: &Theme) -> Div {
    let colors = &theme.colors;
    let (back, border) = if is_checked {
        (colors.accent, colors.accent)
    } else {
        (Color::TRANSPARENT, colors.border_accent)
    };
    let check = is_checked.then(|| {
        let check = Icon::Check.draw(icon::SM, Sizing::Pointer);
        check.text_color(colors.accent_foreground)
    });
    div()
        .flex_none()
        .size(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::SM)
        .border_1()
        .border_color(border)
        .bg(back)
        .children(check)
}

fn title_and_id(model: &Model, window: &Window, cx: &gpui::App) -> [Stateful<Div>; 2] {
    let theme = cx.theme();
    let (base, code) = (theme.font_sizes.base, theme.font_sizes.code);
    let title = div()
        .named(names::model_label(&model.id))
        .truncate()
        .text_size(base)
        .line_height(line(base, window))
        .text_color(theme.colors.foreground)
        .child(model.label.clone());
    let id = div()
        .named(names::model_id(&model.id))
        .truncate()
        .font_family(font::code(cx))
        .text_size(code)
        .line_height(line(code, window))
        .text_color(theme.colors.foreground_muted)
        .child(model.id.clone());
    [title, id]
}

fn texts(model: &Model, window: &Window, cx: &gpui::App) -> Vec<Stateful<Div>> {
    let [title, id] = title_and_id(model, window, cx);
    let about = model.description.clone();
    let about = about.map(|about| small(about, window, cx).flex_1().min_w_0().truncate());
    let own = [title.flex_none(), id.flex_none()];
    own.into_iter().chain(about).collect()
}

impl Render for ProvidersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.surface == Surface::Setup {
            self.sizing = sizing(window, cx);
        }
        match self.opened.as_ref().map(|opened| opened.id.clone()) {
            Some(id) => self.page(&id, window, cx),
            None => self.list(window, cx),
        }
    }
}
