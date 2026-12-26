//! What is in such a sheet: its header, and below that what the tab would show.

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Entity, EventEmitter, SharedString, Subscription, Window,
    div, px,
};
use paseo_ui::button::{Place, icon_button};
use paseo_ui::control::{Press, Tooltip};
use paseo_ui::file_actions::{OpenFileAction, OpenFileOffers};
use paseo_ui::file_icon::FileIcon;
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Menu, MenuEvent, Opens};
use paseo_ui::pointer::sizing;
use paseo_ui::sheet::{Action, TabHeader};
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;

/// What is before the title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    Icon(Icon),
    /// The icon of a file with this name.
    File(SharedString),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneHeader {
    pub mark: Mark,
    pub title: SharedString,
    /// Whether it can leave the sheet and be a tab.
    pub may_be_tab: bool,
    /// If it is a file.
    pub file: Option<OpenFileOffers>,
}

/// What the user wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneEvent {
    /// Also the list that it was chosen from, if there is one.
    Close,
    /// To that list.
    Back,
    OpenAsTab,
    /// After [`OpenFileAction::ShowInTree`] comes a [`PaneEvent::Close`], because the sheet covers
    /// the tree.
    File(OpenFileAction),
}

pub struct SheetPane {
    header: PaneHeader,
    has_back: bool,
    content: AnyView,
    file_menu: Entity<Menu<OpenFileAction>>,
    _file_menu: [Subscription; 2],
}

impl EventEmitter<PaneEvent> for SheetPane {}

impl SheetPane {
    pub fn new(header: PaneHeader, content: impl Into<AnyView>, cx: &mut Context<Self>) -> Self {
        let file_menu = cx.new(|cx| {
            Menu::new(names::FILE_MENU, Opens::BelowAtEnd, cx)
                .width(px(220.))
                .sheet_on_phones(None)
        });
        let mut pane = Self {
            _file_menu: [
                cx.observe(&file_menu, |_, _, cx| cx.notify()),
                cx.subscribe(&file_menu, |_, _, event: &MenuEvent<_>, cx| {
                    let MenuEvent::Chosen(action) = event else {
                        return;
                    };
                    cx.emit(PaneEvent::File(*action));
                    if *action == OpenFileAction::ShowInTree {
                        cx.emit(PaneEvent::Close);
                    }
                }),
            ],
            file_menu,
            has_back: false,
            content: content.into(),
            header,
        };
        pane.fill_menu(cx);
        pane
    }

    /// It was chosen from a list, in the place of which it is.
    #[must_use]
    pub fn with_back(mut self) -> Self {
        self.has_back = true;
        self
    }

    pub fn show(&mut self, header: PaneHeader, cx: &mut Context<Self>) {
        if self.header != header {
            self.header = header;
            self.fill_menu(cx);
            cx.notify();
        }
    }

    fn fill_menu(&mut self, cx: &mut Context<Self>) {
        let offers = self.header.file.as_ref();
        let entries = offers.map_or(vec![], |file| file.entries(&names::FILE_MENU));
        self.file_menu.update(cx, |menu, cx| menu.show(entries, cx));
    }

    fn draw_mark(&self, sizing: Sizing, cx: &App) -> AnyElement {
        match &self.header.mark {
            Mark::Icon(icon) => icon
                .draw(icon::MD, sizing)
                .text_color(cx.theme().colors.foreground_muted)
                .into_any_element(),
            Mark::File(name) => FileIcon::new(name, icon::MD).into_any_element(),
        }
    }

    fn draw_file_menu(&self, sizing: Sizing, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let menu = self.file_menu.clone();
        let label = "More actions";
        let button = icon_button(
            (names::FILE_MENU_BUTTON, label),
            Icon::Ellipsis,
            theme.colors.foreground_muted,
            Place::Sheet,
            sizing,
            theme,
        )
        .tooltip(Tooltip::new(label, Side::Bottom))
        .on_click(Box::new(move |_, window, cx| {
            menu.update(cx, |menu, cx| menu.toggle(window, cx));
        }));
        // The menu is beside the button, so that a press in it is none on the button.
        div()
            .relative()
            .flex_none()
            .child(button)
            .child(self.file_menu.clone())
            .into_any_element()
    }
}

/// Says that the user wants this.
fn says(event: PaneEvent, cx: &Context<SheetPane>) -> Press {
    Box::new(cx.listener(move |_, _, _, cx| cx.emit(event)))
}

impl Render for SheetPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = sizing(window, cx);
        let file = self.header.file.as_ref();
        let file = file.map(|_| self.draw_file_menu(sizing, cx));
        let as_tab = self.header.may_be_tab.then(|| {
            let action = Action {
                name: names::OPEN_AS_TAB,
                icon: Icon::Maximize2,
                label: "Open as tab",
                is_running: false,
                press: says(PaneEvent::OpenAsTab, cx),
            };
            action.draw(sizing, cx).into_any_element()
        });
        let header = TabHeader {
            mark: self.draw_mark(sizing, cx),
            title: self.header.title.clone(),
            back: self.has_back.then(|| says(PaneEvent::Back, cx)),
            actions: file.into_iter().chain(as_tab).collect(),
            close: says(PaneEvent::Close, cx),
        };
        header.over(self.content.clone(), window, cx)
    }
}
