//! What a person can do with the repository: the likely next step, and a menu with the rest.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, EventEmitter, MouseButton, Pixels, Role, SharedString, Stateful};
use gpui::{Subscription, Window, div, px};
use paseo_git_actions::{Action, Actions, Forge, Offer, Progress};
use paseo_ui::button::Place;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::loader::spinner_of;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::shortcuts::KeyHint;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::tight;

use crate::names;

/// Where the button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitButtonStyle {
    /// In the header of a workspace: the first action, and an arrow for the others.
    Split,
    /// In the panel of changes: only a menu, with all of them.
    Menu,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitEvent {
    Run(Action),
    /// It can't be done now. Say why.
    Refused(SharedString),
}

pub struct GitButton {
    style: GitButtonStyle,
    actions: Actions,
    /// The keys that archive a workspace.
    archives: Option<KeyHint>,
    menu: Entity<Menu<Action>>,
    _menu: Subscription,
}

impl EventEmitter<GitEvent> for GitButton {}

impl GitButton {
    pub fn new(style: GitButtonStyle, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| Menu::new(names::GIT_MENU, Opens::BelowAtEnd, cx));
        Self {
            style,
            actions: Actions::default(),
            archives: None,
            _menu: cx.subscribe(&menu, |button, _, event, cx| match event {
                MenuEvent::Chosen(action) => button.press(*action, cx),
                MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
            }),
            menu,
        }
    }

    /// What is offered now. It can be called at every change.
    pub fn show(&mut self, actions: Actions, cx: &mut Context<Self>) {
        if self.actions != actions {
            self.actions = actions;
            self.fill(cx);
        }
    }

    /// The keys that archive a workspace, to show them in the menu.
    pub fn set_archives(&mut self, keys: Option<KeyHint>, cx: &mut Context<Self>) {
        if self.archives != keys {
            self.archives = keys;
            self.fill(cx);
        }
    }

    fn fill(&self, cx: &mut Context<Self>) {
        let offers: Vec<_> = match self.style {
            GitButtonStyle::Split => self.actions.others.iter().collect(),
            GitButtonStyle::Menu => self.actions.all().collect(),
        };
        let mut entries = vec![];
        for offer in offers {
            if offer.starts_group && !entries.is_empty() {
                entries.push(Entry::Separator);
            }
            entries.push(self.item(offer).into());
        }
        self.menu.update(cx, |menu, cx| menu.show(entries, cx));
        cx.notify();
    }

    fn item(&self, offer: &Offer) -> Item<Action> {
        let action = offer.action;
        let item = Item::new(names::git_item(action), offer.label.clone(), action);
        let (icon, color) = drawing(action, &self.actions.forge);
        let item = match color {
            Some(color) => item.colored_icon(icon, icon::MD, Color::hex(color)),
            None => item.icon(icon),
        }
        .disabled(offer.is_disabled);
        let item = match offer.progress {
            Progress::Idle => item,
            Progress::Running => item.pending(offer.running.clone()),
            Progress::Done => item.done(offer.done.clone()),
        };
        let item = if offer.refusal.is_some() {
            item.muted()
        } else {
            item
        };
        let item = if offer.closes_menu() {
            item
        } else {
            item.stays_open()
        };
        match (action, &self.archives) {
            (Action::Archive, Some(keys)) => item.shortcut(*keys),
            _ => item,
        }
    }

    pub const fn actions(&self) -> &Actions {
        &self.actions
    }

    /// As if the user chose it here.
    pub fn press(&self, action: Action, cx: &mut Context<Self>) {
        let offer = self.actions.all().find(|offer| offer.action == action);
        let Some(offer) = offer.filter(|offer| !offer.is_disabled) else {
            return;
        };
        cx.emit(match &offer.refusal {
            Some(reason) => GitEvent::Refused(reason.clone().into()),
            None => GitEvent::Run(action),
        });
    }

    fn split(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let first = self.actions.first.as_ref()?;
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        let border = theme.colors.border_accent;
        let size = theme.font_sizes.base;
        let content = if first.progress == Progress::Running {
            // The ring is smaller than its place.
            let ring = spinner_of(names::GIT_RUNNING, px(16.), theme.colors.foreground);
            div()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .child(ring)
        } else {
            let (icon, color) = drawing(first.action, &self.actions.forge);
            let icon = icon.draw(icon::MD, sizing);
            div()
                .flex()
                .items_center()
                .map(|content| match is_compact {
                    true => content.gap_2(),
                    false => content.gap_1(),
                })
                .child(icon.text_color(color.map_or(theme.colors.foreground_muted, Color::hex)))
                .child(
                    div()
                        .text_size(size)
                        .line_height(line_height(size, window))
                        .text_color(theme.colors.foreground)
                        .whitespace_nowrap()
                        .child(tight(first.text().to_owned())),
                )
        };
        let button = part(names::GIT_FIRST, first.label.clone().into(), theme)
            .px(if is_compact { px(12.) } else { px(8.) })
            .rounded_l(radius::MD)
            .child(content);
        let action = first.action;
        let button = if first.is_disabled {
            button.opacity(0.6)
        } else {
            button
        };
        let press = cx.listener(move |button, _, _, cx| button.press(action, cx));
        let button = Control::new(names::GIT_FIRST, button, Ring::Missing);
        let button = button.on_click(Box::new(press));
        let split = div()
            .h(height(sizing))
            .flex_none()
            .flex()
            .rounded(radius::MD)
            .border_1()
            .border_color(border)
            .child(button);
        if self.actions.others.is_empty() {
            return Some(split);
        }
        let arrow = Icon::ChevronDown.draw(icon::MD, sizing);
        let arrow = part(names::GIT_ARROW, "More options".into(), theme)
            .w(height(sizing))
            .rounded_r(radius::MD)
            .border_l_1()
            .border_color(border)
            .child(arrow.text_color(theme.colors.foreground_extra_muted));
        Some(split.child(self.opens(names::GIT_ARROW, arrow, px(0.), cx)))
    }

    fn menu_only(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        self.actions.all().next()?;
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        let branch = Icon::GitBranch.draw(icon::MD, sizing);
        let arrow = Icon::ChevronDown.draw(icon::XS, sizing);
        let button = part(names::GIT_OPENS_MENU, "Workspace actions".into(), theme)
            .h(height(sizing))
            .w(if is_compact { px(48.) } else { px(42.) })
            .gap_1()
            .rounded(radius::MD)
            .border_1()
            .border_color(theme.colors.border_accent)
            .child(branch.text_color(theme.colors.foreground_muted))
            .child(arrow.text_color(theme.colors.foreground_extra_muted));
        Some(div().child(self.opens(names::GIT_OPENS_MENU, button, px(1.), cx)))
    }

    /// A button that opens the menu. The menu counts from the outside of its `border`.
    fn opens(
        &self,
        name: Name,
        button: Stateful<Div>,
        border: Pixels,
        cx: &Context<Self>,
    ) -> Control {
        let menu = self.menu.clone();
        let is_open = menu.read(cx).is_open();
        let toggled = menu.clone();
        let button = button
            .aria_expanded(is_open)
            .when(is_open, |button| button.bg(cx.theme().colors.surface2));
        Control::new(name, button, Ring::Missing)
            .on_click(Box::new(move |_, window, cx| {
                toggled.update(cx, |menu, cx| menu.toggle(window, cx));
            }))
            .child(div().absolute().inset(-border).child(menu))
    }
}

