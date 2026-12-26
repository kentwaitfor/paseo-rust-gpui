//! Something that the app says between the list of workspaces and the footer, until the user closes
//! it.

use gpui::prelude::*;
use gpui::{Context, Div, EventEmitter, FontWeight, Role, SharedString, Window, div, px};

use crate::control::{Control, Ring};
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, radius};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub name: Name,
    pub title: SharedString,
    pub text: SharedString,
    /// What its button says.
    pub action: SharedString,
}

impl About {
    /// The button that does something about it.
    pub fn act(name: &Name) -> Name {
        Name::of(name.as_str(), "action-0")
    }

    pub fn dismiss(name: &Name) -> Name {
        Name::of(name.as_str(), "dismiss")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutEvent {
    Acted,
    Dismissed,
}

/// It takes no room while there is nothing to say.
#[derive(Default)]
pub struct SidebarCallout {
    about: Option<About>,
}

impl EventEmitter<CalloutEvent> for SidebarCallout {}

impl SidebarCallout {
    pub fn show(&mut self, about: Option<About>, cx: &mut Context<Self>) {
        if self.about != about {
            self.about = about;
            cx.notify();
        }
    }

    fn dismiss_button(name: &Name, cx: &Context<Self>) -> Control {
        let name = About::dismiss(name);
        let group = SharedString::from(name.as_str().to_owned());
        let colors = &cx.theme().colors;
        let bright = colors.foreground;
        let cross = Icon::X
            .draw(px(14.), Sizing::Pointer)
            .text_color(colors.foreground_muted)
            .group_hover(group.clone(), move |icon| icon.text_color(bright));
        let button = div()
            .group(group)
            .named(name.clone())
            .role(Role::Button)
            .aria_label("Dismiss")
            .flex_none()
            .size(px(14.))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(CalloutEvent::Dismissed)))
            .child(cross);
        Control::new(name, button, Ring::Around(radius::BASE))
    }

    fn act_button(about: &About, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let name = About::act(&about.name);
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(about.action.clone())
            .flex_1()
            .min_w_0()
            .flex()
            .justify_center()
            .py_2()
            .px_3()
            .rounded(radius::MD)
            .border_1()
            .border_color(theme.colors.foreground)
            .bg(theme.colors.foreground)
            .active(|button| button.opacity(0.8))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(CalloutEvent::Acted)))
            .child(
                div()
                    .truncate()
                    .text_size(theme.font_sizes.sm)
                    .line_height(lines(window).1)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.colors.surface0)
                    .child(about.action.clone()),
            );
        Control::new(name, button, Ring::Around(radius::MD))
    }

    fn draw(about: &About, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let (line, small_line) = lines(window);
        let title = div()
            .flex_1()
            .min_w_0()
            .line_clamp(2)
            .text_size(theme.font_sizes.base)
            .line_height(line)
            .text_color(theme.colors.foreground)
            .child(about.title.clone());
        let head = div().flex().items_start().gap_2();
        let head = head
            .child(title)
            .child(Self::dismiss_button(&about.name, cx));
        let text = div()
            .text_size(theme.font_sizes.sm)
            .line_height(small_line)
            .text_color(theme.colors.foreground_muted)
            .child(about.text.clone());
        let action = div()
            .flex()
            .mt_2()
            .child(Self::act_button(about, window, cx));
        div().child(
            div()
                .named(about.name.clone())
                .role(Role::Alert)
                .w_full()
                .py_3()
                .px_4()
                .flex()
                .flex_col()
                .gap_2()
                .border_t_1()
                .border_color(theme.colors.border)
                .child(head)
                .child(text)
                .child(action),
        )
    }
}

impl Render for SidebarCallout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.about {
            Some(about) => Self::draw(about, window, cx),
            None => div(),
        }
    }
}
