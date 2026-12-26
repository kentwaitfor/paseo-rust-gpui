//! One browser tab on the screen.

use std::cell::Cell;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, BoxShadow, Context, Entity, EventEmitter, FocusHandle, Focusable, Modifiers,
    Pixels, Point, Subscription, Window,
};
use gpui::{anchored, deferred, div, point, px, size};
use paseo_browser::{Browser, BrowserId, CANCEL, Device, Does, Marks, PageKey, Viewport};
use paseo_browser_link::{Held, PageAsk, View};
use paseo_shortcuts::{Action, Digit, Press};
use paseo_ui::color::Color;
use paseo_ui::menu::{Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Named;
use paseo_ui::shortcuts::{Answers, WEB_PAGE, answer, platform};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::bar::{device_items, error};
use crate::names;
use crate::page::Pointer;
use crate::picking::{Card, Picked, Picking};
use crate::tabs::{BrowserEvent, BrowserTabs};
use crate::window;
use crate::wishes::Whole;
use crate::writing::Composing;

pub struct BrowserPane {
    pub(crate) tabs: Entity<BrowserTabs>,
    pub(crate) id: BrowserId,
    pub(crate) address: Entity<TextField>,
    /// What the field got last, unless somebody types in it.
    written: String,
    pub(crate) menu: Entity<Menu<Viewport>>,
    pub(crate) page_menu: Entity<Menu<Does>>,
    /// Where the page is in the window.
    pub(crate) origin: Cell<Point<Pixels>>,
    pub(crate) whole: Option<Whole>,
    /// Of the page.
    pub(crate) focus: FocusHandle,
    pub(crate) pointer: Pointer,
    /// The room that the page got last.
    view: Option<View>,
    pub(crate) held: Modifiers,
    pub(crate) composing: Option<Composing>,
    /// The person chooses an element of the page.
    pub(crate) picking: Option<Picking>,
    pub(crate) card: Option<Card>,
    pub(crate) marks: Marks,
    /// How the page got them last, and whether it loaded then.
    pub(crate) marked: Option<(String, bool)>,
    is_active: bool,
    #[cfg(target_os = "macos")]
    pub(crate) layer: Option<crate::layer::Layer>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Picked> for BrowserPane {}

impl Focusable for BrowserPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BrowserPane {
    pub fn new(
        tabs: Entity<BrowserTabs>,
        id: BrowserId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| {
            let mut field = TextField::new(names::ADDRESS, "Browser URL", Kind::Line, window, cx)
                .select_all_on_focus()
                .clear_placeholder();
            field.set_placeholder("Enter URL", cx);
            field
        });
        let menu = cx.new(|cx| {
            Menu::new(names::DEVICE_MENU, Opens::BelowAtEnd, cx).most(size(px(f32::MAX), px(360.)))
        });
        let page_menu = cx.new(|cx| Menu::new(names::PAGE_MENU, Opens::Below, cx).distance(px(0.)));
        // Else a click in the page would come after a move of the focus to nowhere.
        let focus = cx.focus_handle().tab_stop(true);
        let subscriptions = vec![
            cx.subscribe_in(&tabs, window, Self::hear),
            cx.subscribe_in(
                &address,
                window,
                |pane, field, event: &TextFieldEvent, window, cx| {
                    if *event == TextFieldEvent::Return {
                        let typed = field.read(cx).text().to_owned();
                        window.blur(cx);
                        pane.tabs
                            .update(cx, |tabs, cx| tabs.go(&pane.id, &typed, cx));
                    }
                },
            ),
            cx.subscribe(
                &menu,
                |pane, _, event: &MenuEvent<Viewport>, cx| match event {
                    MenuEvent::Chosen(viewport) => {
                        pane.tabs
                            .update(cx, |tabs, cx| tabs.resize(&pane.id, *viewport, cx));
                    }
                    MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
                },
            ),
            cx.subscribe_in(&page_menu, window, Self::hear_menu),
            cx.observe_window_bounds(window, Self::follow_size),
            cx.on_release_in(window, |pane, window, cx| {
                if pane.picking.is_some() {
                    let cancel = CANCEL.to_owned();
                    pane.tabs
                        .update(cx, |tabs, _| drop(tabs.run(&pane.id, cancel)));
                }
                if let Some(whole) = pane.whole.take() {
                    whole.give_back(window);
                }
            }),
            cx.on_focus(&focus, window, Self::tell_focus),
            cx.on_blur(&focus, window, Self::tell_focus),
            cx.observe_window_activation(window, Self::tell_focus),
        ];
        answer(&cx.entity(), window, cx);
        let mut pane = Self {
            tabs,
            id,
            address,
            written: String::new(),
            menu,
            page_menu,
            origin: Cell::default(),
            whole: None,
            focus,
            pointer: Pointer::default(),
            view: None,
            held: Modifiers::default(),
            composing: None,
            picking: None,
            card: None,
            marks: Marks::default(),
            marked: None,
            is_active: false,
            #[cfg(target_os = "macos")]
            layer: crate::layer::Layer::new(window, cx),
            _subscriptions: subscriptions,
        };
        pane.follow(window, cx);
        pane.is_used(cx);
        pane
    }

    /// Whether the person is in this tab. Only then do its keys count.
    pub const fn set_active(&mut self, is_active: bool) {
        self.is_active = is_active;
    }

    fn hear(
        &mut self,
        _: &Entity<BrowserTabs>,
        event: &BrowserEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BrowserEvent::Changed(id) if *id == self.id => {
                self.follow(window, cx);
                cx.notify();
            }
            BrowserEvent::Drawn(id) if *id == self.id => cx.notify(),
            BrowserEvent::Program => {
                // All pages are gone, so that the next one is a new one.
                self.view = None;
                self.composing = None;
                self.picking = None;
                self.marked = None;
                self.leave_screen(window, cx);
                cx.notify();
            }
            BrowserEvent::Wants { pane, wish } if *pane == cx.entity_id() => {
                self.grant(wish.clone(), window, cx);
            }
            BrowserEvent::Window { pane, id, place } if *pane == cx.entity_id() => {
                let opener = window.window_handle();
                window::open(self.tabs.clone(), id.clone(), *place, opener, cx);
            }
            BrowserEvent::Changed(_)
            | BrowserEvent::Drawn(_)
            | BrowserEvent::WantsTab { .. }
            | BrowserEvent::Wants { .. }
            | BrowserEvent::Window { .. }
            | BrowserEvent::ToFront(_) => {}
        }
    }

    /// Writes the address and the sizes as they are now.
    fn follow(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.tabs.read(cx).is_shown(&self.id) {
            // It failed, and nobody gives the screen back.
            self.leave_screen(window, cx);
        }
        let Some(browser) = self.tabs.read(cx).get(&self.id) else {
            return;
        };
        let is_loading = browser.is_loading;
        let (address, viewport) = (browser.address.typed().to_owned(), browser.viewport);
        if self.written != address {
            self.address
                .update(cx, |field, cx| field.set_text(&address, window, cx));
            self.written = address;
        }
        let chosen = Device::of(viewport);
        let items = device_items().map(|(name, label, icon, device)| {
            let item = Item::new(name, label, device.viewport).icon(icon);
            item.chosen(chosen == Some(device)).into()
        });
        let items = items.collect();
        self.menu.update(cx, |menu, cx| menu.show(items, cx));
        if is_loading {
            self.stop_picking(cx);
        }
        self.show_marks(cx);
    }

    pub(crate) fn ask(&self, ask: PageAsk, cx: &mut App) {
        self.tabs.update(cx, |tabs, _| tabs.ask(&self.id, ask));
    }

    pub(crate) fn refresh(&self, cx: &mut App) {
        self.tabs.update(cx, |tabs, cx| tabs.refresh(&self.id, cx));
    }

    pub(crate) fn start_again(&self, cx: &mut App) {
        self.tabs.update(cx, BrowserTabs::start_again);
    }

    /// What the page asks from now on is for this window.
    pub(crate) fn is_used(&self, cx: &mut Context<Self>) {
        let own = cx.weak_entity();
        self.tabs.update(cx, |tabs, _| tabs.uses(&self.id, own));
    }

    pub(crate) fn tell_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Its own menu is a part of it.
        let is_with_page = self.focus.is_focused(window) || self.page_menu.read(cx).is_open();
        let focused = is_with_page && window.is_window_active();
        if focused {
            self.is_used(cx);
        }
        self.ask(PageAsk::Focus { focused }, cx);
    }

    /// The page has this much room now.
    pub(crate) fn gets_room(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let is_first = self.view.is_none();
        if self.view.replace(view) != Some(view) {
            self.tabs
                .update(cx, |tabs, cx| tabs.show(&self.id, view, cx));
        }
        if is_first {
            self.tell_focus(window, cx);
        }
    }

    pub(crate) const fn has_room(&self, view: View) -> bool {
        matches!(self.view, Some(own) if own.width == view.width && own.height == view.height && own.scale == view.scale)
    }

    fn focus_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.address.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select(0..field.text().len(), window, cx);
        });
    }

    fn frame(&self, browser: &Browser, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let page = self.page(cx);
        let clip = div()
            .named(names::page(&self.id))
            .key_context(WEB_PAGE)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_modifiers_changed(cx.listener(Self::modifiers))
            .flex_1()
            .min_h_0()
            .overflow_hidden();
        if self.whole.is_some() {
            let (all, ground) = (window.viewport_size(), theme.colors.surface0);
            let room = div().w(all.width).h(all.height).flex().flex_col();
            let clip = room.bg(ground).child(clip.child(page));
            // Over all else in the window but the menus.
            let whole = anchored().position(Point::default()).child(clip);
            return deferred(whole).into_any_element();
        }
        match browser.viewport {
            Viewport::Responsive => clip.child(page).into_any_element(),
            Viewport::Fixed { width, height } => {
                let (width, height) = (px(width as f32), px(height as f32));
                let shadow = BoxShadow {
                    color: Color::BLACK.alpha(0.25).into(),
                    offset: point(px(0.), px(2.)),
                    // GPUI counts half of what a browser does.
                    blur_radius: px(8.),
                    spread_radius: px(0.),
                    inset: false,
                };
                // As in Paseo, what does not fit is cut off at the end, and at both sides.
                let device = div()
                    .w(width)
                    .h(height)
                    .min_h_0()
                    .bg(theme.colors.surface0)
                    .shadow(vec![shadow])
                    .child(
                        div()
                            .size_full()
                            .overflow_hidden()
                            .child(div().w(width).h(height).child(page)),
                    );
                clip.flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .bg(theme.colors.surface1)
                    .p_3()
                    .child(device)
                    .into_any_element()
            }
        }
    }
}

