//! The list of all models, which opens above the button of the model.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, FontWeight, Keystroke, Pixels, Role,
    ScrollHandle, ScrollStrategy, SharedString, Size, Stateful, Subscription,
    UniformListScrollHandle, WeakEntity, Window, div, px, size, uniform_list,
};
use paseo_composer::models::{
    Active, Focus, Fold, Item, List, Models, Move, Offer, Outcome, Pane, Railed, Row as Model,
    State,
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

use super::Row;
use crate::names;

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
    rows: UniformListScrollHandle,
    row: WeakEntity<Row>,
    _changed: Subscription,
}

impl ModelList {
    pub(super) fn new(
        offer: Offer,
        is_retrying: bool,
        row: WeakEntity<Row>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let own = cx.weak_entity();
        let field = cx.new(|cx| {
            const HINT: &str = "Search models...";
            let field = TextField::new(names::MODEL_SEARCH, HINT, Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(HINT, cx);
            field.on_key(move |key, window, cx| {
                let hear = own.update(cx, |own, cx| own.hear_key(key, window, cx));
                hear.unwrap_or(false)
            })
        });
        field.read(cx).focus_handle(cx).focus(window, cx);
        let state = State::new(&offer);
        let list = Rc::new(state.list(&offer));
        let own = Self {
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
            rows: UniformListScrollHandle::new(),
            row,
        };
        own.start_rows();
        own
    }

    pub(super) fn show(&mut self, offer: Offer, is_retrying: bool, cx: &mut Context<Self>) {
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
            (
                kind,
                list.rail.get(list.open).map(|railed| railed.id.clone()),
            )
        };
        if place(&before) != place(&self.list) {
            self.rows = UniformListScrollHandle::new();
            self.start_rows();
        } else if let Some(active) = self.list.active
            && before.active != self.list.active
        {
            follow(&self.rows, active);
        }
        if before.open != self.list.open {
            self.rail.scroll_to_item(self.list.open);
        }
        cx.notify();
    }

