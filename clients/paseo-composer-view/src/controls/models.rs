//! The list of all models, which opens above the button of the model.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, FontWeight, Keystroke, Pixels, Role,
    ScrollHandle, SharedString, Size, Stateful, Subscription, Window, div, px, size,
};
use paseo_composer::models::{
    Active, Entry, Focus, Fold, Item, List, Models, Move, Offer, Outcome, Pane, Railed,
    Row as Model, State,
};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};

use super::profiles::{
    Act, ModelRow, ProfileAct, draw_create, draw_heading, draw_pencil, draw_profile,
    draw_provider_pencil,
};
use super::rows::Rows;
use super::{Asked, Hear};
use crate::names;
use crate::sizes::is_compact;

const WIDE: Pixels = px(560.);
const NARROW: Pixels = px(360.);
const RAIL: Pixels = px(192.);
pub(super) const ROW: Pixels = if cfg!(target_os = "ios") {
    px(44.)
} else {
    px(36.)
};
/// What Paseo counts for the search and for the name of the provider below it, to tell how many rows
/// fit.
const SEARCH: Pixels = px(56.);
const TITLE: Pixels = px(36.);

const fn hint(offer_has_profiles: bool) -> &'static str {
    match offer_has_profiles {
        true => "Search models and profiles...",
        false => "Search models...",
    }
}

/// How large the box around it has to be.
pub(super) fn size_for(offer: &Offer) -> Size<Pixels> {
    let width = if offer.has_rail() { WIDE } else { NARROW };
    size(width, px(offer.height().into()))
}

/// Whether the key opens and closes the list.
pub(crate) fn is_toggle(key: &Keystroke, cx: &App) -> bool {
    let keys = &key.modifiers;
    let is_command = match Keyboard::of(cx) {
        Keyboard::Mac => keys.platform,
        Keyboard::Other => keys.control,
    };
    is_command && keys.number_of_modifiers() == 1 && key.key == "/"
}

/// It is there for as long as the list is open.
pub(super) struct ModelList {
    offer: Offer,
    is_retrying: bool,
    state: State,
    /// What `state` makes of `offer`.
    list: Rc<List>,
    field: Entity<TextField>,
    rail: ScrollHandle,
    rows: Rows,
    hear: Hear,
    _changed: Subscription,
}

impl ModelList {
    pub(super) fn new(
        offer: Offer,
        is_retrying: bool,
        hear: Hear,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let own = cx.weak_entity();
        let hint = hint(offer.has_profiles());
        let field = cx.new(|cx| {
            let field = TextField::new(names::MODEL_SEARCH, hint, Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(hint, cx);
            field.on_key(move |key, window, cx| {
                let hear = own.update(cx, |own, cx| own.hear_key(key, window, cx));
                hear.unwrap_or(false)
            })
        });
        field.read(cx).focus_handle(cx).focus(window, cx);
        let state = State::new(&offer);
        let list = Rc::new(state.list(&offer));
        let mut own = Self {
            _changed: cx.subscribe(&field, |own, field, event, cx| {
                if *event == TextFieldEvent::Changed {
                    own.state.search(field.read(cx).text());
                    own.changed(cx);
                }
            }),
            offer,
            is_retrying,
            state,
            list,
            field,
            rail: ScrollHandle::new(),
            rows: Rows::default(),
            hear,
        };
        own.start_rows();
        own
    }

    pub(super) fn show(&mut self, offer: Offer, is_retrying: bool, cx: &mut Context<Self>) {
        let hint = hint(offer.has_profiles());
        self.field
            .update(cx, |field, cx| field.set_placeholder(hint, cx));
        self.offer = offer;
        self.is_retrying = is_retrying;
        self.changed(cx);
    }

    /// Draws what came of a change, and keeps what is active in view.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let list = Rc::new(self.state.list(&self.offer));
        let before = std::mem::replace(&mut self.list, list);
        let place = |list: &List| {
            let kind = std::mem::discriminant(&list.pane);
            (kind, list.rail.get(list.open).map(Entry::place))
        };
        if place(&before) != place(&self.list) {
            self.start_rows();
        } else if let Some(active) = self.list.active
            && before.active != self.list.active
        {
            self.rows.follow(&self.list.pane, active);
        }
        if before.open != self.list.open {
            self.rail.scroll_to_item(self.list.open);
        }
        cx.notify();
    }

