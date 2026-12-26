//! The card beside the row that the mouse or the keyboard is on: more about the workspace, some of it to copy.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Div, FontWeight, MouseButton, Pixels, Role,
    SharedString, Stateful, Subscription, Task, Window, div, px,
};
use paseo_content::diff::compact;
use paseo_ui::color::Color;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::overlay;
use paseo_ui::side_card::{FADE, GRACE, side_card};
use paseo_ui::theme::{ActiveTheme, Theme, icon};
use paseo_ui::tight::tight;
use paseo_workspaces::{ChangeRequest, CheckKind, Workspace, WorkspaceKey};

use crate::view::{ListEvent, ListView, Look};
use crate::{mark, meta, names};

const COPIED: Duration = Duration::from_secs(2);

/// What can be copied from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Branch,
    Folder,
}

struct Card {
    key: WorkspaceKey,
    count: usize,
    /// The keyboard is on its row, so it stays wherever the mouse is.
    has_keyboard: bool,
    /// The mouse is away, and it goes at the end of this.
    going: Option<Task<()>>,
    copied: Vec<(Part, Task<()>)>,
    /// Where its row is.
    row: Rc<Cell<Bounds<Pixels>>>,
    _escape: Subscription,
}

#[derive(Default)]
pub(crate) struct Cards {
    open: Option<Card>,
    /// They fade while another one can be open already.
    leaving: Vec<(WorkspaceKey, usize, Task<()>)>,
    /// Escape closed the card of the row here, and the mouse is still on it.
    dismissed: Option<Bounds<Pixels>>,
    count: usize,
}

impl ListView {
    pub(crate) fn open_card(
        &mut self,
        key: &WorkspaceKey,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection.is_some() || self.moving.own.read(cx).is_dragging() {
            // It would cover the rows that the user picks next, or moves something to.
            return;
        }
        // After a key GPUI tells that the mouse left and came again, though it only moved.
        let mouse = window.mouse_position();
        self.cards.dismissed.take_if(|row| !row.contains(&mouse));
        if self.cards.dismissed.is_some() {
            return;
        }
        if let Some(card) = self.cards.open.as_mut().filter(|card| card.key == *key) {
            card.going = None;
            return;
        }
        self.leave_card(cx);
        self.cards.count += 1;
        let view = cx.weak_entity();
        let escape = cx.intercept_keystrokes(move |event, _, cx| {
            let keys = &event.keystroke;
            if keys.key != "escape" || keys.modifiers.modified() {
                return;
            }
            let has_left = view.update(cx, |view, cx| {
                // A menu or question over it goes first.
                let is_first = !overlay::is_open(cx);
                if is_first {
                    let open = view.cards.open.as_ref();
                    view.cards.dismissed = open.map(|card| card.row.get());
                    view.leave_card(cx);
                }
                is_first
            });
            if has_left.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        self.cards.open = Some(Card {
            key: key.clone(),
            count: self.cards.count,
            has_keyboard: false,
            going: None,
            copied: vec![],
            row: Rc::default(),
            _escape: escape,
        });
        cx.notify();
    }

    /// Something opened that it would lie over.
    pub(crate) fn drop_card(&mut self, cx: &mut Context<Self>) {
        if self.cards.open.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn leave_card(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.cards.open.take() else {
            return;
        };
        let count = card.count;
        let gone = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(FADE).await;
            let _ = view.update(cx, |view, cx| {
                view.cards.leaving.retain(|(_, own, _)| *own != count);
                cx.notify();
            });
        });
        self.cards.leaving.push((card.key, count, gone));
        cx.notify();
    }

    /// The keyboard came to a row, or left it.
    pub(crate) fn focus_card(
        &mut self,
        key: &WorkspaceKey,
        is_on: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if is_on {
            self.cards.dismissed = None;
            self.open_card(key, window, cx);
        }
        let Some(card) = self.cards.open.as_mut().filter(|card| card.key == *key) else {
            return;
        };
        card.has_keyboard = is_on;
        if !is_on {
            let count = card.count;
            self.follow_mouse(count, false, cx);
        }
    }

    fn follow_mouse(&mut self, count: usize, is_near: bool, cx: &mut Context<Self>) {
        let Some(card) = self.cards.open.as_mut().filter(|own| own.count == count) else {
            return;
        };
        if is_near || card.has_keyboard {
            card.going = None;
        } else if card.going.is_none() {
            card.going = Some(cx.spawn(async move |view, cx| {
                cx.background_executor().timer(GRACE).await;
                let _ = view.update(cx, |view, cx| view.leave_card(cx));
            }));
        }
    }

    /// Closes it at once if its row can't have one any more.
    pub(crate) fn check_card(&mut self, look: &Look, cx: &Context<Self>) {
        let Some(card) = &self.cards.open else {
            return;
        };
        let key = &card.key;
        let is_busy = self.fields.contains_key(key) || self.open_menu_of(key, cx) == Some(true);
        let own = self.workspace(key);
        let is_there = own.is_some_and(|own| !own.is_archiving);
        let is_picking = self.selection.is_some();
        if look.sizes.shows_all() || is_busy || is_picking || !is_there {
            self.cards.open = None;
        }
    }

    pub(crate) fn cards_of(
        &self,
        own: &Workspace,
        look: &Look,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let open = self.cards.open.iter().filter(|card| card.key == own.key);
        let open = open.map(|card| {
            let (view, count) = (cx.weak_entity(), card.count);
            let copied: Vec<_> = card.copied.iter().map(|(part, _)| *part).collect();
            let content = content(own, &copied, look, cx);
            let moved = move |is_near, _: &mut _, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.follow_mouse(count, is_near, cx));
            };
            side_card(count, false, content, card.row.clone(), moved).into_any_element()
        });
        let leaving = self.cards.leaving.iter();
        let leaving = leaving.filter(|(key, _, _)| *key == own.key);
        let leaving = leaving.map(|(_, count, _)| {
            let content = content(own, &[], look, cx);
            side_card(*count, true, content, Rc::default(), |_, _, _| {}).into_any_element()
        });
        open.chain(leaving).collect()
    }

    fn copy(&mut self, part: Part, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let Some(card) = &mut self.cards.open else {
            return;
        };
        let count = card.count;
        let over = cx.spawn(async move |view, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = view.update(cx, |view, cx| {
                if let Some(card) = view.cards.open.as_mut().filter(|own| own.count == count) {
                    card.copied.retain(|(own, _)| *own != part);
                    cx.notify();
                }
            });
        });
        card.copied.retain(|(own, _)| *own != part);
        card.copied.push((part, over));
        cx.notify();
    }
}

