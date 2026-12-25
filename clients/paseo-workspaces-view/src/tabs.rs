//! The row with the tabs of an open workspace.
//!
//! In a narrow window the original has a list in the header in its place.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, EventEmitter, Pixels, Role, ScrollHandle, SharedString, Window,
    container_query, div, px,
};
use jiff::Zoned;
use paseo_ui::control::{Control, Details, Press, Ring};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, radius};
use paseo_workspaces::{Subject, Tab, tab_widths};

use crate::ago::ago;
use crate::mark::{self, Backdrop};
use crate::names;
use crate::sizes::Sizes;

/// With the line below it.
const HEIGHT: Pixels = px(36.);
/// The place of the buttons for a new tab and for another pane, which are still to come.
const FOR_BUTTONS: f32 = 36. + 27.;
/// What a title gets beyond what its letters need.
const SPARE: f32 = 4.;
const DELAY: Duration = Duration::from_millis(400);

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabsEvent {
    Select(Subject),
}

pub struct TabsView {
    tabs: Vec<Tab>,
    scroll: ScrollHandle,
    clock: Rc<dyn Fn(&App) -> Zoned>,
}

impl EventEmitter<TabsEvent> for TabsView {}

impl TabsView {
    /// `clock` tells the time where the user is.
    pub fn new(clock: impl Fn(&App) -> Zoned + 'static) -> Self {
        Self {
            tabs: vec![],
            scroll: ScrollHandle::new(),
            clock: Rc::new(clock),
        }
    }

    pub fn show(&mut self, tabs: Vec<Tab>, cx: &mut Context<Self>) {
        if self.tabs == tabs {
            return;
        }
        let selected = |tabs: &[Tab]| tabs.iter().position(|tab| tab.is_selected);
        let subject = |tabs: &[Tab]| selected(tabs).map(|at| tabs[at].subject.clone());
        if subject(&self.tabs) != subject(&tabs)
            && let Some(at) = selected(&tabs)
        {
            self.scroll.scroll_to_item(at);
        }
        self.tabs = tabs;
        cx.notify();
    }

    fn on_press(subject: &Subject, cx: &Context<Self>) -> Press {
        let (view, subject) = (cx.weak_entity(), subject.clone());
        Box::new(move |_, _, cx| {
            // It is there, because somebody pressed something in it.
            let _ = view.update(cx, |_, cx| cx.emit(TabsEvent::Select(subject.clone())));
        })
    }

    fn draw(&self, room: Pixels, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let titles = self.tabs.iter().map(|tab| {
            let letters = text_width(title(tab), theme.font_sizes.base, window);
            f32::from(letters.ceil()) + SPARE
        });
        let widths = tab_widths(f32::from(room) - FOR_BUTTONS, &titles.collect::<Vec<_>>());
        let now = (self.clock)(cx);
        let tabs = self.tabs.iter().zip(widths).map(|(tab, width)| {
            let button = draw_tab(tab, px(width), &now, window, theme);
            // Half of the space between two of them.
            div()
                .flex_none()
                .mx(px(2.))
                .child(button.on_click(Self::on_press(&tab.subject, cx)))
        });
        div()
            .named(names::TABS_SCROLL)
            .size_full()
            .overflow_x_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .items_center()
            .px_1()
            .children(tabs)
    }
}

impl Render for TabsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Sizes::new(window, cx).is_touch() {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let view = cx.entity();
        div()
            .named(names::TABS)
            .w_full()
            .h(HEIGHT)
            .flex_none()
            .border_b_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface0)
            .child(container_query(move |size, window, cx| {
                view.update(cx, |view, cx| {
                    view.draw(size.width, window, cx).into_any_element()
                })
            }))
            .into_any_element()
    }
}

/// While it has none, its tab is as wide as this needs.
fn title(tab: &Tab) -> &str {
    let unnamed = match tab.subject {
        Subject::Agent(_) => "Agent",
        Subject::Terminal(_) => "Terminal",
    };
    tab.title.as_deref().unwrap_or(unnamed)
}

