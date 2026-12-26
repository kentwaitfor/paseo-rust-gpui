//! The view of text without Markdown, such as what the user wrote.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, AvailableSpace, Bounds, Context, CursorStyle, Element, ElementId, Entity, GlobalElementId,
    Hitbox, HitboxBehavior, InspectorElementId, LayoutId, Pixels, Style as LayoutStyle,
    Subscription, Window, px, size,
};
use paseo_content::markdown::copy::Spot;

use super::face::{Face, FaceKind};
use super::listing::with_fonts;
use super::page::{Area, Page, Placed, SetText};
use super::paint::Painter;
use super::passage::{Builder, Look, Passage, Setting, Side, Spaces};
use super::picture::Pictures;
use super::selection::{Place, Seen, Selection};
use super::style::{Choices, Density, Style};
use crate::color::Color;
use crate::theme::ActiveTheme;

/// How a text looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lettering {
    pub size: Pixels,
    pub line_height: Pixels,
    pub color: Color,
}

/// Shows a text with all its spaces and line breaks. Lines that are too long go on below.
pub struct Plain {
    text: Rc<str>,
    lettering: Lettering,
    choices: Choices,
    shaped: Option<Shaped>,
    place: Place,
    selection: Option<(Entity<Selection>, Subscription)>,
}

/// The text in its font, as long as nothing about it changes.
struct Shaped {
    text: Rc<str>,
    look: Look,
    choices: Choices,
    scale: f32,
    passage: Rc<Passage>,
    space: f32,
}

impl Plain {
    pub fn new(text: &str, lettering: Lettering, choices: Choices) -> Self {
        Self {
            text: text.into(),
            lettering,
            choices,
            shaped: None,
            place: Place::default(),
            selection: None,
        }
    }

    /// As in a browser, a selection that started or ended in the text does so at its start then.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if *self.text == *text {
            return;
        }
        self.text = text.into();
        if let Some((selection, _)) = &self.selection {
            selection.update(cx, |selection, cx| {
                selection.leave(self.place, &[0], cx);
                selection.add(self.place, (&self.text).into());
            });
        }
        cx.notify();
    }

    pub fn set_look(&mut self, lettering: Lettering, choices: Choices, cx: &mut Context<Self>) {
        if self.lettering != lettering || self.choices != choices {
            self.lettering = lettering;
            self.choices = choices;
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
        selection.update(cx, |selection, _| selection.add(place, (&self.text).into()));
        let changes = cx.observe(selection, |_, _, cx| cx.notify());
        self.selection = Some((selection.clone(), changes));
        self.place = place;
        self
    }

    /// How high it gets in this width.
    pub fn height(&mut self, width: Pixels, window: &Window, cx: &App) -> Pixels {
        let style = self.style(cx);
        px(self.page(width.into(), &style, window).height)
    }

    fn style(&self, cx: &App) -> Style {
        Style::new(cx.theme(), self.choices.clone(), Density::default())
    }

    fn face(&self) -> Face {
        Face {
            kind: FaceKind::Text,
            is_bold: false,
            is_italic: false,
            size: self.lettering.size.into(),
        }
    }

    fn shaped(&mut self, style: &Style, window: &Window) -> &Shaped {
        let look = Look {
            face: self.face(),
            color: self.lettering.color.into(),
            breaks_anywhere: true,
            ..style.look()
        };
        let scale = window.scale_factor();
        let last = self.shaped.take().filter(|last| {
            Rc::ptr_eq(&last.text, &self.text)
                && last.look == look
                && last.choices == style.choices
                && last.scale == scale
        });
        self.shaped.insert(last.unwrap_or_else(|| {
            let mut builder = Builder::new(Spaces::Keep { is_colored: false });
            builder.text(&self.text, look, Spot::default());
            with_fonts(style, window, |fonts| Shaped {
                text: self.text.clone(),
                look,
                choices: style.choices.clone(),
                scale,
                passage: Rc::new(builder.shape(fonts)),
                space: fonts.shape(" ", look.face).width.into(),
            })
        }))
    }

    /// How wide it is if no line goes on below.
    fn full_width(&mut self, style: &Style, window: &Window) -> f32 {
        self.shaped(style, window).passage.full_width().ceil()
    }

    fn page(&mut self, width: f32, style: &Style, window: &Window) -> Page {
        let setting = Setting {
            face: self.face(),
            line_height: Some(self.lettering.line_height.into()),
            side: Side::Left,
        };
        let shaped = self.shaped(style, window);
        let (lines, reach) = with_fonts(style, window, |fonts| {
            let lines = shaped.passage.lines(width, setting, fonts);
            (lines, fonts.reach(setting.face))
        });
        let height = lines.last().map_or(0., |line| line.top + line.height);
        let text = SetText {
            passage: shaped.passage.clone(),
            lines,
            x: 0.,
            y: 0.,
            space: shaped.space,
            reach,
            is_marker: false,
        };
        Page {
            height,
            texts: vec![Placed {
                item: text,
                scrolled: None,
            }],
            ..Page::default()
        }
    }
}

