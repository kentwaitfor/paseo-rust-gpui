//! What an agent asks before it does something.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Role, SharedString, Stateful, Window, div, percentage, px};
use paseo_chat::{Action, Leave};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::details::{Of, Room, details};
use crate::names;
use crate::texts::Shelf;

/// A plan is above the details of a call, but there are never both.
const PLAN: usize = 1 << 16;

/// A card in the chat that waits for the user.
pub(crate) fn card(name: Name, cx: &App) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    div()
        .named(name)
        .w_full()
        .p_3()
        .rounded(radius::LG)
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface1)
        .flex()
        .flex_col()
}

/// The buttons at the end of such a card: beside each other, or below each other on a phone.
pub(crate) fn buttons(is_compact: bool) -> Div {
    div().flex_none().flex().gap_2().map(|row| {
        if is_compact {
            row.flex_col()
        } else {
            row.flex_wrap().items_center()
        }
    })
}

/// A button of such a card.
pub(crate) struct Button {
    pub(crate) name: Name,
    pub(crate) label: SharedString,
    pub(crate) icon: Icon,
    pub(crate) color: Color,
    pub(crate) background: Color,
    pub(crate) border: Color,
    /// Under a mouse.
    pub(crate) highlight: Color,
    /// What it does is on its way.
    pub(crate) is_busy: bool,
    /// `None` while it does nothing.
    pub(crate) press: Option<Press>,
}

impl Button {
    pub(crate) fn draw(self, window: &Window, cx: &App) -> AnyElement {
        let size = cx.theme().font_sizes.base;
        let content = if self.is_busy {
            let name = Name::of(self.name.as_str(), "spinner");
            spinner(name, SpinnerSize::Small, self.color).into_any_element()
        } else {
            let icon = self.icon.draw(icon::SM, Sizing::Pointer);
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(icon.flex_none().text_color(self.color))
                .child(div().min_w_0().child(self.label.clone()))
                .into_any_element()
        };
        let highlight = self.highlight;
        let button = div()
            .named(self.name.clone())
            .role(Role::Button)
            .aria_label(self.label)
            .max_w_full()
            .py_2()
            .px_3()
            .rounded(radius::MD)
            .border_1()
            .border_color(self.border)
            .bg(self.background)
            .flex()
            .justify_center()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(self.color)
            .when(self.press.is_some(), |button| {
                button
                    .cursor_pointer()
                    .hover(move |style| style.bg(highlight))
                    .active(|style| style.opacity(0.9))
            })
            .child(content);
        let button = Control::new(self.name, button, Ring::Around(radius::MD));
        match self.press {
            Some(press) => button.on_click(press).into_any_element(),
            None => button.into_any_element(),
        }
    }
}

/// How far the user is with a card.
#[derive(Debug, Clone, Default)]
pub(crate) struct Progress {
    /// The last action that the user chose.
    pub(crate) chosen: Option<String>,
    /// The daemon did not answer yet.
    pub(crate) is_answering: bool,
    /// The user closed the plan.
    pub(crate) is_closed: bool,
}

/// What the user does with a card.
pub(crate) enum Move {
    Choose(Action),
    /// Opens or closes the plan.
    Toggle,
}

type Act = Rc<dyn Fn(Move, &mut App)>;

pub(crate) struct Card<'a> {
    pub(crate) id: &'a str,
    pub(crate) leave: &'a Leave,
    pub(crate) progress: &'a Progress,
    pub(crate) act: Act,
    pub(crate) shelf: Shelf,
    pub(crate) is_compact: bool,
}

impl Card<'_> {
    pub(crate) fn draw(&self, window: &Window, cx: &App) -> AnyElement {
        let Self { id, leave, .. } = self;
        let about = leave.about.as_ref().map(|about| describe(about, cx));
        let name = names::approval(id);
        if let (Some(plan), None) = (&leave.plan, &leave.tool) {
            let title = &leave.title;
            return self
                .plan(card(name, cx), title, about, plan, cx)
                .child(self.answers(window, cx))
                .into_any_element();
        }
        let plan = leave.plan.as_ref().map(|plan| {
            let inner = card(Name::of(name.as_str(), "plan"), cx);
            self.plan(inner, "Proposed plan", None, plan, cx)
        });
        let tool = leave.tool.as_ref();
        let of = Of {
            name: name.clone(),
            shelf: self.shelf.clone(),
            growth: None,
        };
        let tool = tool.map(|told| details(&of, told, Room::APPROVAL, window, cx));
        card(name.clone(), cx)
            .my_3()
            .gap_2()
            .child(heading(&leave.title, cx))
            .children(about)
            .children(plan)
            .children(tool)
            .child(self.answers(window, cx))
            .into_any_element()
    }

    fn plan(
        &self,
        card: Stateful<Div>,
        title: &str,
        about: Option<Div>,
        plan: &str,
        cx: &App,
    ) -> Stateful<Div> {
        let is_open = !self.progress.is_closed;
        let turned = if is_open { 0.25 } else { 0. };
        let chevron = Icon::ChevronRight
            .draw(icon::MD, Sizing::Pointer)
            .text_color(cx.theme().colors.foreground_muted)
            .with_transformation(gpui::Transformation::rotate(percentage(turned)));
        let name = names::plan_toggle(self.id);
        let header = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(SharedString::from(title))
            .aria_expanded(is_open)
            .cursor_pointer()
            .min_h_6()
            .flex()
            .items_center()
            .gap_2()
            .child(chevron)
            .child(heading(title, cx));
        let act = self.act.clone();
        let header = Control::new(name, header, Ring::Around(radius::SM))
            .on_click(Box::new(move |_, _, cx| act(Move::Toggle, cx)));
        let body = is_open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(about)
                .child(self.shelf.prose(PLAN, plan))
        });
        card.gap_2().child(header).children(body)
    }

    /// What to say to it.
    fn answers(&self, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let colors = &theme.colors;
        let size = theme.font_sizes.base;
        let question = div()
            .named(names::approval_question(self.id))
            .my_1()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(colors.foreground_muted)
            .child("How would you like to proceed?");
        let actions = self.leave.actions.iter().map(|action| {
            let press = (!self.progress.is_answering).then(|| -> Press {
                let (act, action) = (self.act.clone(), action.clone());
                Box::new(move |_, _, cx| act(Move::Choose(action.clone()), cx))
            });
            Button {
                name: names::approval_action(self.id, &action.id),
                label: SharedString::from(&action.label),
                icon: if action.allows { Icon::Check } else { Icon::X },
                color: if action.is_primary {
                    colors.foreground
                } else {
                    colors.foreground_muted
                },
                background: colors.surface1,
                border: colors.border_accent,
                highlight: colors.surface2,
                // As in Paseo, also after it went wrong.
                is_busy: self.progress.chosen.as_ref() == Some(&action.id),
                press,
            }
            .draw(window, cx)
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(question)
            .child(buttons(self.is_compact).children(actions))
    }
}

fn heading(title: &str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .min_w_0()
        .text_size(theme.font_sizes.base)
        .line_height(px(22.))
        .text_color(theme.colors.foreground)
        .child(SharedString::from(title))
}

fn describe(about: &str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .text_size(theme.font_sizes.base)
        .line_height(px(20.))
        .text_color(theme.colors.foreground_muted)
        .child(SharedString::from(about))
}