    /// What is active is in the middle if it does not fit on the first page.
    fn start_rows(&self) {
        let height = px(self.offer.height().into()) - SEARCH - TITLE;
        start(
            &self.rows,
            self.list.active,
            self.list.pane.items().len(),
            height,
        );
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
        }
        true
    }

    fn choose(&self, provider: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        // The row has it, so it is there.
        let _ = self
            .row
            .update(cx, |_, cx| Row::choose_model(provider, model, cx));
        self.close(window, cx);
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let popover = self.row.read_with(cx, |row, _| row.models.clone());
        if let Ok(popover) = popover {
            popover.update(cx, |popover, cx| popover.close(window, cx));
        }
    }

    fn click(&mut self, key: &Active, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            Active::Model { provider, model } => self.choose(provider, model, window, cx),
            Active::Fold(provider) => {
                let is_open = self.list.pane.items().iter().any(|item| match item {
                    Item::Fold {
                        provider: own,
                        is_open,
                        ..
                    } => own == provider && *is_open,
                    Item::Model { .. } => false,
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
        let rows = self.list.rail.iter().enumerate().map(|(at, railed)| {
            let is_open = at == self.list.open;
            let divider = railed.begins_failed.then(|| {
                let line = div().flex_none().h(px(1.)).my_1().mx_3();
                line.bg(theme.colors.border)
            });
            let provider = railed.id.clone();
            let press = cx.listener(move |own, _, window, cx| {
                own.state.open(&provider);
                own.go_on(window, cx);
            });
            // The open one stays highlighted while the list has the keys.
            let highlight = match self.list.focus {
                Focus::Rail => theme.colors.surface2,
                Focus::List => theme.colors.surface_selected,
            };
            let row = draw_railed(railed, theme);
            let row = row.draw(is_open, highlight, window, cx).on_click(press);
            div().flex_none().children(divider).child(row)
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

    fn draw_rows(
        &self,
        range: std::ops::Range<usize>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.theme();
        let items = self.list.pane.items().get(range.clone());
        let is_search = matches!(self.list.pane, Pane::Found(_));
        let rows = items.into_iter().flatten().zip(range).map(|(item, at)| {
            let is_active = self.list.active == Some(at);
            let line = match item {
                Item::Model { row, fold } => {
                    let is_chosen = self.offer.is_chosen(row);
                    draw_model(row, *fold, is_search, is_chosen, theme)
                }
                Item::Fold {
                    provider,
                    why,
                    count,
                    is_open,
                } => draw_fold(provider, *why, *count, *is_open, theme),
            };
            let key = item.key();
            let highlight = theme.colors.surface_selected;
            let row = line.draw(is_active, highlight, window, cx);
            let press = cx.listener(move |own, _, window, cx| own.click(&key, window, cx));
            row.on_click(press).into_any_element()
        });
        rows.collect()
    }

    fn draw_pane(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let (title, content) = match &self.list.pane {
            Pane::Models(label, _) => (Some(label), self.draw_list(cx)),
            Pane::Found(_) => (None, self.draw_list(cx)),
            Pane::Loading(label) => {
                let content = loading(window, cx);
                (Some(label), content.into_any_element())
            }
            Pane::Failed {
                label,
                provider,
                why,
            } => {
                let sign = sign(Icon::TriangleAlert, icon::MD, theme);
                let content = nothing(why.clone().into(), sign, window, cx);
                let content = content.child(self.draw_retry(provider, window, cx));
                (Some(label), content.into_any_element())
            }
            Pane::NothingFound(text) => {
                let content = nothing_found(text, window, cx);
                (None, content.into_any_element())
            }
        };
        let size = theme.font_sizes.sm;
        let title = title.map(|title| {
            let title = div().flex_1().min_w_0().truncate().child(title.clone());
            div()
                .flex_none()
                .h(TITLE)
                .flex()
                .items_center()
                .pl_3()
                .pr_1()
                .text_size(size)
                .line_height(line_height(size, window))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.colors.foreground)
                .child(title)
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

    fn draw_list(&self, cx: &Context<Self>) -> AnyElement {
        let count = self.list.pane.items().len();
        let rows = cx.processor(|own, range, window, cx| own.draw_rows(range, window, cx));
        uniform_list(names::MODEL_ROWS.as_str().to_owned(), count, rows)
            .flex_1()
            .min_h_0()
            .pb_2()
            .track_scroll(&self.rows)
            .into_any_element()
    }

    fn draw_retry(&self, provider: &str, window: &Window, cx: &Context<Self>) -> Control {
        let provider = provider.to_owned();
        let press = cx.listener(move |own, _, _, cx| {
            let ask = own
                .row
                .update(cx, |row, cx| row.retry_provider(&provider, cx));
            own.is_retrying = ask.is_ok();
            cx.notify();
        });
        retry_button(self.is_retrying, Box::new(press), window, cx)
    }
}

/// Puts the row at `place` in the middle if it does not fit on the first page.
pub(super) fn start(
    rows: &UniformListScrollHandle,
    place: Option<usize>,
    count: usize,
    height: Pixels,
) {
    let fit = (height / ROW).floor().max(1.) as usize;
    if let Some(place) = place.filter(|place| *place >= fit) {
        let first = place.saturating_sub(fit / 2).min(count - fit);
        rows.scroll_to_item_strict(first, ScrollStrategy::Top);
    }
}

/// Brings the row into view that the keys went to.
pub(super) fn follow(rows: &UniformListScrollHandle, active: usize) {
    let strategy = match active {
        0 => ScrollStrategy::Top,
        _ => ScrollStrategy::Nearest,
    };
    rows.scroll_to_item(active, strategy);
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
    name: Name,
    label: SharedString,
    /// It is something to do and not something to pick.
    is_muted: bool,
    tag: Option<&'static str>,
    description: Option<SharedString>,
    sign: AnyElement,
    after: Option<AnyElement>,
    /// Only for what can be chosen.
    is_chosen: Option<bool>,
}

impl Line {
    pub(super) fn draw(
        self,
        is_active: bool,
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
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .when(is_active, |row| row.bg(highlight))
            .hover(move |row| row.bg(highlight))
            .active(move |row| row.bg(highlight))
            .child(slot().child(self.sign))
            .child(text)
            .children(check)
            .children(self.after)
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