    /// What is active is in the middle if it does not fit on the first page.
    fn start_rows(&mut self) {
        let pane = &self.list.pane;
        let title = if pane.title().is_some() {
            TITLE
        } else {
            px(0.)
        };
        let height = px(self.offer.height().into()) - SEARCH - title;
        self.rows = Rows::open(pane, self.list.active, height);
    }

    /// True if the key was for the list.
    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if is_toggle(key, cx) {
            self.close(window, cx);
            return true;
        }
        let keys = &key.modifiers;
        if keys.control || keys.platform || keys.alt {
            return false;
        }
        let to = match key.key.as_str() {
            "up" => Move::Up,
            "down" => Move::Down,
            // Nothing else in the list can have the keyboard.
            "tab" => return true,
            _ if keys.shift => return false,
            "left" => Move::Left,
            "right" => Move::Right,
            "enter" => Move::Return,
            _ => return false,
        };
        match self.state.press(&self.offer, to) {
            Outcome::NotHeard => return false,
            Outcome::Moved => self.changed(cx),
            Outcome::Chosen { provider, model } => self.choose(&provider, &model, window, cx),
            Outcome::Applied(id) => self.act(ProfileAct::Apply(id), window, cx),
            Outcome::CreateProfile => self.act(ProfileAct::EditAll, window, cx),
        }
        true
    }

    fn choose(&self, provider: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (provider, model) = (provider.to_owned(), model.to_owned());
        (self.hear)(Asked::Pick { provider, model }, window, cx);
        self.close(window, cx);
    }

    /// Every one of them ends with the list closed. Whoever makes a profile of a model wants the model
    /// too.
    fn act(&self, act: ProfileAct, window: &mut Window, cx: &mut Context<Self>) {
        if let ProfileAct::Create(seed) = &act {
            let (provider, model) = (seed.provider.clone(), seed.model.clone());
            (self.hear)(Asked::Pick { provider, model }, window, cx);
        }
        (self.hear)(Asked::Profile(act), window, cx);
        self.close(window, cx);
    }

    fn acts(cx: &Context<Self>) -> Act {
        let own = cx.weak_entity();
        Rc::new(move |act, window, cx| {
            // It is there for as long as somebody can press something in it.
            let _ = own.update(cx, |own, cx| own.act(act, window, cx));
        })
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        (self.hear)(Asked::CloseList, window, cx);
    }

    fn click(&mut self, key: &Active, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            Active::Model { provider, model } => self.choose(provider, model, window, cx),
            Active::Profile(id) => self.act(ProfileAct::Apply(id.clone()), window, cx),
            Active::CreateProfile => self.act(ProfileAct::EditAll, window, cx),
            Active::Fold(provider) => {
                let is_open = self.list.pane.items().iter().any(|item| match item {
                    Item::Fold {
                        provider: own,
                        is_open,
                        ..
                    } => own == provider && *is_open,
                    _ => false,
                });
                self.state.toggle(provider, is_open);
                self.go_on(window, cx);
            }
        }
    }

    /// The keyboard stays with the search.
    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.read(cx).focus_handle(cx).focus(window, cx);
        self.changed(cx);
    }

    fn draw_search(&self, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let glyph = Icon::Search.draw(icon::SM, Sizing::Pointer);
        let field = div()
            .flex_1()
            .min_w_0()
            .py_2()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(theme.colors.foreground)
            .child(self.field.clone());
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.colors.border)
            .child(glyph.text_color(theme.colors.foreground_muted))
            .child(field)
    }

    fn draw_rail(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let divider = || {
            let line = div().flex_none().h(px(1.)).my_1().mx_3();
            line.bg(theme.colors.border)
        };
        let rows = self.list.rail.iter().enumerate().map(|(at, entry)| {
            let is_open = at == self.list.open;
            let (line, above, below) = match entry {
                Entry::Profiles => (draw_railed_profiles(theme), None, Some(divider())),
                Entry::Provider(railed) => {
                    let above = railed.begins_failed.then(divider);
                    (draw_railed(railed, theme), above, None)
                }
            };
            let place = entry.place();
            let press = cx.listener(move |own, _, window, cx| {
                own.state.open(place.clone());
                own.go_on(window, cx);
            });
            // The open one stays highlighted while the list has the keys.
            let highlight = match self.list.focus {
                Focus::Rail => theme.colors.surface2,
                Focus::List => theme.colors.surface_selected,
            };
            let row = line.draw(is_open, highlight, window, cx).on_click(press);
            div().flex_none().children(above).child(row).children(below)
        });
        div()
            .named(names::MODEL_RAIL)
            .w(RAIL)
            .flex_none()
            .py_1()
            .border_r_1()
            .border_color(theme.colors.border)
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.rail)
            .children(rows)
    }

    fn draw_row(&self, at: usize, act: &Act, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let item = &self.list.pane.items()[at];
        let is_active = self.list.active == Some(at);
        let key = item.key();
        let press = cx.listener(move |own, _, window, cx| own.click(&key, window, cx));
        let line = match item {
            Item::Model { row, fold } => {
                let is_search = matches!(self.list.pane, Pane::Found(_));
                let is_chosen = self.offer.is_chosen(row);
                let line = draw_model(row, *fold, is_search, is_chosen, theme);
                let row = ModelRow::new(line, row, &self.offer, act, theme, Box::new(press));
                return row.active(is_active).into_any_element();
            }
            Item::Fold {
                provider,
                why,
                count,
                is_open,
            } => draw_fold(provider, *why, *count, *is_open, theme),
            Item::Profile(profile) => draw_profile(profile, theme),
            Item::CreateProfile => draw_create(theme),
        };
        let row = line.draw(is_active, theme.colors.surface_selected, window, cx);
        row.on_click(press).into_any_element()
    }

    /// What there is instead of models.
    fn draw_state(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        Some(match &self.list.pane {
            Pane::Models(..) | Pane::Profiles(_) | Pane::Found(_) => return None,
            Pane::Loading { .. } => loading(window, cx).into_any_element(),
            Pane::Failed { provider, why, .. } => {
                let sign = sign(Icon::TriangleAlert, icon::MD, cx.theme());
                let content = nothing(why.clone().into(), sign, window, cx);
                let retry = self.draw_retry(provider, window, cx);
                content.child(retry).into_any_element()
            }
            Pane::NothingFound(text) => nothing_found(text, window, cx).into_any_element(),
        })
    }

    fn draw_pane(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let pane = &self.list.pane;
        let act = Self::acts(cx);
        let state = self.draw_state(window, cx);
        let provider = self.list.provider(&self.offer);
        let content = match state {
            Some(state) if pane.items().is_empty() => state,
            state => {
                // A search has only what it found.
                let has_pencil = self.offer.can_edit_profiles && !matches!(pane, Pane::Found(_));
                let edits = has_pencil.then_some(&act);
                let rows = self.rows.draw(
                    names::MODEL_ROWS,
                    pane,
                    |at| self.draw_row(at, &act, window, cx),
                    |heading| draw_heading(heading, edits, provider, window, cx),
                    div().pb_2().children(state),
                    window,
                );
                rows.flex_1().min_h_0().into_any_element()
            }
        };
        let size = theme.font_sizes.sm;
        let title = pane.title().map(|title| {
            let has_pencil = self.offer.can_edit_profiles && matches!(pane, Pane::Profiles(_));
            let pencil = match provider {
                Some(own) => Some(draw_provider_pencil(&own.id, &own.label, window, cx)),
                None => has_pencil.then(|| draw_pencil(&act, window, cx)),
            };
            let title = div().flex_1().min_w_0().truncate().child(title.to_owned());
            div()
                .flex_none()
                .h(TITLE)
                .flex()
                .items_center()
                .gap_2()
                .pl_3()
                .pr_1()
                .text_size(size)
                .line_height(line_height(size, window))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.colors.foreground)
                .child(title)
                .children(pencil)
        });
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .children(title)
            .child(content)
    }

    fn draw_retry(&self, provider: &str, window: &Window, cx: &Context<Self>) -> Control {
        let provider = provider.to_owned();
        let press = cx.listener(move |own, _, window, cx| {
            own.is_retrying = true;
            (own.hear)(Asked::Retry(provider.clone()), window, cx);
            cx.notify();
        });
        retry_button(self.is_retrying, Box::new(press), window, cx)
    }
}

