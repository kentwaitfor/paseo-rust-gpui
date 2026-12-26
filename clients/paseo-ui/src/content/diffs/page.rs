//! The part of the page that is in sight, and what the mouse does on it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, CursorStyle, Element, ElementId, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, LayoutId, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role, ScrollEvent,
    Style as LayoutStyle, Window, div, point, px, relative,
};
use paseo_content::diff::{Change, File, Section, Stretch};

use super::super::face::Fonts;
use super::Diffs;
use super::header::{self, Header};
use super::notes;
use super::paint::{Look, Painter};
use crate::control::{Control, Ring};
use crate::menu::on_long_press;
use crate::names::{Name, Named, diff_header};
use crate::scrollbar::track;
use crate::theme::ActiveTheme;

pub(super) struct Page {
    diffs: Entity<Diffs>,
    look: Rc<Look>,
}

impl Page {
    pub fn new(diffs: Entity<Diffs>, look: Look) -> Self {
        Self {
            diffs,
            look: Rc::new(look),
        }
    }

    /// What is pressed to open and close a file. The page draws it, and this is only for the mouse and the keyboard.
    fn header(&self, at: usize, section: &Section, diffs: &Diffs) -> AnyElement {
        let name = diff_header(at);
        let path = section.file.path.clone();
        let header = div()
            .w_full()
            .h(px(header::HEIGHT))
            .named(name.clone())
            .role(if diffs.folds {
                Role::Button
            } else {
                Role::Heading
            })
            .aria_label(Header::label(&section.file));
        if !diffs.folds {
            return header.into_any_element();
        }
        let is_selected = diffs.selected.as_ref() == Some(&path);
        let header = header
            .aria_expanded(!section.is_collapsed)
            .aria_selected(is_selected);
        let source = diffs.source.as_ref();
        let held = source.filter(|_| section.file.change != Change::Deleted);
        let header = header.children(held.map(|source| {
            let whole = (Name::of(name.as_str(), "drag"), div().size_full());
            // In Paseo the page has painted the header, so nothing follows the mouse.
            source.drag(whole, &path, |_, _| gpui::Empty.into_any_element())
        }));
        let diffs = self.diffs.clone();
        Control::new(name, header, Ring::Missing)
            .on_click(Box::new(move |_, _, cx| {
                diffs.update(cx, |diffs, cx| diffs.toggle(&path, cx));
            }))
            .into_any_element()
    }

    fn scrollbar(&self, cx: &App) -> Option<AnyElement> {
        let diffs = self.diffs.read(cx);
        let bar = diffs.bar()?;
        let diffs_there = self.diffs.clone();
        let grab = bar.draw(diffs.held.is_some(), cx.theme());
        let grab = grab.on_mouse_down(MouseButton::Left, move |event, _, cx| {
            cx.stop_propagation();
            diffs_there.update(cx, |diffs, cx| {
                diffs.held = Some((event.position.y, px(diffs.scroll as f32)));
                cx.notify();
            });
        });
        Some(track().child(grab).into_any_element())
    }
}

fn with_fonts<T>(look: &Look, window: &Window, work: impl FnOnce(&Fonts) -> T) -> T {
    work(&Fonts {
        system: window.text_system(),
        ui: &look.style.choices.ui,
        mono: &look.style.choices.mono,
        scale: window.scale_factor(),
    })
}

