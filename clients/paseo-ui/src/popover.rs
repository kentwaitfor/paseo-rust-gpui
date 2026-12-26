//! A box that opens from a button and shows anything, such as the picker of models.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Bounds, Context, Div, Empty, Entity, EventEmitter, KeyDownEvent,
    Pixels, ScrollHandle, SharedString, Size, Stateful, Subscription, Window, div, px,
};

use crate::floating::{Spot, over};
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::overlay::Covered;
use crate::popup::{
    Opening, backdrop, coming, frame, is_compact, menu_frame, menu_spot, most_of_menu,
};
use crate::sheet::{Leave, Panel, Stops, header, panel};
use crate::theme::ActiveTheme;

pub use crate::popup::Opens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverEvent {
    Opened,
    Closed,
}

type Content = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

/// What fits its content is no wider than this, unless its button is.
const MOST_WIDTH: Pixels = px(400.);
const MOST_HEIGHT: Pixels = px(400.);
/// As parts of the window, in a narrow one.
const STOPS: Stops = Stops::Two(0.65, 0.9);

enum Shape {
    Sized(Size<Pixels>),
    /// As large as its content, which scrolls if there is no room. In a narrow window it is a sheet
    /// with a title.
    Fitting(Fitting),
    /// As a menu, which is as large as its content within these widths.
    Menu {
        least: Pixels,
        most: Pixels,
    },
}

struct Fitting {
    title: SharedString,
    sheet: Entity<Panel>,
    scroll: ScrollHandle,
    _moved: Subscription,
}

/// Between a menu and its button.
const MENU_DISTANCE: Pixels = px(4.);

/// Make it a child of its button, whose place it needs. The button has to be `relative`.
pub struct Popover {
    name: Name,
    opens: Opens,
    shape: Shape,
    make: Content,
    content: Option<AnyView>,
    opening: Opening,
}

impl EventEmitter<PopoverEvent> for Popover {}

impl Popover {
    /// `make` is called each time it opens. What it makes may take the keyboard there, hears each
    /// key first, and is gone when it closes. Escape closes it unless the content wants that key.
    pub fn new<V: Render>(
        name: Name,
        opens: Opens,
        size: Size<Pixels>,
        make: impl Fn(&mut Window, &mut Context<V>) -> V + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::shaped(name, opens, Shape::Sized(size), make, cx)
    }

    /// One that is as large as its content, up to a limit. In a narrow window it comes from below,
    /// with the title.
    pub fn fitting<V: Render>(
        name: Name,
        title: impl Into<SharedString>,
        opens: Opens,
        make: impl Fn(&mut Window, &mut Context<V>) -> V + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::in_sheet(name, title, opens, STOPS, make, cx)
    }

    /// As [`Self::fitting`], but the sheet is no higher than its content.
    pub(crate) fn details<V: Render>(
        name: Name,
        title: impl Into<SharedString>,
        opens: Opens,
        make: impl Fn(&mut Window, &mut Context<V>) -> V + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::in_sheet(name, title, opens, Stops::Content(0.8), make, cx)
    }

    fn in_sheet<V: Render>(
        name: Name,
        title: impl Into<SharedString>,
        opens: Opens,
        stops: Stops,
        make: impl Fn(&mut Window, &mut Context<V>) -> V + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let sheet = cx.new(|cx| Panel::new(stops, cx));
        let shape = Shape::Fitting(Fitting {
            title: title.into(),
            _moved: cx.observe(&sheet, |_, _, cx| cx.notify()),
            sheet,
            scroll: ScrollHandle::new(),
        });
        Self::shaped(name, opens, shape, make, cx)
    }

    /// It looks as a menu does, for content that is more than a list of items.
    pub fn like_menu<V: Render>(
        name: Name,
        opens: Opens,
        (least, most): (Pixels, Pixels),
        make: impl Fn(&mut Window, &mut Context<V>) -> V + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::shaped(name, opens, Shape::Menu { least, most }, make, cx)
    }

