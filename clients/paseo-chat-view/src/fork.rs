//! Going on from a chat in another one, with the menu that offers it at the end of each turn.

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Role, Stateful, Subscription, Window, div, px};
use paseo_chat::{Footer, Placed};
use paseo_client::creation::Boundary;
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Item, Menu, MenuEvent, Opens};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;
use crate::view::{ChatEvent, ChatView};

const LABEL: &str = "Fork chat from here";
const IN_TAB: &str = "Fork in a new tab";
const IN_WORKSPACE: &str = "Fork in a new workspace";
const DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// Where another agent can go on from a chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forks {
    /// Nowhere, such as in a chat that is only to read.
    Nowhere,
    /// The daemon needs a reply with an ID.
    AfterReplies,
    AfterRows,
}

/// The turn that a chat is forked after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEnd {
    /// The one that runs, with all that is there of it.
    Running,
    /// The one that this row ended.
    Row(String),
}

/// Where the user wants the new chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A new tab beside this one.
    Tab,
    Workspace,
}

/// Another agent goes on from here.
#[derive(Debug, Clone, PartialEq)]
pub struct ForkWish {
    pub turn: TurnEnd,
    pub boundary: Boundary,
    pub target: Target,
}

/// The menu, which belongs to one turn at a time.
pub(crate) struct Fork {
    menu: Entity<Menu<Target>>,
    /// The turn that it was opened for.
    turn: Option<TurnEnd>,
    /// The daemon is asked for what the new chat has to know, which will be there.
    pending: Option<Target>,
    _heard: [Subscription; 2],
}

impl Fork {
    pub(crate) fn new(cx: &mut Context<ChatView>) -> Self {
        let menu = cx.new(|cx| Menu::new(names::FORK_MENU, Opens::Below, cx).least_width(px(220.)));
        Self {
            _heard: [
                cx.observe(&menu, |_, _, cx| cx.notify()),
                cx.subscribe(&menu, |view, _, event, cx| {
                    if let MenuEvent::Chosen(target) = event {
                        view.fork(*target, cx);
                    }
                }),
            ],
            menu,
            turn: None,
            pending: None,
        }
    }

    fn show(&self, cx: &mut App) {
        let item = |name, label, target| {
            let item = Item::new(name, label, target);
            let item = item.icon(Icon::Split).bright_icon().stays_open();
            match self.pending {
                Some(pending) if pending == target => item.pending(label),
                pending => item.disabled(pending.is_some()),
            }
        };
        let tab = item(names::FORK_IN_TAB, IN_TAB, Target::Tab);
        let workspace = item(names::FORK_IN_WORKSPACE, IN_WORKSPACE, Target::Workspace);
        let entries = vec![tab.into(), workspace.into()];
        self.menu.update(cx, |menu, cx| {
            menu.hold(self.pending.is_some());
            menu.show(entries, cx);
        });
    }

    fn is_open(&self, turn: &TurnEnd, cx: &App) -> bool {
        self.turn.as_ref() == Some(turn) && self.menu.read(cx).is_open()
    }
}

impl ChatView {
    /// The button at the end of a turn. `None` if nothing tells the daemon where the turn ends.
    pub(crate) fn fork_button(
        &self,
        turn: TurnEnd,
        view: &Entity<Self>,
        cx: &App,
    ) -> Option<Control> {
        self.boundary(&turn)?;
        let own = &self.fork;
        let is_open = own.is_open(&turn, cx);
        let is_pending = is_open && own.pending.is_some();
        let menu = is_open.then(|| own.menu.clone());
        let name = match &turn {
            TurnEnd::Running => names::FORK_RUNNING,
            TurnEnd::Row(row) => names::fork(row),
        };
        let button = draw(name.clone(), is_open, cx)
            .when(is_pending, |button| button.opacity(0.5))
            .children(menu);
        let tooltip = Tooltip {
            delay: DELAY,
            ..Tooltip::new(LABEL, Side::Top).small()
        };
        let view = view.clone();
        let button = Control::new(name, button, Ring::Around(px(0.)))
            .tooltip(tooltip)
            .disabled(is_pending)
            .on_click(Box::new(move |_, window, cx| {
                view.update(cx, |view, cx| view.offer_fork(turn.clone(), window, cx));
            }));
        Some(button)
    }

    fn footers(&self) -> impl Iterator<Item = &Footer> {
        let rows = self.rows().iter();
        let last = self.shown.footer.as_ref();
        rows.filter_map(|row: &Placed| row.footer.as_ref())
            .chain(last)
    }

    fn boundary(&self, turn: &TurnEnd) -> Option<Boundary> {
        if self.feed.forks == Forks::Nowhere {
            return None;
        }
        let is_working = self.feed.activity.is_working;
        match turn {
            TurnEnd::Running => is_working.then_some(Boundary::Now),
            TurnEnd::Row(row) => {
                let mut footers = self.footers();
                let footer = footers.find(|footer| footer.id == *row)?;
                footer.boundary(self.feed.forks == Forks::AfterRows)
            }
        }
    }

    fn offer_fork(&mut self, turn: TurnEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.fork.turn = Some(turn);
        self.fork.show(cx);
        let menu = self.fork.menu.clone();
        menu.update(cx, |menu, cx| menu.toggle(window, cx));
        cx.notify();
    }

    fn fork(&mut self, target: Target, cx: &mut Context<Self>) {
        let turn = self.fork.turn.clone();
        let Some(turn) = turn.filter(|_| self.fork.pending.is_none()) else {
            return;
        };
        let Some(boundary) = self.boundary(&turn) else {
            return;
        };
        cx.emit(ChatEvent::Fork(ForkWish {
            turn,
            boundary,
            target,
        }));
        self.fork.pending = Some(target);
        self.fork.show(cx);
        cx.notify();
    }

    /// The new chat is there, or it could not be made.
    pub fn forked(&mut self, turn: &TurnEnd, window: &mut Window, cx: &mut Context<Self>) {
        if self.fork.turn.as_ref() == Some(turn) {
            self.close_fork(window, cx);
        }
    }

    fn close_fork(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fork.pending = None;
        self.fork.turn = None;
        self.fork.show(cx);
        let menu = self.fork.menu.clone();
        menu.update(cx, |menu, cx| menu.close(window, cx));
        cx.notify();
    }

    /// The menu goes with its button, such as when the turn that ran is over.
    pub(crate) fn follow_fork(&self, window: &Window, cx: &mut Context<Self>) {
        let is_gone = |turn: &TurnEnd| self.boundary(turn).is_none();
        if self.fork.turn.as_ref().is_some_and(is_gone) {
            cx.defer_in(window, |view, window, cx| view.close_fork(window, cx));
        }
    }
}

fn draw(name: Name, is_open: bool, cx: &App) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let near = colors.foreground;
    let color = if is_open {
        near
    } else {
        colors.foreground_muted
    };
    let group = name.as_str().to_owned();
    let drawing = Icon::Split
        .draw(icon::SM, Sizing::Pointer)
        .text_color(color)
        .group_hover(group.clone(), move |style| style.text_color(near));
    div()
        .named(name)
        .group(group)
        .role(Role::Button)
        .aria_label(LABEL)
        .flex_none()
        .p_1()
        .child(drawing)
}