impl Element for Page {
    type RequestLayoutState = ();
    type PrepaintState = (Hitbox, Vec<AnyElement>);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut layout = LayoutStyle::default();
        layout.size.width = relative(1.).into();
        layout.size.height = relative(1.).into();
        (window.request_layout(layout, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        self.diffs.update(cx, |diffs, cx| {
            diffs.resize(bounds.size, cx);
            with_fonts(&self.look, window, |fonts| diffs.settle(&self.look, fonts));
        });
        // The same whole pixels as those of the lines.
        let scale = f64::from(window.scale_factor());
        let mut parts = Vec::new();
        let mut spots = Vec::new();
        let diffs = self.diffs.read(cx);
        if let Some(document) = diffs.document() {
            let scroll = (diffs.scroll * scale).round() / scale;
            let seen = Stretch {
                top: diffs.scroll,
                height: diffs.view(),
            };
            for at in document.sections_in(seen) {
                let top = document.header_top(at, diffs.scroll) - diffs.scroll;
                let header = self.header(at, &document.sections()[at], diffs);
                let place = Bounds::new(point(px(0.), px(top as f32)), bounds.size);
                parts.push((header, place));
            }
            for section in &document.sections()[document.sections_in(seen)] {
                for row in &section.shown_rows()[section.rows_in(seen)] {
                    let cells = row.cells().filter(|_| row.room > 0.);
                    let Some(cells) = cells else { continue };
                    let width = document.column_width(cells);
                    let top = section.body() + row.top + row.text_height() - scroll;
                    for (column, cell) in cells.iter() {
                        let left = column as f64 * width;
                        let place = [left, top, width, row.room].map(|length| px(length as f32));
                        spots.extend(section.spot(cell).map(|spot| (spot, place)));
                    }
                }
            }
        }
        let draw = diffs.notes.as_ref().map(|notes| notes.draw.clone());
        // Paseo has them over the header that stays at the top, too.
        for (spot, [left, top, width, height]) in spots {
            let note = draw.as_ref().and_then(|draw| draw(&spot, window, cx));
            parts.extend(note.map(|note| {
                let place = Bounds::new(point(left, top), gpui::size(width, height));
                (notes::over(self.diffs.clone(), note), place)
            }));
        }
        let whole = Bounds::new(point(px(0.), px(0.)), bounds.size);
        parts.extend(self.scrollbar(cx).map(|bar| (bar, whole)));
        if let Some(adding) = &self.diffs.read(cx).adding {
            let place = point(px(adding.left as f32), px(adding.top as f32));
            let button = notes::button(self.diffs.clone(), adding, cx);
            parts.push((button, Bounds::new(place, bounds.size)));
        }
        let parts = window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let parts = parts.into_iter().map(|(mut part, place)| {
                let room = place.size.map(AvailableSpace::Definite);
                part.prepaint_as_root(bounds.origin + place.origin, room, window, cx);
                part
            });
            parts.collect()
        });
        (hitbox, parts)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        (hitbox, parts): &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            self.draw(bounds, window, cx);
            for part in parts {
                part.paint(window, cx);
            }
        });
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        self.listen(bounds, hitbox, window);
    }
}

impl Page {
    fn draw(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let diffs = self.diffs.read(cx);
        let Some(document) = diffs.document() else {
            return;
        };
        let system = window.text_system().clone();
        let choices = &self.look.style.choices;
        let fonts = Fonts {
            system: &system,
            ui: &choices.ui,
            mono: &choices.mono,
            scale: window.scale_factor(),
        };
        // Otherwise lines would be between pixels.
        let scale = f64::from(window.scale_factor());
        let whole = |length: f64| (length * scale).round() / scale;
        let painter = Painter {
            bounds,
            document,
            look: &self.look,
            fonts: &fonts,
            scroll: whole(diffs.scroll),
            sideways: &|file: &File| whole(diffs.sideways(file)),
            selection: diffs.selection.as_ref(),
            active: diffs.active.as_deref(),
        };
        painter.paint(window, cx);
    }

    fn listen(&self, bounds: Bounds<Pixels>, hitbox: &Hitbox, window: &mut Window) {
        let (diffs, page) = (self.diffs.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase.capture() {
                diffs.update(cx, |diffs, cx| diffs.press_anywhere(true, cx));
            } else if bounds.contains(&event.position) {
                let at = event.position - bounds.origin;
                diffs.update(cx, |diffs, cx| match event.button {
                    MouseButton::Left if page.is_hovered(window) => {
                        diffs.press(event, at, window, cx);
                    }
                    MouseButton::Right if page.is_hovered(window) => {
                        diffs.open_menu(at, event.position, cx)
                    }
                    _ => {}
                });
            }
        });
        let diffs = self.diffs.clone();
        on_long_press(hitbox.clone(), window, move |place, _, cx| {
            let at = place - bounds.origin;
            diffs.update(cx, |diffs, cx| diffs.rest_finger(at, place, cx))
        });
        let (diffs, page) = (self.diffs.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            diffs.update(cx, |diffs, cx| {
                if event.pressed_button != Some(MouseButton::Left) {
                    diffs.drag = None;
                }
                if let (Some((from, scroll)), Some(bar)) = (diffs.held, diffs.bar()) {
                    let to = bar.offset_after(scroll, event.position.y - from);
                    diffs.scroll_to(to.into(), cx);
                    return;
                }
                let at = event.position - bounds.origin;
                diffs.move_mouse(at, page.is_hovered(window), cx);
            });
        });
        let diffs = self.diffs.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
            if phase.capture() {
                diffs.update(cx, |diffs, cx| {
                    diffs.press_anywhere(false, cx);
                    if event.button == MouseButton::Left {
                        if diffs.held.take().is_some() {
                            cx.notify();
                        }
                        diffs.release(event.position - bounds.origin, cx);
                    }
                });
            }
        });
        let diffs = self.diffs.clone();
        window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
            diffs.update(cx, |diffs, cx| {
                if diffs.active.take().is_some() {
                    cx.notify();
                }
            });
        });
        let (diffs, page) = (self.diffs.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase.bubble() && page.should_handle_scroll(window) {
                let at = event.position - bounds.origin;
                if diffs.update(cx, |diffs, cx| diffs.wheel(event, at, window, cx)) {
                    cx.stop_propagation();
                }
            }
        });
    }
}
