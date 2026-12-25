//! The view of code, output or a change, line by line.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, AvailableSpace, Bounds, Context, CursorStyle, Element, ElementId, Entity, GlobalElementId,
    Hitbox, HitboxBehavior, InspectorElementId, LayoutId, Pixels, Style as LayoutStyle,
    Subscription, Window, px, size,
};
use paseo_content::markdown::copy::Spot;

use super::face::Fonts;
use super::page::{Area, Page};
use super::paint::Painter;
use super::picture::Pictures;
use super::rows::{Layout, Rows, Wrapped};
use super::selection::{Place, Seen, Selection};
use super::style::{Choices, Density, Style};
use crate::theme::ActiveTheme;

/// Shows lines that don't wrap, except after [`Listing::wrapped`]. It is as wide as the widest one, or as the room that
/// it has, and leaves scrolling to what it is in. Only the lines in sight are drawn, so there can be many.
pub struct Listing {
    rows: Rc<Rows>,
    choices: Choices,
    wrapped: Option<Wrapped>,
    layout: Option<Rc<Layout>>,
    place: Place,
    selection: Option<(Entity<Selection>, Subscription)>,
}

impl Listing {
    pub fn new(rows: Rows, choices: Choices) -> Self {
        Self {
            rows: Rc::new(rows),
            choices,
            wrapped: None,
            layout: None,
            place: Place::default(),
            selection: None,
        }
    }

    pub fn set_rows(&mut self, rows: Rows, cx: &mut Context<Self>) {
        if *self.rows == rows {
            return;
        }
        if let Some((selection, _)) = &self.selection {
            selection.update(cx, |selection, cx| {
                selection.move_edges(self.place, |edge| self.rows.edge_in(&rows, edge), cx);
            });
        }
        self.rows = Rc::new(rows);
        if let Some((selection, _)) = &self.selection {
            selection.update(cx, |selection, _| {
                selection.add(self.place, (&self.rows).into());
            });
        }
        cx.notify();
    }

    pub fn set_look(&mut self, choices: Choices, cx: &mut Context<Self>) {
        if self.choices != choices {
            self.choices = choices;
            cx.notify();
        }
    }

    /// Its lines go on in the next one where the room ends, and look like this.
    #[must_use]
    pub const fn wrapped(mut self, wrapped: Wrapped) -> Self {
        self.wrapped = Some(wrapped);
        self
    }

    /// As [`Self::wrapped`], later. It changes nothing if the lines don't wrap.
    pub fn set_wrapped(&mut self, wrapped: Wrapped, cx: &mut Context<Self>) {
        if self.wrapped.is_some_and(|before| before != wrapped) {
            self.wrapped = Some(wrapped);
            cx.notify();
        }
    }

    /// Lets people select in it, together with the other texts of the selection.
    #[must_use]
    pub fn selected_in(
        mut self,
        selection: &Entity<Selection>,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Self {
        // It can be copied before anybody has seen it.
        selection.update(cx, |selection, _| selection.add(place, (&self.rows).into()));
        let changes = cx.observe(selection, |_, _, cx| cx.notify());
        self.selection = Some((selection.clone(), changes));
        self.place = place;
        self
    }

    fn selected(&self, cx: &App) -> Option<Range<Spot>> {
        let selected = self.selection.as_ref()?.0.read(cx).within(self.place)?;
        Some(self.rows.shown(selected))
    }

    fn style(&self, cx: &App) -> Style {
        Style::new(cx.theme(), self.choices.clone(), Density::default())
    }

    /// `room` is how wide it can be, which matters only if its lines wrap.
    fn laid(&mut self, style: &Style, room: Pixels, window: &Window) -> Rc<Layout> {
        let wrapped = self.wrapped.map(|wrapped| (wrapped, room.into()));
        let scale = window.scale_factor();
        if let Some(layout) = &self.layout
            && layout.is_for(&self.rows, style, wrapped, scale)
        {
            return layout.clone();
        }
        let layout = with_fonts(style, window, |fonts| {
            Layout::new(self.rows.clone(), style, wrapped, fonts)
        });
        self.layout.insert(Rc::new(layout)).clone()
    }
}

pub(super) fn with_fonts<T>(style: &Style, window: &Window, work: impl FnOnce(&Fonts) -> T) -> T {
    work(&Fonts {
        system: window.text_system(),
        ui: &style.choices.ui,
        mono: &style.choices.mono,
        scale: window.scale_factor(),
    })
}

impl Render for Listing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Lines {
            listing: cx.entity(),
            style: Rc::new(self.style(cx)),
        }
    }
}