impl Render for ModelList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_search = matches!(self.list.pane, Pane::Found(_) | Pane::NothingFound(_));
        let has_rail = !is_search && !self.list.rail.is_empty();
        let rail = has_rail.then(|| self.draw_rail(window, cx));
        let panes = div()
            .flex_1()
            .min_h_0()
            .flex()
            .children(rail)
            .child(self.draw_pane(window, cx));
        div()
            .named(names::MODEL_LIST)
            .size_full()
            .flex()
            .flex_col()
            .child(self.draw_search(window, cx))
            .child(panes)
    }
}

pub(super) fn sign(drawing: Icon, size: Pixels, theme: &Theme) -> gpui::Svg {
    let drawing = drawing.draw(size, Sizing::Pointer);
    drawing.text_color(theme.colors.foreground_muted)
}

pub(super) fn retry_button(is_retrying: bool, press: Press, window: &Window, cx: &App) -> Control {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    let label = match is_retrying {
        true => "Retrying...",
        false => "Retry",
    };
    let button = div()
        .named(names::MODELS_RETRY)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .min_h_8()
        .px_4()
        .rounded(radius::FULL)
        .flex()
        .items_center()
        .bg(theme.colors.accent)
        .text_size(size)
        .line_height(line_height(size, window))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.colors.accent_foreground)
        .active(|style| style.opacity(0.85))
        .child(label);
    Control::new(names::MODELS_RETRY, button, Ring::Around(radius::FULL))
        .disabled(is_retrying)
        .on_click(press)
}