fn text_width(text: &str, size: Pixels, window: &Window) -> Pixels {
    let text = one_line(text);
    let run = window.text_style().to_run(text.len());
    let texts = window.text_system();
    texts.shape_line(text.into(), size, &[run], None).width()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn draw_tab(tab: &Tab, width: Pixels, now: &Zoned, window: &Window, theme: &Theme) -> Control {
    let name = names::tab(&tab.subject);
    let group = SharedString::from(name.as_str().to_owned());
    let colors = &theme.colors;
    let (hovered, foreground) = (colors.surface_hover, colors.foreground);
    let base = theme.font_sizes.base;
    let color = match tab.is_selected {
        true => foreground,
        false => colors.foreground_muted,
    };
    let label: AnyElement = match &tab.title {
        Some(title) => div()
            .min_w_0()
            .truncate()
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(color)
            .group_hover(group.clone(), move |text| text.text_color(foreground))
            .child(one_line(title))
            .into_any_element(),
        None => div()
            .w(px(96.))
            .min_w_0()
            .h(px(10.))
            .rounded(radius::FULL)
            .bg(colors.surface3)
            .opacity(0.9)
            .into_any_element(),
    };
    let whole = one_line(tab.title.as_deref().unwrap_or("Loading..."));
    let backdrop = Backdrop::of_tab(group.clone(), tab.is_selected);
    let icon = match tab.subject {
        Subject::Agent(_) => Icon::Bot,
        Subject::Terminal(_) => Icon::Terminal,
    };
    let button = div()
        .group(group)
        .named(name.clone())
        .role(Role::Button)
        .aria_label(whole.clone())
        .aria_selected(tab.is_selected)
        .w(width)
        .h(px(28.))
        .px_2()
        .rounded(radius::MD)
        .flex()
        .items_center()
        .gap_1()
        .map(|button| match tab.is_selected {
            true => button.bg(colors.surface_selected),
            false => button.hover(move |button| button.bg(hovered)),
        })
        .child(mark::tab(icon, tab.state, color, &backdrop, theme))
        .child(label);
    let details = match &tab.subject {
        Subject::Agent(id) => details_of_agent(id, tab, whole, now, window, theme),
        Subject::Terminal(_) => div()
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(foreground)
            .child(whole),
    };
    Control::new(name, button, Ring::Around(radius::MD)).details(Details {
        side: Side::Bottom,
        delay: DELAY,
        content: details.into_any_element(),
    })
}

/// What a tab tells while a mouse rests on it.
fn details_of_agent(
    id: &str,
    tab: &Tab,
    title: String,
    now: &Zoned,
    window: &Window,
    theme: &Theme,
) -> Div {
    let colors = &theme.colors;
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let id: String = id.chars().take(7).collect();
    let activity = tab.last_activity.map(|time| in_words(ago(time, now).0));
    div()
        .max_w(px(420.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .truncate()
                .text_size(base)
                .line_height(line_height(base, window))
                .text_color(colors.foreground)
                .child(shortened(title)),
        )
        .child(
            div()
                .flex()
                .gap_1()
                .text_size(small)
                .line_height(line_height(small, window))
                .text_color(colors.foreground_muted)
                .child(id)
                .when_some(activity, |line, activity| {
                    let dot = div().text_color(colors.foreground_extra_muted).child("·");
                    line.child(dot).child(activity)
                }),
        )
}

fn shortened(title: String) -> String {
    const MOST: usize = 80;
    if title.encode_utf16().count() <= MOST {
        return title;
    }
    let mut units = 0;
    let fits = |letter: &char| {
        units += letter.len_utf16();
        units < MOST
    };
    let start: String = title.chars().take_while(fits).collect();
    format!("{}…", start.trim_end())
}

/// Dates stay as they are.
fn in_words(ago: String) -> String {
    match &*ago {
        "now" => "just now".into(),
        _ if ago.starts_with(|first: char| first.is_ascii_digit()) => format!("{ago} ago"),
        _ => ago,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_title_ends_with_dots() {
        assert_eq!(shortened("a".repeat(80)), "a".repeat(80));
        assert_eq!(shortened("a".repeat(81)), format!("{}…", "a".repeat(79)));
        let spaced = format!("{} {}", "a".repeat(78), "b".repeat(9));
        assert_eq!(shortened(spaced), format!("{}…", "a".repeat(78)));
    }

    #[test]
    fn times_read_as_words() {
        for (short, long) in [("now", "just now"), ("5m", "5m ago"), ("Jan 15", "Jan 15")] {
            assert_eq!(in_words(short.into()), long);
        }
    }
}