struct Lines {
    listing: Entity<Listing>,
    style: Rc<Style>,
}

struct Laid {
    page: Rc<Page>,
    /// Text that can be selected.
    texts: Vec<Hitbox>,
}

impl Element for Lines {
    type RequestLayoutState = ();
    type PrepaintState = Laid;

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
        _: &mut App,
    ) -> (LayoutId, ()) {
        let (listing, style) = (self.listing.clone(), self.style.clone());
        let id = window.request_measured_layout(
            LayoutStyle::default(),
            move |known, available, window, cx| {
                let room = match available.width {
                    AvailableSpace::Definite(room) => room,
                    AvailableSpace::MinContent | AvailableSpace::MaxContent => px(0.),
                };
                let (layout, wraps) = listing.update(cx, |listing, _| {
                    // Without a known width, each line is as long as it is.
                    let most = known.width.unwrap_or(room);
                    let most = if most > px(0.) { most } else { Pixels::MAX };
                    (
                        listing.laid(&style, most, window),
                        listing.wrapped.is_some(),
                    )
                });
                let width = if wraps && room > px(0.) {
                    known.width.unwrap_or(room)
                } else {
                    known.width.unwrap_or(px(layout.width).max(room))
                };
                size(width, px(layout.height()))
            },
        );
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Laid {
        let layout = self.listing.update(cx, |listing, _| {
            listing.laid(&self.style, bounds.size.width, window)
        });
        let visible = bounds.intersect(&window.content_mask().bounds);
        let height = |y: Pixels| f32::from(y - bounds.top());
        let seen = height(visible.top())..height(visible.bottom());
        let width = f32::from(bounds.size.width);
        let page = with_fonts(&self.style, window, |fonts| layout.page(seen, width, fonts));
        let page = Rc::new(page);
        let texts = page.texts.iter().map(|text| &text.item);
        let texts = texts.filter(|text| !text.is_marker).flat_map(|text| {
            text.lines.iter().map(|line| Area {
                x: text.x,
                y: text.y + line.top,
                width: line.width,
                height: line.height,
            })
        });
        let texts = texts
            .map(|area| window.insert_hitbox(area.bounds() + bounds.origin, HitboxBehavior::Normal))
            .collect();
        let listing = self.listing.read(cx);
        if let Some((selection, _)) = &listing.selection {
            let (place, content) = (listing.place, (&listing.rows).into());
            let seen = Seen {
                bounds,
                visible,
                page: page.clone(),
                scrolls: Vec::new(),
            };
            selection
                .clone()
                .update(cx, |selection, _| selection.show(place, content, seen));
        }
        Laid { page, texts }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) {
        let painter = Painter {
            origin: bounds.origin,
            page: &laid.page,
            style: &self.style,
            scrolls: &[],
            selected: self.listing.read(cx).selected(cx),
            marking: self.style.selected_plainly,
            found: None,
            hovered: None,
            figures: &[],
            pictures: &Pictures::new(),
            elapsed: Duration::ZERO,
        };
        painter.paint(window, cx);
        for text in &laid.texts {
            window.set_cursor_style(CursorStyle::IBeam, text);
        }
    }
}

#[cfg(feature = "driver")]
impl Listing {
    /// How large all of it is, and where each piece of text is, to compare it with the original: what it says, and its
    /// left, top, width and height.
    pub fn places(&mut self, window: &Window, cx: &App) -> ([f32; 2], Vec<(String, [f32; 4])>) {
        let style = self.style(cx);
        let room = self.layout.as_ref();
        let room = room.map_or(Pixels::MAX, |layout| px(layout.room()));
        let layout = self.laid(&style, room, window);
        let page = with_fonts(&style, window, |fonts| {
            layout.page(0. ..f32::MAX, layout.width, fonts)
        });
        ([layout.width, layout.height()], page.places())
    }
}
