//! Files of a workspace that are dragged from a list to a [`DropZone`](crate::drop_zone::DropZone).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, CursorStyle, Div, DragMoveEvent, MouseButton, SharedString, Stateful,
    Window,
};

use crate::names::{Name, Named};

/// How much of it is to see while it follows the mouse.
const OPACITY: f32 = 0.75;

/// Which workspace a file is from. Only the one who made it knows what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin(pub SharedString);

/// A file that the mouse holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraggedFile {
    pub origin: Origin,
    /// In the workspace, or a whole one if it is elsewhere.
    pub path: String,
}

/// Lets a person drag the files of a list away.
#[derive(Clone)]
pub struct FileSource(Rc<dyn Fn(&str) -> DraggedFile>);

/// What follows the mouse.
struct Ghost<F>(F);

impl<F: Fn(&Window, &App) -> AnyElement + 'static> Render for Ghost<F> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div().opacity(OPACITY).child((self.0)(window, cx))
    }
}

impl std::fmt::Debug for FileSource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("FileSource")
    }
}

impl FileSource {
    /// `file` tells what a path of the list stands for.
    pub fn new(file: impl Fn(&str) -> DraggedFile + 'static) -> Self {
        Self(Rc::new(file))
    }

    /// Lets the mouse take the file with this path at the element. `ghost` is what follows it.
    pub fn drag(
        &self,
        (name, element): (Name, Div),
        path: &str,
        ghost: impl Fn(&Window, &App) -> AnyElement + Clone + 'static,
    ) -> Stateful<Div> {
        element
            .named(name)
            .on_drag((self.0)(path), move |_, _, _, cx| {
                let ghost = ghost.clone();
                cx.new(|_| Ghost(ghost))
            })
            // Until it is above something that takes it. What is below it says nothing then.
            .on_drag_move(|_: &DragMoveEvent<DraggedFile>, window, cx| {
                if cx.active_drag_cursor_style().is_none() {
                    cx.set_active_drag_cursor_style(CursorStyle::Arrow, window);
                }
            })
            // It is no click if the file comes back to its own row.
            .on_mouse_up(MouseButton::Left, |_, _, cx| {
                if cx.has_active_drag() {
                    cx.stop_propagation();
                }
            })
    }
}
