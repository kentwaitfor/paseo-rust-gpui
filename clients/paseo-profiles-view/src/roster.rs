//! The rows of the list.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, FontWeight, Pixels, Role, Window, div, px};
use paseo_composer::profiles::Look;
use paseo_composer::profiles::roster::{Entry, Move};
use paseo_composer_view::draw_look;
use paseo_ui::card::line;
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{self, Item};
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::reorder::reorderable;
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::toolbar::toolbar_button;

use crate::names;
use crate::page::{ProfilesPage, RowAct};

const PROFILE: Pixels = px(184.);
const RUNTIME: Pixels = px(248.);
/// What a row shows only under a mouse, unless there is none.
const ROW: &str = "agent-profile-row";

/// Of the column at the end, and of the button in it.
const fn ends(sizing: Sizing) -> (f32, f32) {
    match sizing {
        Sizing::Pointer => (42., 20.),
        Sizing::Touch => (58., 44.),
    }
}

fn columns() -> Div {
    div().flex_1().min_w_0().flex().items_center().gap_4()
}

fn header(sizing: Sizing, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let label = |label: &'static str| {
        div()
            .truncate()
            .text_size(size)
            .line_height(line(size, window))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.colors.foreground_extra_muted)
            .child(label)
    };
    let columns = columns()
        .child(label("Profile").flex_none().w(PROFILE))
        .child(label("Model & runtime").flex_none().w(RUNTIME))
        .child(label("When to use").flex_1().min_w_0());
    div()
        .px_4()
        .py_2()
        .flex()
        .items_center()
        .gap_2()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(columns)
        .child(div().flex_none().w(px(ends(sizing).0)))
}

/// Where a row is.
#[derive(Clone, Copy)]
struct Place {
    is_first: bool,
    is_last: bool,
    /// It can go somewhere else.
    can_move: bool,
}

fn entries(id: &str, place: Place) -> Vec<menu::Entry<RowAct>> {
    let item = |name, label: &'static str, drawing, act| {
        Item::new(names::entry(name, id), label, act).icon_of(drawing, icon::SM)
    };
    let shift = |name, label, drawing, to| item(name, label, drawing, RowAct::Shift(to)).into();
    let mut all = vec![
        item("edit", "Edit profile", Icon::Pencil, RowAct::Edit).into(),
        item("duplicate", "Duplicate", Icon::Copy, RowAct::Duplicate).into(),
    ];
    if place.can_move && !(place.is_first && place.is_last) {
        all.push(menu::Entry::Separator);
        if !place.is_first {
            all.push(shift("move-up", "Move up", Icon::ArrowUp, Move::Up));
        }
        if !place.is_last {
            all.push(shift("move-down", "Move down", Icon::ArrowDown, Move::Down));
        }
        if !place.is_first {
            let (label, drawing) = ("Move to top", Icon::ArrowUpToLine);
            all.push(shift("move-top", label, drawing, Move::ToTop));
        }
    }
    all.push(menu::Entry::Separator);
    let remove = item("remove", "Remove", Icon::Trash, RowAct::Remove);
    all.push(remove.destructive().into());
    all
}

impl ProfilesPage {
    /// `can_move` is false while a search hides some of them.
    pub(crate) fn roster(
        &self,
        all: &[Entry],
        can_move: bool,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let is_stacked = self.is_stacked();
        let header = (!is_stacked).then(|| header(sizing, window, cx));
        let ids: Vec<_> = all.iter().map(|entry| entry.id.clone()).collect();
        let order = if can_move {
            self.order.update(cx, |order, _| order.order(&ids))
        } else {
            (0..ids.len()).collect()
        };
        let last = ids.len() - 1;
        let rows = order.into_iter().enumerate().map(|(at, entry)| {
            let place = Place {
                is_first: at == 0,
                is_last: at == last,
                can_move,
            };
            let entry = &all[entry];
            let row = self.row(entry, place, is_stacked, sizing, window, cx);
            (entry.id.clone(), spoken(entry).into(), row)
        });
        let rows: Vec<_> = rows.collect();
        let rows = if can_move {
            reorderable(&self.order, rows, window, cx)
        } else {
            div().children(rows.into_iter().map(|(.., row)| row))
        };
        let add = self.add_row(sizing, window, cx);
        let line = cx.theme().colors.border;
        div()
            .children(header)
            .child(rows)
            .child(div().border_t_1().border_color(line).child(add))
    }

