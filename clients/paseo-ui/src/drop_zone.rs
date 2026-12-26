//! A place that takes files dragged here, from another program or from a list of the workspace.

use std::path::PathBuf;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, CursorStyle, DragMoveEvent, ElementId, Entity, ExternalPaths, FontWeight,
    Modifiers, MouseButton, MouseMoveEvent, PlatformInput, Role, Window, div, ease_in_out, px,
};
use web_time::Instant;

use crate::file_drag::DraggedFile;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{DROP_BACKDROP, Named};
use crate::theme::ActiveTheme;

const FADE: Duration = Duration::from_millis(150);
/// How much of what is below the backdrop it covers.
const DIM: f32 = 0.7;
const LABEL: &str = "Drop files here";

type Take = Box<dyn Fn(Vec<PathBuf>, &mut Window, &mut App)>;
type TakeFile = Box<dyn Fn(&DraggedFile, &mut Window, &mut App)>;

/// Its content, and a backdrop over it while files are above it that it would take.
#[derive(IntoElement)]
pub struct DropZone {
    id: ElementId,
    content: AnyElement,
    is_refusing: bool,
    take: Take,
    take_file: Option<TakeFile>,
}

impl DropZone {
    pub fn new(
        id: impl Into<ElementId>,
        content: impl IntoElement,
        take: impl Fn(Vec<PathBuf>, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            content: content.into_any_element(),
            is_refusing: false,
            take: Box::new(take),
            take_file: None,
        }
    }

    /// Also takes a file of a workspace, of whichever one.
    #[must_use]
    pub fn takes_file(
        mut self,
        take: impl Fn(&DraggedFile, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.take_file = Some(Box::new(take));
        self
    }

    /// Whether files that are dropped now go nowhere.
    #[must_use]
    pub fn refusing(mut self, is_refusing: bool) -> Self {
        self.is_refusing = is_refusing;
        self
    }
}

#[derive(Debug, Default)]
struct Drag {
    is_above: bool,
    backdrop: Backdrop,
}

/// It comes and goes from wherever it is.
#[derive(Debug, Default)]
struct Backdrop {
    is_wanted: bool,
    from: f32,
    since: Option<Instant>,
}

impl Backdrop {
    fn want(&mut self, is_wanted: bool, now: Instant) {
        if self.is_wanted != is_wanted {
            self.from = self.opacity(now);
            self.is_wanted = is_wanted;
            self.since = Some(now);
        }
    }

    fn is_moving(&self, now: Instant) -> bool {
        self.since.is_some_and(|since| now - since < FADE)
    }

    fn opacity(&self, now: Instant) -> f32 {
        let to = if self.is_wanted { 1. } else { 0. };
        let Some(since) = self.since.filter(|_| self.is_moving(now)) else {
            return to;
        };
        let part = (now - since).as_secs_f32() / FADE.as_secs_f32();
        self.from + (to - self.from) * ease_in_out(part)
    }
}

impl Drag {
    fn moved(own: &Entity<Self>, is_above: bool, cx: &mut App) {
        own.update(cx, |own, cx| {
            if own.is_above != is_above {
                own.is_above = is_above;
                cx.notify();
            }
        });
    }
}

impl RenderOnce for DropZone {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let drag = window.use_keyed_state(self.id, cx, |_, _| Drag::default());
        let now = cx.background_executor().now();
        let is_dragging = cx.has_active_drag();
        let is_refusing = self.is_refusing;
        let (opacity, is_moving) = drag.update(cx, |drag, _| {
            // Nothing tells the zone that the files left the window or were dropped elsewhere.
            drag.is_above &= is_dragging;
            drag.backdrop.want(drag.is_above && !is_refusing, now);
            (drag.backdrop.opacity(now), drag.backdrop.is_moving(now))
        });
        if is_moving {
            window.request_animation_frame();
        }
        let follow = {
            let drag = drag.clone();
            move |event: &DragMoveEvent<ExternalPaths>, window: &mut Window, cx: &mut App| {
                use_the_mouse(window, cx);
                let is_above = event.bounds.contains(&event.event.position);
                Drag::moved(&drag, is_above, cx);
            }
        };
        let follow_file =
            move |event: &DragMoveEvent<DraggedFile>, window: &mut Window, cx: &mut App| {
                let is_above = event.bounds.contains(&event.event.position);
                let was_above = drag.read(cx).is_above;
                Drag::moved(&drag, is_above, cx);
                // The one that it goes to may hear of it before the one that it leaves.
                let cursor = match is_above {
                    true if !is_refusing => CursorStyle::DragCopy,
                    false if !was_above => return,
                    _ => CursorStyle::Arrow,
                };
                if cx.active_drag_cursor_style() != Some(cursor) {
                    cx.set_active_drag_cursor_style(cursor, window);
                }
            };
        let take = self.take;
        // It lies above the content, so that nothing in there is in the way.
        let catcher = div().absolute().inset_0().on_drag_move(follow).on_drop(
            move |files: &ExternalPaths, window, cx| {
                if !is_refusing && !files.paths().is_empty() {
                    take(files.paths().to_vec(), window, cx);
                }
            },
        );
        let catcher = catcher.when_some(self.take_file, |catcher, take| {
            let catcher = catcher.on_drag_move(follow_file);
            catcher.on_drop(move |file: &DraggedFile, window, cx| {
                if !is_refusing {
                    take(file, window, cx);
                }
            })
        });
        div()
            .relative()
            .size_full()
            .child(self.content)
            .child(catcher)
            .when(opacity > 0. || is_moving, |zone| {
                zone.child(backdrop(window, cx).opacity(opacity))
            })
    }
}

/// After a key, GPUI takes nothing to be under the mouse until it moves over the window. Files from
/// another program don't count as that, so they would be lost.
fn use_the_mouse(window: &mut Window, cx: &mut App) {
    if !window.last_input_was_keyboard() {
        return;
    }
    window.defer(cx, |window, cx| {
        let moved = MouseMoveEvent {
            position: window.mouse_position(),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        };
        window.dispatch_event(PlatformInput::MouseMove(moved), cx);
    });
}

fn backdrop(window: &Window, cx: &App) -> impl IntoElement + Styled {
    let theme = cx.theme();
    div()
        .named(DROP_BACKDROP)
        .role(Role::Status)
        .aria_label(LABEL)
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .bg(theme.colors.surface0.alpha(DIM))
        .font_weight(FontWeight::MEDIUM)
        .text_size(theme.font_sizes.base)
        .line_height(line_height(theme.font_sizes.base, window))
        .text_color(theme.colors.foreground)
        .child(
            Icon::Upload
                .draw(px(32.), Sizing::Pointer)
                .text_color(theme.colors.primary),
        )
        .child(LABEL)
}