impl Render for BrowserPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        if let Some(layer) = &self.layer {
            layer.set_ground(cx.theme().colors.surface0.into(), cx);
        }
        let tabs = self.tabs.read(cx);
        let browser = tabs.get(&self.id);
        let ground = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().colors.surface0);
        if !tabs.is_possible() {
            return ground.child(self.notice(None, window, cx));
        }
        if tabs.is_window(&self.id) {
            let page = browser.map(|browser| self.frame(browser, window, cx));
            return ground.children(page).child(self.page_menu.clone());
        }
        let failure = browser.and_then(|browser| browser.error.as_deref());
        ground
            .child(self.bar(browser, cx))
            .children(failure.map(|text| error(text, window, cx.theme())))
            .map(|ground| match (tabs.trouble(), browser) {
                (Some(trouble), _) => ground.child(self.notice(Some(trouble), window, cx)),
                (None, Some(browser)) => {
                    let page = div().relative().flex_1().min_h_0().flex().flex_col();
                    let page = page.child(self.frame(browser, window, cx));
                    ground.child(page.children(self.card(window, cx)))
                }
                (None, None) => ground,
            })
            .child(self.page_menu.clone())
    }
}

/// Paseo's keys for a tab come before those of the app.
impl Answers for BrowserPane {
    fn can_run(&self, _: Action, _: &Window, _: &App) -> bool {
        false
    }

    fn run(&mut self, _: Action, _: Option<Digit>, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    fn hear_first(&mut self, press: &Press, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.hear_for_card(press, cx) {
            return true;
        }
        if !self.is_active || !self.tabs.read(cx).is_possible() {
            return false;
        }
        let held = Held {
            shift: press.shift,
            control: press.ctrl,
            alt: press.alt,
            platform: press.meta,
            button: None,
        };
        match PageKey::of(&press.key, held, platform(cx).is_mac) {
            Some(PageKey::Address) => self.focus_address(window, cx),
            Some(PageKey::Reload) => self.refresh(cx),
            Some(PageKey::ReloadAll) => {
                self.tabs
                    .update(cx, |tabs, cx| tabs.reload_all(&self.id, cx));
            }
            None => return false,
        }
        true
    }
}