/// Paseo gives a control with a frame in a header the size of a small one for a finger.
fn height(sizing: Sizing) -> gpui::Pixels {
    match sizing {
        Sizing::Pointer => Place::Header.size(sizing),
        Sizing::Touch => px(32.),
    }
}

/// Something to press in the frame of the button.
fn part(name: Name, label: SharedString, theme: &Theme) -> Stateful<Div> {
    let ground = theme.colors.surface2;
    div()
        .named(name)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        // Otherwise pressing it would also move the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .hover(move |part| part.bg(ground))
        .active(move |part| part.bg(ground))
}

/// What stands for an action, and its color, such as `0x20744A`, if it has one of its own.
pub const fn drawing(action: Action, forge: &Forge) -> (Icon, Option<u32>) {
    let icon = match action {
        Action::Commit => Icon::GitCommit,
        Action::Pull => Icon::Download,
        Action::Push => Icon::Upload,
        Action::PullAndPush => Icon::ArrowDownUp,
        Action::Request
        | Action::MergeRequest(_)
        | Action::EnableAutoMerge(_)
        | Action::DisableAutoMerge => return mark(forge),
        Action::MergeBranch => Icon::GitMerge,
        Action::MergeFromBase => Icon::RefreshCcw,
        Action::Archive => Icon::Archive,
    };
    (icon, None)
}

/// The mark of a host. Its color is the same in every theme.
const fn mark(forge: &Forge) -> (Icon, Option<u32>) {
    match forge {
        Forge::GitHub => (Icon::GitHub, None),
        Forge::GitLab => (Icon::GitLab, Some(0xfc_6d_26)),
        Forge::Gitea => (Icon::Gitea, Some(0x60_99_26)),
        Forge::Forgejo => (Icon::Forgejo, Some(0xfb_92_3c)),
        Forge::Codeberg => (Icon::Codeberg, Some(0x21_85_d0)),
        Forge::Other(_) => (Icon::GitPullRequest, None),
    }
}

impl Render for GitButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = match self.style {
            GitButtonStyle::Split => self.split(window, cx),
            GitButtonStyle::Menu => self.menu_only(window, cx),
        };
        div().flex_none().children(button)
    }
}