/// How many lines are new and gone, in the size of the text around them.
pub(crate) fn changed_lines((new, gone): (u64, u64), theme: &Theme) -> Div {
    let signals = &theme.colors.signals;
    let count = |sign: char, count, color| {
        let count = tight(format!("{sign}{}", compact(count)));
        div().text_color(color).child(count)
    };
    div()
        .flex_none()
        .h(px(20.))
        .flex()
        .items_center()
        .gap_1()
        .child(count('+', new, signals.status_success))
        .child(count('-', gone, signals.status_danger))
}

fn content(own: &Workspace, copied: &[Part], look: &Look, cx: &Context<ListView>) -> Stateful<Div> {
    let theme = cx.theme();
    let change = own.change.as_ref();
    let diff = own.diff.map(|diff| {
        line()
            .child(small(Icon::FileDiff, theme.colors.foreground_muted, look))
            .child(changed_lines(diff, theme))
    });
    let host = line()
        .child(small(Icon::Server, theme.colors.foreground_muted, look))
        .child(value(names::CARD_HOST, own.host_name.clone()));
    let branch = own.branch.clone().map(|branch| {
        let copy = (branch.clone(), branch, "Copy branch name");
        copyable(Part::Branch, copy, copied, look, cx)
    });
    let folder = own.folder_label.clone().map(|label| {
        let folder = own.folder.clone().unwrap_or_default();
        copyable(Part::Folder, (label, folder, "Copy path"), copied, look, cx)
    });
    let checks = change.and_then(|change| {
        let counts = change.counts.as_ref()?;
        let line = div().h(px(1.)).bg(theme.colors.border);
        Some([line.into_any_element(), checks(change, counts, look, cx)])
    });
    div()
        .named(names::CARD)
        .role(Role::Menu)
        .aria_label("Workspace scripts")
        .w(px(260.))
        .pt_2()
        .flex()
        .flex_col()
        .font_weight(FontWeight::NORMAL)
        .text_size(theme.font_sizes.sm)
        .line_height(look.line)
        .text_color(theme.colors.foreground_muted)
        .child(
            div()
                .px_3()
                .pb_2()
                .text_size(theme.font_sizes.base)
                .line_height(look.title_line)
                .text_color(theme.colors.foreground)
                .child(div().named(names::CARD_NAME).child(own.name.clone())),
        )
        .children(change.map(|change| self::change(change, look, cx)))
        .children(diff)
        .child(host)
        .children(branch)
        .children(folder)
        .children(checks.into_iter().flatten())
}

fn line() -> Div {
    div().px_3().pb_2().flex().items_center().gap(px(6.))
}

fn small(drawing: Icon, color: Color, look: &Look) -> gpui::Svg {
    drawing.draw(icon::XS, look.sizes.sizing).text_color(color)
}

fn value(name: Name, text: String) -> Stateful<Div> {
    div().named(name).flex_1().min_w_0().truncate().child(text)
}