    fn add_row(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let (size, colors) = (theme.font_sizes.base, &theme.colors);
        let (hovered, pressed) = (colors.surface2, colors.surface3);
        let plus = Icon::Plus.draw(icon::MD, sizing);
        let row = div()
            .named(names::ADD_ROW)
            .role(Role::Button)
            .aria_label("New profile")
            .p_4()
            .min_h(match sizing {
                Sizing::Pointer => px(52.),
                Sizing::Touch => px(58.),
            })
            .flex()
            .items_center()
            .gap_3()
            .rounded_b(radius::LG)
            .hover(move |row| row.bg(hovered))
            .active(move |row| row.bg(pressed))
            .text_size(size)
            .line_height(line(size, window))
            .text_color(colors.foreground_muted)
            .child(plus.text_color(colors.foreground_muted))
            .child("New profile");
        Control::new(names::ADD_ROW, row, Ring::Inside(px(0.))).on_click(Box::new(
            cx.listener(|page, _, window, cx| page.add(window, cx)),
        ))
    }

    fn row(
        &self,
        entry: &Entry,
        place: Place,
        is_stacked: bool,
        sizing: Sizing,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = &entry.id;
        let is_selected = self.edited().is_some_and(|edited| edited.id == *id);
        let has_menu = self.menu_row.as_ref() == Some(id) && self.menu.read(cx).is_open();
        let is_dragged = self.order.read(cx).is_dragged(id);
        let always = is_stacked && self.room.is_some_and(|room| room.is_compact);
        let always = always || Pointer::of(cx).is_finger() || has_menu || is_dragged;
        let kebab = self.kebab(entry, place, sizing, cx);
        let theme = cx.theme();
        let colors = &theme.colors;
        let (hovered, pressed) = (colors.surface2, colors.surface3);
        let own = id.clone();
        let press = div()
            .named(names::press(id))
            .role(Role::Button)
            .aria_label(spoken(entry))
            .size_full()
            .active(move |row| row.bg(pressed));
        let press = Control::new(names::press(id), press, Ring::Inside(px(0.))).on_click(Box::new(
            cx.listener(move |page, _, window, cx| {
                if !page.order.read(cx).ends_drag() {
                    page.edit(&own, window, cx);
                }
            }),
        ));
        let shown = |part: Div| {
            if always {
                part
            } else {
                part.opacity(0.).group_hover(ROW, |part| part.opacity(1.))
            }
        };
        let (column, button) = ends(sizing);
        let glyph = f32::from(icon::SM);
        let kebab = if is_stacked {
            // Its icon stands at the edge, and what is around it hangs over.
            let over = px(-(button - glyph) / 2.);
            kebab.mr(over).my(over)
        } else {
            kebab.ml(px(column - button - 4. - (glyph - 4.)))
        };
        let grip = place.can_move.then(|| {
            let grip = Icon::GripVertical.draw(icon::SM, sizing);
            let grip = grip.text_color(colors.foreground_extra_muted);
            let grip = div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w_4()
                .flex()
                .items_center()
                .justify_center()
                .child(grip);
            shown(grip)
                .named(names::grip(id))
                .aria_label(format!("Reorder {}", entry.name))
        });
        let arrow = (!is_stacked).then(|| {
            let (bright, muted) = (colors.foreground, colors.foreground_muted);
            let arrow = Icon::ChevronRight.draw(icon::SM, sizing);
            let arrow = arrow
                .text_color(if is_selected { bright } else { muted })
                .group_hover(ROW, move |arrow| arrow.text_color(bright));
            div().flex_none().ml(px(-4.)).mr(px(-4.)).child(arrow)
        });
        let bar = is_selected.then(|| {
            div()
                .absolute()
                .left_0()
                .top_2()
                .bottom_2()
                .w(px(2.))
                .rounded(radius::FULL)
                .bg(colors.accent)
        });
        let content = if is_stacked {
            stacked(entry, window, cx)
        } else {
            wide(entry, window, cx)
        };
        div()
            .named(names::row(id))
            .group(ROW)
            .relative()
            .min_h(match sizing {
                Sizing::Pointer => px(56.),
                Sizing::Touch => px(60.),
            })
            .px_4()
            .py_3()
            .flex()
            .items_center()
            .gap_2()
            .when(!place.is_first, |row| {
                row.border_t_1().border_color(colors.border)
            })
            // Nothing is between it and the corners of the card.
            .when(place.is_first && is_stacked, |row| {
                row.rounded_t(radius::LG - px(1.))
            })
            .map(|row| {
                if is_dragged || (has_menu && !is_selected) {
                    row.bg(hovered)
                } else if is_selected {
                    row.bg(pressed)
                } else {
                    row.hover(move |row| row.bg(hovered))
                }
            })
            .child(div().absolute().inset_0().child(press))
            .children(bar)
            .child(content)
            .child(shown(kebab))
            .children(arrow)
            .children(grip)
            .into_any_element()
    }