/// Says why there are no rows.
pub(super) fn nothing(
    text: SharedString,
    sign: impl IntoElement,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    let text = div()
        .max_w_full()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(text);
    div()
        .p_4()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(sign)
        .child(text)
}

pub(super) fn loading(window: &Window, cx: &App) -> Div {
    let color = cx.theme().colors.foreground_muted;
    let spinner = spinner(names::MODELS_LOADING, SpinnerSize::Tiniest, color);
    let spinner = div()
        .size(icon::SM)
        .flex()
        .items_center()
        .justify_center()
        .child(spinner);
    nothing("Loading".into(), spinner, window, cx)
}

pub(super) fn nothing_found(search: &str, window: &Window, cx: &App) -> Stateful<Div> {
    let sign = sign(Icon::Search, icon::MD, cx.theme());
    let text = format!("No models match \"{search}\"");
    nothing(text.into(), sign, window, cx).named(names::NO_MODELS_FOUND)
}

/// One row, of the rail or of the models.
pub(super) struct Line {
    pub(super) name: Name,
    pub(super) label: SharedString,
    /// It is something to do and not something to pick.
    pub(super) is_muted: bool,
    pub(super) tag: Option<&'static str>,
    pub(super) description: Option<SharedString>,
    pub(super) sign: AnyElement,
    pub(super) after: Option<AnyElement>,
    /// Only for what can be chosen.
    pub(super) is_chosen: Option<bool>,
}

impl Line {
    pub(super) fn draw(
        self,
        is_active: bool,
        highlight: Color,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        self.draw_with(is_active, true, highlight, window, cx)
    }

