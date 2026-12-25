//! A box that opens from a button and shows anything, such as the picker of models.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Context, Empty, EventEmitter, KeyDownEvent, Pixels, Size, Window,
    div, px,
};

use crate::floating::over;
use crate::names::Name;
use crate::popup::{Opening, backdrop, coming, frame, menu_frame, menu_spot, most_of_menu};
use crate::theme::ActiveTheme;

pub use crate::popup::Opens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverEvent {
    Opened,
    Closed,
}

type Content = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

/// How large it is, and with that how it looks.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Fixed(Size<Pixels>),
    /// As a menu, which is as large as its content within these widths.
    Menu {
        least: Pixels,
        most: Pixels,
    },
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
        Self::with_shape(name, opens, Shape::Fixed(size), make, cx)
    }

    /// It looks as a menu does, for content that is more than a list of items.
    pub fn like_menu<V: Render>(
        name: Name,
        opens: Opens,
        (least, most): (Pixels, Pixels),
        make: impl Fn(&mut Window, &mut Context<V>) -> V + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_shape(name, opens, Shape::Menu { least, most }, make, cx)
    }

    fn with_shape<V: Render>(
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

    pub fn is_open(&self) -> bool {
        self.opening.is_open()
    }

    /// From now on it has this size. Its height is less if the window has no room for it.
    pub fn set_size(&mut self, size: Size<Pixels>, cx: &mut Context<Self>) {
        self.shape = Shape::Fixed(size);
        cx.notify();
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.open(window, cx) {
            let make = self.make.clone();
            self.content = Some(make(window, cx));
            cx.emit(PopoverEvent::Opened);
            cx.notify();
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.close(window, cx) {
            self.content = None;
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

    fn draw(
        &self,
        content: AnyView,
        room: Pixels,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (name, theme) = (self.name.clone(), cx.theme());
        let popover = match self.shape {
            Shape::Fixed(size) => frame(name, theme.colors.surface0, theme)
                .w(size.width)
                .h(size.height.min(room))
                .child(content),
            Shape::Menu { least, most } => {
                let widest = most_of_menu(window);
                menu_frame(name, div().child(content), window, theme)
                    .min_w(least.min(widest))
                    .max_w(most.min(widest))
            }
        };
        let popover = popover
            .track_focus(self.opening.focus())
            .on_key_down(cx.listener(Self::hear_key));
        match self.shape {
            Shape::Fixed(_) => popover.into_any_element(),
            Shape::Menu { .. } => coming(popover).into_any_element(),
        }
    }
}

impl Render for Popover {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(content) = self.content.clone() else {
            return Empty.into_any_element();
        };
        let own = cx.entity();
        let closing = own.clone();
        let behind = backdrop(
            Name::of(self.name.as_str(), "backdrop"),
            move |window, cx| {
                closing.update(cx, |own, cx| own.close(window, cx));
            },
        );
        let spot = match self.shape {
            Shape::Fixed(_) => self.opens.spot(),
            Shape::Menu { .. } => menu_spot(self.opens, MENU_DISTANCE),
        };
        over(spot, behind, move |anchor, window, cx| {
            let room = spot.room(anchor, window.viewport_size());
            own.update(cx, |own, cx| own.draw(content, room, window, cx))
        })
        .into_any_element()
    }
}