    fn kebab(&self, entry: &Entry, place: Place, sizing: Sizing, cx: &Context<Self>) -> Div {
        let id = entry.id.clone();
        let is_own = self.menu_row.as_ref() == Some(&id);
        let is_open = is_own && self.menu.read(cx).is_open();
        let named = (names::menu(&id), format!("Actions for {}", entry.name));
        let button = toolbar_button(named, Icon::EllipsisVertical, sizing, cx.theme())
            .highlighted(is_open, cx.theme())
            .on_click(Box::new(cx.listener(move |page, _, window, cx| {
                page.menu_row = Some(id.clone());
                page.menu.update(cx, |menu, cx| {
                    menu.show(entries(&id, place), cx);
                    menu.toggle(window, cx);
                });
                cx.notify();
            })));
        div()
            .relative()
            .flex_none()
            .child(button)
            .children(is_own.then(|| self.menu.clone()))
    }
}

/// What screen readers say of a row.
fn spoken(entry: &Entry) -> String {
    format!("{}, {}", entry.name, entry.summary)
}

fn tile(entry: &Entry, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_none()
        .size_7()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .bg(theme.colors.surface2)
        .child(draw_look(entry.look, &entry.provider, icon::SM, theme))
}

/// The parts of a row, each in its column.
fn wide(entry: &Entry, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let (base, small, colors) = (theme.font_sizes.base, theme.font_sizes.sm, &theme.colors);
    let text = |size: Pixels| div().text_size(size).line_height(line(size, window));
    let name = text(base).min_w_0().truncate().child(entry.name.clone());
    let profile = div().flex_none().w(PROFILE).flex().items_center().gap_2();
    let profile = profile.child(tile(entry, cx)).child(name);
    let provider = draw_look(Look::default(), &entry.provider, icon::XS, theme);
    let model = text(small).min_w_0().truncate().child(entry.model.clone());
    let model = div()
        .flex()
        .items_center()
        .gap_1p5()
        .child(provider)
        .child(model);
    let more = text(small)
        .truncate()
        .text_color(colors.foreground_extra_muted)
        .child(entry.runtime.clone());
    let runtime = div().flex_none().w(RUNTIME).flex().flex_col().gap_0p5();
    let runtime = runtime.child(model).child(more);
    let notes = match &entry.notes {
        Some(notes) => text(small)
            .line_clamp(2)
            .text_ellipsis()
            .text_color(colors.foreground_muted)
            .child(notes.clone())
            .named(names::notes(&entry.id))
            .into_any_element(),
        None => text(small)
            .truncate()
            .text_color(colors.foreground_extra_muted)
            .child("No note")
            .into_any_element(),
    };
    columns()
        .child(profile)
        .child(runtime)
        .child(div().flex_1().min_w_0().child(notes))
}

/// The parts of a row, one below the other.
fn stacked(entry: &Entry, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let (base, small, colors) = (theme.font_sizes.base, theme.font_sizes.sm, &theme.colors);
    let text = |size: Pixels| div().text_size(size).line_height(line(size, window));
    let summary = text(small)
        .truncate()
        .text_color(colors.foreground_muted)
        .child(entry.summary.clone());
    let notes = entry.notes.clone().map(|notes| {
        text(small)
            .mt_0p5()
            .line_clamp(2)
            .text_ellipsis()
            .text_color(colors.foreground_extra_muted)
            .child(notes)
            .named(names::notes(&entry.id))
    });
    let texts = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(text(base).truncate().child(entry.name.clone()))
        .child(summary)
        .children(notes);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_start()
        .gap_3()
        .child(tile(entry, cx))
        .child(texts)
}