    /// Without `hovers`, it looks the same under a mouse.
    pub(super) fn draw_with(
        self,
        is_active: bool,
        hovers: bool,
        highlight: Color,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let color = match self.is_muted {
            true => colors.foreground_muted,
            false => colors.foreground,
        };
        let label = div()
            .min_w_0()
            .truncate()
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(color)
            .child(self.label.clone());
        let note = |text: SharedString| {
            div()
                .text_size(small)
                .line_height(line_height(small, window))
                .text_color(colors.foreground_muted)
                .child(text)
        };
        let tag = self.tag.map(|tag| {
            let tag = note(tag.into()).flex_none().self_center().px_1();
            tag.rounded(radius::BASE).bg(colors.surface2)
        });
        let is_in_line = self.description.is_some();
        let description = self.description.map(|text| {
            let text = note(text);
            text.flex_1().min_w_0().truncate()
        });
        let text = div()
            .flex_1()
            .min_w_0()
            .when(is_in_line, |text| text.flex().items_baseline().gap_2())
            .child(label)
            .children(tag)
            .children(description);
        let slot = || {
            div()
                .flex_none()
                .w_4()
                .flex()
                .items_center()
                .justify_center()
        };
        let check = self.is_chosen.map(|is_chosen| {
            let check = is_chosen.then(|| sign(Icon::Check, icon::SM, theme));
            slot().children(check)
        });
        div()
            .named(self.name)
            .role(Role::Button)
            .aria_label(self.label)
            .when_some(self.is_chosen, |row, is_chosen| {
                row.aria_selected(is_chosen)
            })
            .w_full()
            .flex_none()
            .h(ROW)
            .px_3()
            .when(is_compact(window), Styled::px_4)
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .when(is_active, |row| row.bg(highlight))
            .when(hovers, |row| row.hover(move |row| row.bg(highlight)))
            .active(move |row| row.bg(highlight))
            .child(slot().child(self.sign))
            .child(text)
            .children(check)
            .children(self.after)
    }
}

fn draw_railed_profiles(theme: &Theme) -> Line {
    Line {
        name: names::RAIL_PROFILES,
        label: "Profiles".into(),
        is_muted: false,
        tag: None,
        description: None,
        sign: sign(Icon::Layers, icon::SM, theme).into_any_element(),
        after: None,
        is_chosen: None,
    }
}

fn draw_railed(railed: &Railed, theme: &Theme) -> Line {
    let after = match &railed.state {
        Models::Ready(_) => None,
        Models::Loading => {
            let name = Name::of(names::provider(&railed.id).as_str(), "spinner");
            let color = theme.colors.foreground_muted;
            let spinner = spinner(name, SpinnerSize::Tiniest, color);
            let place = div().size(icon::SM).flex().items_center().justify_center();
            Some(place.child(spinner).into_any_element())
        }
        Models::Failed(_) => Some(sign(Icon::TriangleAlert, icon::XS, theme).into_any_element()),
    };
    Line {
        name: names::provider(&railed.id),
        label: railed.label.clone().into(),
        is_muted: matches!(railed.state, Models::Failed(_)),
        tag: None,
        description: None,
        sign: sign(Icon::of_provider(&railed.id), icon::SM, theme).into_any_element(),
        after,
        is_chosen: None,
    }
}

pub(super) fn draw_model(
    model: &Model,
    fold: Option<Fold>,
    is_search: bool,
    is_chosen: bool,
    theme: &Theme,
) -> Line {
    // The same model can be with several providers.
    let description = match (&model.description, is_search) {
        (Some(text), true) => Some(format!("{} · {text}", model.provider_label)),
        (None, true) => Some(model.provider_label.clone()),
        (text, false) => text.clone(),
    };
    Line {
        name: names::model(&model.provider, &model.model),
        label: model.label.clone().into(),
        is_muted: false,
        tag: fold.map(|fold| match fold {
            Fold::Older => "Older",
            Fold::All => "All models",
        }),
        description: description.map(Into::into),
        sign: sign(Icon::of_provider(&model.provider), icon::SM, theme).into_any_element(),
        after: None,
        is_chosen: Some(is_chosen),
    }
}

pub(super) fn draw_fold(
    provider: &str,
    why: Fold,
    count: usize,
    is_open: bool,
    theme: &Theme,
) -> Line {
    let label = match why {
        Fold::Older => format!("Older models ({count})"),
        Fold::All => format!("All models ({count})"),
    };
    let arrow = match is_open {
        true => Icon::ChevronDown,
        false => Icon::ChevronRight,
    };
    Line {
        name: names::model_fold(provider),
        label: label.into(),
        is_muted: true,
        tag: None,
        description: None,
        sign: sign(arrow, icon::SM, theme).into_any_element(),
        after: None,
        is_chosen: None,
    }
}
