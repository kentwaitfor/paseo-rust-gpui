//! The settings in a window.

use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, EventEmitter, FontWeight, ScrollHandle, WeakEntity, Window, div, px,
};
use paseo_ui::button::header_button;
use paseo_ui::control::{Control, Press, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::grab::moves_window;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::shell::{Room, Shell};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::appearance::Appearance;
use crate::chat::Chat;
use crate::choices::Choices;
use crate::host::Host;
use crate::list::{back, groups};
use crate::names;
use crate::notifications::Notifications;
use crate::page::{AppPage, Page};
use crate::parts::line;

const LIST_WIDTH: f32 = 320.;
const LEAST_BESIDE_LIST: f32 = 400.;
const LINE: f32 = 36.;
const COMPACT_LINE: f32 = 56.;
const MOST: f32 = 720.;

/// The person is done with the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leave;

/// Fills the window, by [`Shell::show_in_front`].
pub struct SettingsScreen {
    shell: WeakEntity<Shell>,
    appearance: Entity<Appearance>,
    chat: Entity<Chat>,
    notifications: Entity<Notifications>,
    host: Option<Host>,
    /// None for the list alone, which only a narrow window shows.
    page: Option<Page>,
    list_at: ScrollHandle,
    page_at: ScrollHandle,
}

impl EventEmitter<Leave> for SettingsScreen {}

impl SettingsScreen {
    pub fn new(
        shell: &Entity<Shell>,
        choices: Entity<Choices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let appearance = cx.new(|cx| Appearance::new(choices.clone(), window, cx));
        let chat = cx.new(|cx| Chat::new(choices.clone(), window, cx));
        let notifications = cx.new(|cx| Notifications::new(choices, cx));
        cx.observe(shell, |_, _, cx| cx.notify()).detach();
        Self {
            shell: shell.downgrade(),
            appearance,
            chat,
            notifications,
            host: None,
            page: None,
            list_at: ScrollHandle::new(),
            page_at: ScrollHandle::new(),
        }
    }

    /// Whose pages the list offers. Without one it offers to add one.
    pub fn set_host(&mut self, host: Option<Host>, cx: &mut Context<Self>) {
        if self.host != host {
            self.host = host;
            cx.notify();
        }
    }

    pub fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != Some(page) {
            self.page = Some(page);
            self.page_at = ScrollHandle::new();
            cx.notify();
        }
    }

    /// As the settings open: with the list, or in a wide window with the first page.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        self.page = None;
        self.list_at = ScrollHandle::new();
        self.page_at = ScrollHandle::new();
        cx.notify();
    }

    /// Back from a page to the list, or from the list to the workspace.
    pub fn go_back(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_compact = self
            .shell
            .upgrade()
            .is_some_and(|shell| shell.read(cx).room(window).is_compact);
        if is_compact && self.page.take().is_some() {
            cx.notify();
        } else {
            cx.emit(Leave);
        }
    }

    fn press_back(cx: &Context<Self>) -> Press {
        Box::new(cx.listener(|this, _, window, cx| this.go_back(window, cx)))
    }

    fn list(&self, page: Option<Page>, room: &Room, window: &Window, cx: &Context<Self>) -> Div {
        let open =
            |page| -> Press { Box::new(cx.listener(move |this, _, _, cx| this.open(page, cx))) };
        let groups = groups(page, self.host.as_ref(), open, room, cx.theme(), window);
        div().children(groups)
    }

    fn compact(&self, room: &Room, window: &Window, cx: &Context<Self>) -> Div {
        let (title, content) = match self.page {
            None => {
                let list = self.list(None, room, window, cx);
                let list = div().named(names::LIST).p_2().child(list);
                ("Settings", list.into_any_element())
            }
            Some(page) => (
                page.label(),
                column(self.content(page), None).into_any_element(),
            ),
        };
        let at = match self.page {
            None => &self.list_at,
            Some(_) => &self.page_at,
        };
        let theme = cx.theme();
        let (size, muted) = (theme.font_sizes.lg, theme.colors.foreground_muted);
        let back = header_button((names::BACK, "Back"), Sizing::Touch, theme)
            .rounded(radius::FULL)
            .child(
                Icon::ArrowLeft
                    .draw(icon::MD, Sizing::Touch)
                    .text_color(muted),
            );
        let back = Control::new(names::BACK, back, Ring::Inside(radius::FULL))
            .on_click(Self::press_back(cx))
            .tooltip(Tooltip::new("Back", Side::Right));
        let (left, right) = room.buttons_beside;
        let insets = room.insets;
        let header = moves_window(div())
            .flex_none()
            .pt(px(insets.top + 8.))
            .pl(px(insets.left + left + 12.))
            .pr(px(insets.right + right + 12.))
            .child(
                div()
                    .h(px(COMPACT_LINE))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(back)
                    .child(
                        div().flex_1().min_w_0().child(
                            div()
                                .named(names::text("title"))
                                .truncate()
                                .text_size(size)
                                .line_height(line(size, window))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        ),
                    ),
            );
        let body = div()
            .id("settings-compact-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(at)
            .child(div().pb(px(insets.bottom)).child(content));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
    }

    fn wide(&self, room: &Room, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.page.unwrap_or(Page::App(AppPage::General));
        let theme = cx.theme();
        let list = div()
            .named(names::LIST)
            .w(px(LIST_WIDTH))
            .flex_shrink(1.)
            .h_full()
            .pt(px(room.insets.top))
            .flex()
            .flex_col()
            .bg(theme.colors.surface_sidebar)
            .border_r_1()
            .border_color(theme.colors.border)
            .child(
                moves_window(div())
                    .flex_none()
                    .pt(px(room.buttons_below))
                    .child(back(Self::press_back(cx), theme, window)),
            )
            .child(
                div()
                    .named(names::LIST_BODY)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.list_at)
                    .child(self.list(Some(page), room, window, cx)),
            );
        let size = theme.font_sizes.xl4;
        let title = div().flex().mb_6().ml_1().child(
            div()
                .named(names::DETAIL_TITLE)
                .truncate()
                .text_size(size)
                .line_height(line(size, window))
                .font_weight(FontWeight::MEDIUM)
                .child(page.label()),
        );
        let detail = div()
            .named(names::DETAIL)
            .flex_1()
            .min_w(px(LEAST_BESIDE_LIST))
            .h_full()
            .pt(px(room.insets.top))
            .flex()
            .flex_col()
            .child(moves_window(div()).flex_none().h(px(LINE)))
            .child(
                div()
                    .named(names::DETAIL_BODY)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.page_at)
                    .child(
                        column(self.content(page), Some(title)).pb(px(16. + room.insets.bottom)),
                    ),
            );
        div().size_full().flex().child(list).child(detail)
    }

    /// Most pages are still missing.
    fn content(&self, page: Page) -> Option<Div> {
        match page {
            Page::App(AppPage::Appearance) => Some(div().child(self.appearance.clone())),
            Page::App(AppPage::Chat) => Some(div().child(self.chat.clone())),
            Page::App(AppPage::Notifications) => Some(div().child(self.notifications.clone())),
            Page::App(_) | Page::Host(_) => None,
        }
    }
}

fn column(content: Option<Div>, title: Option<Div>) -> Div {
    div()
        .w_full()
        .max_w(px(MOST))
        .mx_auto()
        .p_4()
        .pt_6()
        .children(title)
        .children(content)
}

impl Render for SettingsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let room = shell.read(cx).room(window);
        self.appearance.update(cx, |appearance, _| {
            appearance.fit(room.is_compact, room.sizing);
        });
        self.chat.update(cx, |chat, _| chat.fit(room.sizing));
        self.notifications
            .update(cx, |page, _| page.fit(room.sizing));
        let content = if room.is_compact {
            self.compact(&room, window, cx)
        } else {
            self.wide(&room, window, cx)
        };
        div()
            .named(names::SETTINGS)
            .size_full()
            .bg(cx.theme().colors.surface0)
            .child(content)
            .into_any_element()
    }
}
