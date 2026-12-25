//! The list of the tabs, which a button in the header opens in a narrow window.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FontWeight, SharedString, Subscription, Window,
    div, px,
};
use paseo_ui::button::header_button;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Header, Sizing};
use paseo_ui::picker::{Choice, Look, Opens, Picker, PickerEvent};
use paseo_ui::shell::header_in;
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::Tab;

use crate::mark::{self, Backdrop};
use crate::names;
use crate::tabs::{TabsEvent, draw_unsaved, icon_of, one_line};

pub struct SwitcherView {
    count: usize,
    /// It picks among the tabs themselves, because they say how to draw them.
    picker: Entity<Picker<Tab>>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<TabsEvent> for SwitcherView {}

impl SwitcherView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| {
            Picker::new(names::SWITCHER, "Workspace tabs", Opens::Below, cx).draw_with(draw_row)
        });
        Self {
            count: 0,
            _subscriptions: [
                cx.observe(&picker, |_, _, cx| cx.notify()),
                cx.subscribe(&picker, |_, _, event, cx| {
                    if let PickerEvent::Picked(tab) = event {
                        cx.emit(TabsEvent::Select(tab.subject.clone()));
                    }
                }),
            ],
            picker,
        }
    }

    pub fn show(&mut self, tabs: &[Tab], cx: &mut Context<Self>) {
        if self.count != tabs.len() {
            self.count = tabs.len();
            cx.notify();
        }
        let selected = tabs.iter().find(|tab| tab.is_selected).cloned();
        let choices = tabs.iter().map(|tab| Choice::new(tab.clone(), title(tab)));
        let choices = choices.collect();
        self.picker
            .update(cx, |picker, cx| picker.show(choices, selected, cx));
    }
}

impl Render for SwitcherView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if header_in(window, cx) == Header::Full {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let color = theme.colors.foreground_muted;
        // Its line is as thick as those of the icons beside it.
        let line = icon::TOUCH_MD * (1.75 / 24.);
        let badge = div()
            .min_w_4()
            .min_h_4()
            .px(px(2.))
            .py(px(1.))
            .rounded(radius::SM)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(10.))
            .line_height(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .border(line)
            .border_color(color)
            .text_color(color)
            .child(self.count.to_string());
        let label = format!("Switch tabs ({} open)", self.count);
        let button = header_button(
            (names::SWITCHER_BUTTON, "Switch tabs"),
            Sizing::Touch,
            theme,
        )
        .aria_label(label)
        .rounded(radius::FULL)
        .child(badge);
        let picker = self.picker.clone();
        let button = Control::new(names::SWITCHER_BUTTON, button, Ring::Inside(radius::FULL))
            .on_click(Box::new(move |_, window, cx| {
                picker.update(cx, |picker, cx| picker.open(window, cx));
            }));
        div()
            .relative()
            .flex_none()
            .child(button)
            .child(self.picker.clone())
            .into_any_element()
    }
}

fn title(tab: &Tab) -> SharedString {
    one_line(tab.title.as_deref().unwrap_or("Loading...")).into()
}

/// The original also has a button for a menu at the end of each row.
fn draw_row(choice: &Choice<Tab>, look: Look, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let colors = &theme.colors;
    let size = theme.font_sizes.base;
    let highlight = colors.surface_selected;
    let tab = &choice.value;
    let group: SharedString = names::tab(&tab.subject).as_str().to_owned().into();
    let color = match look.is_chosen || look.is_active {
        true => colors.foreground,
        false => colors.foreground_muted,
    };
    let icon = icon_of(tab);
    let backdrop = Backdrop::of_choice(group.clone(), look.is_active);
    let slot = || {
        div()
            .flex_none()
            .w_4()
            .flex()
            .items_center()
            .justify_center()
    };
    let label = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(colors.foreground)
        .child(choice.label.clone());
    let main = div()
        .group(group)
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
        .p_2()
        .id("tab")
        .hover(move |row| row.bg(highlight))
        .active(move |row| row.bg(highlight))
        .child(slot().child(mark::tab(
            (icon, icon::SM),
            tab.state,
            color,
            &backdrop,
            theme,
        )))
        .child(label);
    let check = look.is_chosen.then(|| {
        let check = Icon::Check.draw(icon::MD, Sizing::Touch);
        slot().child(check.text_color(colors.foreground_muted))
    });
    div()
        .min_h_9()
        .flex()
        .items_center()
        .gap_2()
        .p_1()
        .mx_1()
        .mb_1()
        .when(look.is_active, |row| row.bg(highlight))
        .child(main)
        .children(tab.is_unsaved.then(|| draw_unsaved(tab, theme)))
        .children(check)
        .into_any_element()
}
