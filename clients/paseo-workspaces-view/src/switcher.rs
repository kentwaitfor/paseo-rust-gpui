//! The list of the tabs, which a button in the header opens in a narrow window.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FontWeight, Pixels, Role,
    SharedString, Subscription, WeakEntity, Window, div, px,
};
use paseo_ui::button::header_button;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Header, Sizing};
use paseo_ui::menu::{Menu, MenuEvent};
use paseo_ui::names::Named;
use paseo_ui::picker::{Choice, Look, Opens, Picker, PickerEvent};
use paseo_ui::shell::header_in;
use paseo_ui::text_button::{Look as Outfit, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::{Launch, Subject, Tab};

use crate::mark::{self, Backdrop};
use crate::names;
use crate::new_tab_menu::NewTab;
use crate::tab_menu::{Surface, TabMenu};
use crate::tabs::{NearFiles, TabsEvent, draw_unsaved, one_line, picture_of};

/// How wide the menu of a tab is where it is not a sheet.
const MENU: Pixels = px(220.);

pub struct SwitcherView {
    tabs: Vec<Tab>,
    /// Of the workspace.
    folder: Option<String>,
    near: NearFiles,
    /// It picks among the tabs themselves, because they say how to draw them.
    picker: Entity<Picker<Tab>>,
    /// Of the tab whose button was pressed last.
    of_tab: Option<(Subject, Entity<Menu<TabsEvent>>, Subscription)>,
    footer: Entity<Footer>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<TabsEvent> for SwitcherView {}

impl SwitcherView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let own = cx.weak_entity();
        let list = own.clone();
        let picker = cx.new(|cx| {
            Picker::new(names::SWITCHER, "Workspace tabs", Opens::Below, cx).draw_with(
                move |choice, look, window, cx| draw_row(&list, choice, look, window, cx),
            )
        });
        let footer = cx.new(|_| Footer {
            list: own,
            can_make: true,
        });
        picker.update(cx, |picker, cx| {
            picker.set_footer(Some(footer.clone().into()), cx);
        });
        Self {
            tabs: vec![],
            folder: None,
            near: NearFiles::default(),
            of_tab: None,
            _subscriptions: [
                cx.observe(&picker, |_, _, cx| cx.notify()),
                cx.subscribe(&picker, |_, _, event, cx| {
                    if let PickerEvent::Picked(tab) = event {
                        cx.emit(TabsEvent::Select(tab.subject.clone()));
                    }
                }),
            ],
            footer,
            picker,
        }
    }

    pub fn show(&mut self, tabs: &[Tab], cx: &mut Context<Self>) {
        if self.tabs.len() != tabs.len() {
            cx.notify();
        }
        self.tabs = tabs.to_vec();
        let selected = tabs.iter().find(|tab| tab.is_selected).cloned();
        let choices = tabs.iter().map(|tab| Choice::new(tab.clone(), title(tab)));
        let choices = choices.collect();
        self.picker
            .update(cx, |picker, cx| picker.show(choices, selected, cx));
    }

    /// Where the files of the tabs are.
    pub fn set_files(&mut self, folder: Option<String>, near: NearFiles) {
        self.folder = folder;
        self.near = near;
    }

    /// Whether another terminal can be made now.
    pub fn can_make_terminal(&mut self, can_make: bool, cx: &mut Context<Self>) {
        self.footer.update(cx, |footer, cx| {
            if footer.can_make != can_make {
                footer.can_make = can_make;
                cx.notify();
            }
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker
            .update(cx, |picker, cx| picker.close(window, cx));
    }

    fn open_menu(&mut self, tab: &Tab, window: &mut Window, cx: &mut Context<Self>) {
        let menu = TabMenu {
            surface: Surface::List,
            tabs: &self.tabs,
            folder: self.folder.as_deref(),
            near: &self.near,
        };
        let (name, entries) = (menu.name(&tab.subject), menu.entries(&tab.subject));
        let menu = cx.new(|cx| {
            let menu = Menu::new(name, Opens::Below, cx).width(MENU);
            let mut menu = menu.sheet_on_phones(Some(title(tab)));
            menu.show(entries, cx);
            menu
        });
        menu.update(cx, |menu, cx| menu.open(window, cx));
        let events = cx.subscribe_in(&menu, window, Self::hear_menu);
        self.of_tab = Some((tab.subject.clone(), menu, events));
        cx.notify();
    }

    /// Only what goes on beside the list closes it. The others may be about several tabs.
    fn hear_menu(
        &mut self,
        _: &Entity<Menu<TabsEvent>>,
        event: &MenuEvent<TabsEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let MenuEvent::Chosen(event) = event {
            if matches!(event, TabsEvent::ShowInFiles(_)) {
                self.close(window, cx);
            }
            cx.emit(event.clone());
        }
        // The button of the tab changes.
        self.picker.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn has_menu(&self, subject: &Subject, cx: &App) -> bool {
        let of_tab = self.of_tab.as_ref();
        of_tab.is_some_and(|(own, menu, _)| own == subject && menu.read(cx).is_open())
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
            .child(self.tabs.len().to_string());
        let label = format!("Switch tabs ({} open)", self.tabs.len());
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
            .children(self.of_tab.as_ref().map(|(_, menu, _)| menu.clone()))
            .into_any_element()
    }
}

fn title(tab: &Tab) -> SharedString {
    one_line(tab.title.as_deref().unwrap_or("Loading...")).into()
}

/// The buttons below the list.
struct Footer {
    list: WeakEntity<SwitcherView>,
    can_make: bool,
}

impl Render for Footer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |name, label, icon, launch, can_make: bool| {
            let list = self.list.clone();
            let press = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                // The buttons go with the list.
                let _ = list.update(cx, |list, cx| {
                    list.close(window, cx);
                    cx.emit(TabsEvent::New(NewTab::Launch(launch)));
                });
            };
            let button = TextButton::new(name, label, Outfit::Second)
                .icon(icon)
                .disabled(!can_make)
                .draw(Sizing::Touch, window, cx)
                .on_click(Box::new(press));
            div().flex_1().flex().flex_col().child(button)
        };
        let agent = button(
            names::SWITCHER_NEW_AGENT,
            "New agent",
            Icon::SquarePen,
            Launch::Agent,
            true,
        );
        let terminal = button(
            names::SWITCHER_NEW_TERMINAL,
            "New terminal",
            Icon::SquareTerminal,
            Launch::Terminal,
            self.can_make,
        );
        div()
            .flex()
            .gap_3()
            .px_6()
            .py_3()
            .child(agent)
            .child(terminal)
    }
}

