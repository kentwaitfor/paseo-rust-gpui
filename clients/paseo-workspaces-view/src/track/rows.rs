//! The list of subagents that opens from its button.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, MouseButton, SharedString, WeakEntity, Window, div};
use paseo_ui::button::{Place, icon_button};
use paseo_ui::control::Tooltip;
use paseo_ui::floating::Side;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{self, Entry};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, icon};
use paseo_ui::tight::tight;
use paseo_workspaces::subagents::Child;

use super::{Track, TrackEvent, TrackRow, TrackView, label, row_name};
use crate::mark::{self, Backdrop};
use crate::sizes::Sizes;
use crate::{meta, names};

/// Those that are `in_place` do not close the list.
pub(super) fn entries(
    track: &Track,
    in_place: &[Child],
    cx: &Context<TrackView>,
) -> Vec<Entry<TrackEvent>> {
    let finished = track.rows.iter().filter(|row| row.row.is_finished).count();
    let mut entries = vec![];
    if finished > 0 || track.failed.is_some() {
        entries.push(archive_finished(track, finished));
        entries.push(Entry::Separator);
    }
    let rows = track.rows.iter().map(|row| {
        let (view, detaches) = (cx.weak_entity(), track.detaches);
        let shown = Rc::new(row.clone());
        let draw: menu::Draw =
            Rc::new(move |group, window, cx| draw(&shown, detaches, &view, group, window, cx));
        let name = row_name(names::SUBAGENT, &row.row);
        let open = TrackEvent::Open(row.row.child.clone());
        let stays = in_place.contains(&row.row.child);
        Entry::Row(menu::Row::new(name, label(&row.row), open, draw).stays_open(stays))
    });
    entries.extend(rows);
    entries
}

fn archive_finished(track: &Track, finished: usize) -> Entry<TrackEvent> {
    let what = "Archive finished subagents";
    let failed = track.failed;
    let draw: menu::Draw = Rc::new(move |group, window, cx| {
        let theme = cx.theme();
        let bright = theme.colors.foreground;
        let archive = Icon::Archive
            .draw(icon::SM, Sizing::Pointer)
            .text_color(theme.colors.foreground_muted)
            .group_hover(group.clone(), move |icon| icon.text_color(bright));
        let retry = failed.map(|failed| {
            small(format!("Retry ({failed}/{failed})").into(), window, theme)
                .named(names::NOT_ARCHIVED)
                .into_any_element()
        });
        [
            archive.into_any_element(),
            title(what.into(), window, theme)
                .flex_grow(1.)
                .into_any_element(),
        ]
        .into_iter()
        .chain(retry)
        .collect()
    });
    let row = menu::Row::new(
        names::ARCHIVE_FINISHED,
        what,
        TrackEvent::ArchiveFinished,
        draw,
    );
    // What is not done stays to see.
    Entry::Row(row.stays_open(finished != track.rows.len()))
}

pub(super) fn title(text: SharedString, window: &Window, theme: &Theme) -> Div {
    div()
        .flex()
        .min_w_0()
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .text_color(theme.colors.foreground)
        .child(tight(text).shortens())
}

fn small(text: SharedString, window: &Window, theme: &Theme) -> Div {
    div()
        .flex()
        .min_w_0()
        .text_size(theme.font_sizes.sm)
        .line_height(lines(window).1)
        .text_color(theme.colors.foreground_muted)
        .child(tight(text).shortens())
}

fn draw(
    shown: &TrackRow,
    detaches: bool,
    view: &WeakEntity<TrackView>,
    group: &SharedString,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = cx.theme();
    let sizes = Sizes::new(window, cx);
    let row = &shown.row;
    let backdrop = Backdrop::of_panel(group.clone());
    let muted = theme.colors.foreground_muted;
    let sign = Icon::of_provider(&row.provider);
    let icon = mark::tab_icon((sign, icon::SM), muted, &backdrop, theme);
    let icon = mark::tab(icon, Some(row.state), &backdrop, theme);
    let other = shown.other_host.as_ref();
    let place = shown
        .elsewhere
        .as_ref()
        .filter(|place| other.is_some() || !place.is_empty())
        .map(|place| {
            let badge = other.map(|own| {
                let badge = own.badge.clone().draw(theme);
                badge.named(names::host_badge(&own.id)).into_any_element()
            });
            let page = place.change.as_ref().map(|change| change.url.clone());
            let view = view.clone();
            let open = Box::new(move |_: &_, _: &mut Window, cx: &mut App| {
                if let Some(page) = page.clone() {
                    say(&view, TrackEvent::OpenPage(page), cx);
                }
            });
            let line = meta::elsewhere(place, badge, open, sizes, window, theme);
            line.named(row_name(names::SUBAGENT_PLACE, row))
        });
    // Nothing is known of its workspace.
    let host = other.filter(|_| shown.elsewhere.is_none());
    let host = host.map(|own| small(own.label.clone(), window, theme));
    let facts = shown.facts.clone().map(|facts| {
        small(facts.into(), window, theme).named(row_name(names::SUBAGENT_FACTS, row))
    });
    let text = div()
        .flex_grow(1.)
        .flex_shrink(1.)
        .min_w_0()
        .child(title(label(row), window, theme))
        .children(place)
        .children(host)
        .children(facts);
    let mut all = vec![icon.into_any_element(), text.into_any_element()];
    all.extend(buttons(shown, detaches, view, group, sizes, theme).map(Div::into_any_element));
    all
}

/// What can be done with a subagent without opening it.
fn buttons(
    shown: &TrackRow,
    detaches: bool,
    view: &WeakEntity<TrackView>,
    group: &SharedString,
    sizes: Sizes,
    theme: &Theme,
) -> Option<Div> {
    let row = &shown.row;
    let is_agent = matches!(row.child, Child::Agent(_));
    let button = |kind: &str, icon, verb: &str, what: TrackEvent| {
        let view = view.clone();
        let named = (row_name(kind, row), format!("{verb} {}", label(row)));
        let muted = theme.colors.foreground_muted;
        icon_button(named, icon, muted, Place::Block, sizes.sizing, theme)
            .tooltip(Tooltip::new(format!("{verb} subagent"), Side::Top).small())
            .on_click(Box::new(move |_, _, cx| {
                cx.stop_propagation();
                say(&view, what.clone(), cx);
            }))
    };
    let detach = (is_agent && detaches).then(|| {
        let what = TrackEvent::Detach(row.child.clone());
        button(names::DETACH_SUBAGENT, Icon::Unlink, "Detach", what)
    });
    // A provider still needs those that work.
    let archive = (is_agent || row.is_finished).then(|| {
        let what = TrackEvent::Archive(row.child.clone());
        button(names::ARCHIVE_SUBAGENT, Icon::Archive, "Archive", what)
    });
    if detach.is_none() && archive.is_none() {
        return None;
    }
    let buttons = div()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        // The row around them would open the subagent.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(!sizes.shows_all(), |buttons| {
            buttons
                .opacity(0.)
                .group_hover(group.clone(), |buttons| buttons.opacity(1.))
        })
        .children(detach)
        .children(archive);
    Some(buttons)
}

pub(super) fn say(view: &WeakEntity<TrackView>, what: TrackEvent, cx: &mut App) {
    // It is there, because somebody pressed something in it.
    let _ = view.update(cx, |_, cx| cx.emit(what));
}