/// Another icon takes the place of the first one while the mouse is on the group.
fn swapping(
    first: impl IntoElement,
    group: &SharedString,
    second: Icon,
    look: &Look,
    theme: &Theme,
) -> Div {
    div()
        .relative()
        .size(icon::XS)
        .flex_none()
        .child(
            div()
                .group_hover(group.clone(), |icon| icon.opacity(0.))
                .child(first),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .opacity(0.)
                .group_hover(group.clone(), |icon| icon.opacity(1.))
                .child(small(second, theme.colors.foreground, look)),
        )
}

fn copyable(
    part: Part,
    (text, copy, label): (String, String, &'static str),
    copied: &[Part],
    look: &Look,
    cx: &Context<ListView>,
) -> AnyElement {
    let theme = cx.theme();
    let (name, drawing) = match part {
        Part::Branch => (names::CARD_BRANCH, Icon::GitBranch),
        Part::Folder => (names::CARD_FOLDER, Icon::Folder),
    };
    let own = SharedString::from(name.as_str().to_owned());
    let (muted, foreground) = (theme.colors.foreground_muted, theme.colors.foreground);
    let is_copied = copied.contains(&part);
    let icon = match is_copied {
        true => div().child(small(Icon::Check, foreground, look)),
        false => swapping(small(drawing, muted, look), &own, Icon::Copy, look, theme),
    };
    line()
        .group(own)
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .when(is_copied, |line| line.text_color(foreground))
        .hover(move |line| line.text_color(foreground))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |view, _, _, cx| {
            cx.stop_propagation();
            view.copy(part, copy.clone(), cx);
        }))
        .child(icon)
        .child(value(name, text))
        .into_any_element()
}

fn change(change: &ChangeRequest, look: &Look, cx: &Context<ListView>) -> AnyElement {
    let theme = cx.theme();
    let group = SharedString::from("card-change");
    let foreground = theme.colors.foreground;
    let (drawing, color) = meta::change_icon(change.state, theme);
    let open = ListView::on_press(ListEvent::OpenPage(change.url.clone()), cx);
    line()
        .group(group.clone())
        .named(names::CARD_CHANGE)
        .role(Role::Link)
        .aria_label(change.label())
        .line_height(px(14.))
        .hover(move |line| line.text_color(foreground))
        .active(|line| line.opacity(0.82))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            open(event, window, cx);
        })
        .child(swapping(
            small(drawing, color, look),
            &group,
            Icon::ExternalLink,
            look,
            theme,
        ))
        .child(change.number.to_string())
        .into_any_element()
}

fn checks(
    change: &ChangeRequest,
    counts: &[(CheckKind, usize)],
    look: &Look,
    cx: &Context<ListView>,
) -> AnyElement {
    let theme = cx.theme();
    let group = SharedString::from("card-checks");
    let (foreground, hovered) = (theme.colors.foreground, theme.colors.surface2);
    let labels = counts
        .iter()
        .map(|(kind, count)| format!(", {}: {count}", kind.label()));
    let label = format!("Checks{}", labels.collect::<String>());
    let open = ListView::on_press(ListEvent::OpenPage(change.checks_page()), cx);
    let pills = counts.iter().map(|(kind, count)| {
        let (drawing, color) = check_icon(*kind, look, theme);
        div()
            .flex()
            .items_center()
            .gap(px(3.))
            .text_color(color)
            .child(drawing.text_color(color))
            .child(count.to_string())
    });
    let forge = small(
        Icon::of_forge(&change.forge),
        theme.colors.foreground_muted,
        look,
    );
    div()
        .group(group.clone())
        .named(names::CARD_CHECKS)
        .role(Role::Link)
        .aria_label(label)
        .min_h(px(28.))
        .px_3()
        .py(px(6.))
        .flex()
        .items_center()
        .gap(px(6.))
        .hover(move |line| line.bg(hovered).text_color(foreground))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            open(event, window, cx);
        })
        .child(swapping(forge, &group, Icon::ExternalLink, look, theme))
        .child("Checks")
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .children(pills),
        )
        .into_any_element()
}

fn check_icon(kind: CheckKind, look: &Look, theme: &Theme) -> (gpui::Svg, Color) {
    let signals = &theme.colors.signals;
    let icon = |drawing: Icon| drawing.draw(icon::XS, look.sizes.sizing);
    match kind {
        CheckKind::Passed => (icon(Icon::CircleCheck), signals.status_success),
        CheckKind::Failed => (icon(Icon::CircleX), signals.status_danger),
        CheckKind::Warning => (icon(Icon::CircleX), signals.status_warning),
        CheckKind::ActionRequired => (mark::gear(icon::XS), signals.status_warning),
        CheckKind::Manual => (mark::gear(icon::XS), theme.colors.foreground_muted),
        CheckKind::Pending => (icon(Icon::CircleDot), signals.status_warning),
    }
}