/// Opens the menu of a tab in the list.
fn menu_button(view: &WeakEntity<SwitcherView>, tab: &Tab, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let lit = theme.colors.surface2;
    let name = names::listed_tab_menu_button(&tab.subject);
    let view = view.clone();
    let is_open = view
        .upgrade()
        .is_some_and(|view| view.read(cx).has_menu(&tab.subject, cx));
    let icon = Icon::Ellipsis.draw(icon::SM, Sizing::Touch);
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(format!("Open menu for {}", title(tab)))
        .flex_none()
        .size_7()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .active(move |button| button.bg(lit))
        .when(is_open, |button| button.bg(lit))
        .child(icon.text_color(theme.colors.foreground_muted));
    let tab = tab.clone();
    Control::new(name, button, Ring::Inside(radius::MD)).on_click(Box::new(move |_, window, cx| {
        // Else it would also choose the tab.
        cx.stop_propagation();
        // The list goes with the view.
        let _ = view.update(cx, |view, cx| view.open_menu(&tab, window, cx));
    }))
}

fn draw_row(
    view: &WeakEntity<SwitcherView>,
    choice: &Choice<Tab>,
    look: Look,
    window: &Window,
    cx: &App,
) -> AnyElement {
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
    let backdrop = Backdrop::of_choice(group.clone(), look.is_active);
    let picture = picture_of(tab, color, &backdrop, theme);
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
        .child(slot().child(mark::tab(picture, tab.state, &backdrop, theme)))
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
        .child(menu_button(view, tab, cx))
        .into_any_element()
}