impl Render for Plain {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Text {
            plain: cx.entity(),
            style: Rc::new(self.style(cx)),
        }
    }
}

struct Text {
    plain: Entity<Plain>,
    style: Rc<Style>,
}

struct Laid {
    page: Rc<Page>,
    /// Text that can be selected.
    lines: Vec<Hitbox>,
}

impl Element for Text {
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
        let (plain, style) = (self.plain.clone(), self.style.clone());
        let id = window.request_measured_layout(
            LayoutStyle::default(),
            move |known, available, window, cx| {
                plain.update(cx, |plain, _| {
                    let full = px(plain.full_width(&style, window));
                    let width = known.width.unwrap_or(match available.width {
                        AvailableSpace::Definite(room) => full.min(room),
                        AvailableSpace::MaxContent => full,
                        AvailableSpace::MinContent => px(0.),
                    });
                    let page = plain.page(width.into(), &style, window);
                    size(width, px(page.height))
                })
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
        let page = self.plain.update(cx, |plain, _| {
            plain.page(bounds.size.width.into(), &self.style, window)
        });
        let page = Rc::new(page);
        let visible = bounds.intersect(&window.content_mask().bounds);
        let lines = page.texts.iter().flat_map(|text| &text.item.lines);
        let areas = lines.map(|line| Area {
            x: line.x,
            y: line.top,
            width: line.width,
            height: line.height,
        });
        let areas = areas
            .map(|area| area.bounds() + bounds.origin)
            .filter(|area| area.intersects(&visible));
        let lines = areas
            .map(|area| window.insert_hitbox(area, HitboxBehavior::Normal))
            .collect();
        let plain = self.plain.read(cx);
        if let Some((selection, _)) = &plain.selection {
            let (place, content) = (plain.place, (&plain.text).into());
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
        Laid { page, lines }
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
        let plain = self.plain.read(cx);
        let selection = plain.selection.as_ref();
        let marks = selection.map(|(selection, _)| selection.read(cx));
        let painter = Painter {
            origin: bounds.origin,
            page: &laid.page,
            style: &self.style,
            scrolls: &[],
            selected: marks.and_then(|selection| selection.within(plain.place)),
            marking: self.style.selected_plainly,
            found: marks.and_then(|selection| selection.found_in(plain.place)),
            hovered: None,
            figures: &[],
            pictures: &Pictures::new(),
            elapsed: Duration::ZERO,
        };
        painter.paint(window, cx);
        if selection.is_some() {
            for line in &laid.lines {
                window.set_cursor_style(CursorStyle::IBeam, line);
            }
        }
    }
}

#[cfg(feature = "driver")]
impl Plain {
    /// Where each piece of text is in this width: what it says, and its left, top, width and height.
    pub fn places(&mut self, width: Pixels, window: &Window, cx: &App) -> Vec<(String, [f32; 4])> {
        let style = self.style(cx);
        self.page(width.into(), &style, window).places()
    }
}
