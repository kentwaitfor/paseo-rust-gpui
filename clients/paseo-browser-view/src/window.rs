//! The windows that pages open, such as those for signing in. Each belongs to its page and closes with it.

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, Focusable, SharedString, Subscription,
    TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowKind, WindowOptions, point, px,
    size,
};
use paseo_browser::BrowserId;
use paseo_browser_link::Place;
use paseo_ui::window_buttons::window_with;

use crate::pane::BrowserPane;
use crate::tabs::{BrowserEvent, BrowserTabs};

/// As in Electron, for a page that does not say how large.
const SIZE: (u32, u32) = (800, 600);

struct PageWindow {
    tabs: Entity<BrowserTabs>,
    id: BrowserId,
    pane: Entity<BrowserPane>,
    title: SharedString,
    _subscriptions: [Subscription; 3],
}

impl PageWindow {
    fn new(
        tabs: Entity<BrowserTabs>,
        id: BrowserId,
        opener: AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let pane = cx.new(|cx| BrowserPane::new(tabs.clone(), id.clone(), window, cx));
        window.focus(&pane.focus_handle(cx), cx);
        let (own, of_opener) = (window.window_handle(), opener.window_id());
        let subscriptions = [
            cx.subscribe_in(&tabs, window, Self::hear),
            cx.on_release(|page, cx| {
                let id = page.id.clone();
                page.tabs.update(cx, |tabs, cx| tabs.close(&id, cx));
            }),
            cx.on_window_closed(move |cx, closed| {
                if closed == of_opener {
                    // It may be gone as well.
                    let _ = own.update(cx, |_, window, _| window.remove_window());
                }
            }),
        ];
        let mut page = Self {
            tabs,
            id,
            pane,
            title: SharedString::default(),
            _subscriptions: subscriptions,
        };
        page.follow(window, cx);
        page
    }

    fn hear(
        &mut self,
        _: &Entity<BrowserTabs>,
        event: &BrowserEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BrowserEvent::Changed(_) | BrowserEvent::Program => self.follow(window, cx),
            BrowserEvent::ToFront(id) if *id == self.id => window.activate_window(),
            _ => {}
        }
    }

    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.read(cx).get(&self.id) {
            None => window.remove_window(),
            Some(browser) if self.title != browser.label() => {
                self.title = browser.label().into();
                window.set_window_title(&self.title);
                cx.notify();
            }
            Some(_) => {}
        }
    }
}

impl Render for PageWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window_with(self.title.clone(), self.pane.clone(), window, cx)
    }
}

fn options(place: Place, cx: &App) -> WindowOptions {
    let length = |own: Option<u32>, other: u32| px(own.unwrap_or(other) as f32);
    let size = size(length(place.width, SIZE.0), length(place.height, SIZE.1));
    let bounds = match (place.x, place.y) {
        (Some(x), Some(y)) => Bounds::new(point(px(x as f32), px(y as f32)), size),
        _ => Bounds::centered(None, size, cx),
    };
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions::default()),
        // On a Mac, it would be over all other apps.
        kind: match cfg!(target_os = "macos") {
            true => WindowKind::Normal,
            false => WindowKind::Floating,
        },
        app_id: Some("paseo".into()),
        window_decorations: Some(WindowDecorations::Server),
        ..Default::default()
    }
}

/// Opens the window of the page `id`, which a page in the window `opener` asked for.
pub fn open(
    tabs: Entity<BrowserTabs>,
    id: BrowserId,
    place: Place,
    opener: AnyWindowHandle,
    cx: &mut App,
) {
    let own = (tabs.clone(), id.clone());
    let opened = cx.open_window(options(place, cx), move |window, cx| {
        cx.new(|cx| PageWindow::new(own.0, own.1, opener, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(error) = opened.await {
            eprintln!("The window of a page did not open: {error}");
            tabs.update(cx, |tabs, cx| tabs.close(&id, cx));
        }
    })
    .detach();
}