    fn shaped<V: Render>(
        name: Name,
        opens: Opens,
        shape: Shape,
        make: impl Fn(&mut Window, &mut Context<V>) -> V + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            name,
            opens,
            shape,
            make: Rc::new(move |window, cx| cx.new(|cx| make(window, cx)).into()),
            content: None,
            opening: Opening::new(cx),
        }
    }

    pub fn set_title(&mut self, title: impl Into<SharedString>, cx: &mut Context<Self>) {
        let title = title.into();
        if let Shape::Fitting(own) = &mut self.shape
            && own.title != title
        {
            own.title = title;
            cx.notify();
        }
    }

    pub fn is_open(&self) -> bool {
        self.opening.is_open()
    }

    /// From now on it has this size. Its height is less if the window has no room for it.
    pub fn set_size(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        self.shape = Shape::Sized(size);
        cx.notify();
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.open(window, cx) {
            self.opening
                .closes_with(cx.observe_global_in::<Covered>(window, Self::close));
            let make = self.make.clone();
            self.content = Some(make(window, cx));
            if let Shape::Fitting(own) = &mut self.shape {
                own.scroll = ScrollHandle::new();
                let scroll = own.scroll.clone();
                own.sheet.update(cx, |sheet, cx| sheet.open(scroll, cx));
            }
            cx.emit(PopoverEvent::Opened);
            cx.notify();
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.close(window, cx) {
            match &self.shape {
                // Its content is still to see while it goes.
                Shape::Fitting(own) if is_compact(window) => own.sheet.update(cx, Panel::close),
                Shape::Fitting(own) => {
                    own.sheet.update(cx, Panel::hide);
                    self.content = None;
                }
                Shape::Sized(_) | Shape::Menu { .. } => self.content = None,
            }
            cx.emit(PopoverEvent::Closed);
            cx.notify();
        }
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.close(window, cx);
        } else {
            self.open(window, cx);
        }
    }

    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.stop_propagation();
            self.close(window, cx);
        }
    }
}

impl Popover {
    fn draw(
        &self,
        content: AnyView,
        anchor: Bounds<Pixels>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (name, theme) = (self.name.clone(), cx.theme());
        let room = self.spot().room(anchor, window.viewport_size());
        let hear = |whole: Stateful<Div>| {
            whole
                .track_focus(self.opening.focus())
                .on_key_down(cx.listener(Self::hear_key))
        };
        let whole = || frame(name.clone(), theme.colors.surface0, theme);
        let whole = match &self.shape {
            Shape::Menu { least, most } => {
                let room = most_of_menu(window);
                let menu = menu_frame(name, div().child(content), theme)
                    .max_h(room.height)
                    .min_w((*least).min(room.width))
                    .max_w((*most).min(room.width));
                return coming(hear(menu)).into_any_element();
            }
            Shape::Sized(size) => whole()
                .w(size.width)
                .h(size.height.min(room))
                .child(content),
            Shape::Fitting(own) => {
                let least = anchor.size.width;
                whole()
                    .min_w(least)
                    .max_w(least.max(MOST_WIDTH))
                    .max_h(room.min(MOST_HEIGHT))
                    .child(
                        div()
                            .id("popover-content")
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&own.scroll)
                            .child(content),
                    )
            }
        };
        hear(whole).into_any_element()
    }

    fn spot(&self) -> Spot {
        match self.shape {
            Shape::Menu { .. } => menu_spot(self.opens, MENU_DISTANCE),
            Shape::Sized(_) | Shape::Fitting(_) => self.opens.spot(),
        }
    }

    fn draw_in_sheet(
        &self,
        content: AnyView,
        leave: Leave,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Shape::Fitting(own) = &self.shape else {
            return Empty.into_any_element();
        };
        let insets = window.insets();
        let below = (insets.safe_area.bottom - insets.ime.bottom).max(px(0.));
        let close = Box::new(
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                leave(window, cx);
            },
        );
        let title = own.title.clone();
        div()
            .named(self.name.clone())
            .track_focus(self.opening.focus())
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::hear_key))
            .child(header(title, None, close, Sizing::Touch, window, cx))
            .child(
                div()
                    .id("popover-content")
                    .flex_auto()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&own.scroll)
                    .child(div().pb(below).child(content)),
            )
            .into_any_element()
    }
}

impl Render for Popover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(content) = self.content.clone() else {
            return Empty.into_any_element();
        };
        let own = cx.entity();
        let closing = own.clone();
        let close = move |window: &mut Window, cx: &mut App| {
            closing.update(cx, |own, cx| own.close(window, cx));
        };
        let named = |part| Name::of(self.name.as_str(), part);
        if let Shape::Fitting(fitting) = &self.shape
            && is_compact(window)
        {
            if !self.is_open() && !fitting.sheet.read(cx).is_shown() {
                self.content = None;
                return Empty.into_any_element();
            }
            let leave: Leave = Rc::new(move |window, cx| {
                close(window, cx);
                true
            });
            let from_button = leave.clone();
            return panel(
                fitting.sheet.clone(),
                named("sheet"),
                leave,
                move |window, cx| {
                    own.update(cx, |own, cx| {
                        own.draw_in_sheet(content.clone(), from_button.clone(), window, cx)
                    })
                },
            )
            .into_any_element();
        }
        if !self.is_open() {
            self.content = None;
            return Empty.into_any_element();
        }
        let behind = backdrop(named("backdrop"), close);
        over(self.spot(), behind, move |anchor, window, cx| {
            own.update(cx, |own, cx| own.draw(content, anchor, window, cx))
        })
        .into_any_element()
    }
}
