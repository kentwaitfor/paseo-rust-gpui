//! The diagrams of a text: what is seen of each while its source grows, and what is still to be drawn.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Corners, DevicePixels, Entity, Pixels, Size, Task, Window, canvas, div, px, size,
};
use paseo_content::diagrams::{
    Drawn, Input, Outcome, Phase, Preview, Queue, Request, Scheme, is_safe,
};
use paseo_content::markdown::prepare::Growth;

use super::picture::Bitmap;
use super::style::{CODE_PADDING, CODE_RADIUS};
use crate::device::PhoneApp;
use crate::diagrams::known;
use crate::names::{MERMAID_PICTURE, Named};
use crate::theme::{self, ActiveTheme};
use crate::zoom::{Action, Wheel, Zoom};

/// People see no more of a diagram than this without a view of its own.
const HIGHEST: f32 = 480.;
/// A lower box would cut the buttons off.
const LOWEST: f32 = 56.;
const LEAST_SCALE: f32 = 0.25;

/// The box around the picture of a diagram.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    picture: Size<f32>,
    /// In the app for phones, there is space around the picture.
    is_padded: bool,
}

impl Frame {
    fn new(picture: Size<f32>, cx: &App) -> Self {
        Self {
            picture,
            is_padded: PhoneApp::is_here(cx),
        }
    }

    pub fn height(&self, width: f32) -> f32 {
        let Size {
            width: own_width,
            height,
        } = self.picture.map(|length| length.max(1.));
        let most = height.min(HIGHEST);
        if !self.is_padded {
            return most.max(LOWEST);
        }
        let room = width - 2. * CODE_PADDING;
        (room * height / own_width).clamp(0., most) + 2. * CODE_PADDING
    }
}

/// How wide something can be that is drawn in a box of this width.
pub(crate) fn page_width(width: f32, cx: &App) -> f32 {
    if PhoneApp::is_here(cx) {
        width - 2. * CODE_PADDING
    } else {
        width
    }
}

pub(crate) fn scheme(cx: &App) -> Scheme {
    match cx.theme().scheme {
        theme::Scheme::Light => Scheme::Light,
        theme::Scheme::Dark => Scheme::Dark,
    }
}

pub(super) struct Diagram {
    preview: Preview<Arc<Bitmap>>,
    queue: Queue,
    /// The one that is drawn now.
    pub drawing: Option<Task<()>>,
    /// As wide as its box was when it was drawn last.
    pub width: f32,
    /// Whether somebody wants to see the source in place of the picture.
    pub shows_source: bool,
    view: Option<Entity<Zoom>>,
}

impl Diagram {
    pub fn new(source: &str, growth: Growth, cx: &App) -> Self {
        Self {
            preview: Preview::new(input(source, growth, cx)),
            queue: Queue::default(),
            drawing: None,
            width: 0.,
            shows_source: false,
            view: None,
        }
    }

    /// Takes the source and the colors that there are now.
    pub fn change(&mut self, source: &str, growth: Growth, cx: &App) {
        if !self.preview.is_of(source, phase(growth), scheme(cx)) {
            self.preview.change(input(source, growth, cx));
        }
    }

    /// The picture that there is, also if people see the source now.
    pub fn picture(&self) -> Option<&Arc<Bitmap>> {
        self.preview.visible().map(|drawn| &drawn.picture)
    }

    /// `None` if people see the source.
    pub fn frame(&self, cx: &App) -> Option<Frame> {
        let picture = self.picture().filter(|_| !self.shows_source)?;
        Some(Frame::new(picture.own_size(), cx))
    }

    /// What to draw now, if something is to be drawn and nothing else is.
    pub fn next(&mut self) -> Option<Request> {
        self.queue.add(self.preview.request()?)
    }

    /// Something was drawn or can't be. Returns what to draw next.
    pub fn finish(
        &mut self,
        request: Request,
        picture: Option<Arc<Bitmap>>,
    ) -> (Option<Drawn<Arc<Bitmap>>>, Option<Request>) {
        self.drawing = None;
        let drawn = picture.clone().map(|picture| Drawn {
            source: request.source.clone(),
            scheme: request.scheme,
            picture,
        });
        self.preview.finish(Outcome { request, picture });
        let next = self.queue.finish(drawn.is_some());
        (drawn, next)
    }

    #[cfg(feature = "driver")]
    pub fn scale(&self, cx: &App) -> Option<f32> {
        Some(self.view.as_ref()?.read(cx).scale())
    }

    /// The view in which people can move the picture and make it larger.
    pub fn view(
        &mut self,
        actions: impl FnOnce() -> Vec<Action>,
        cx: &mut App,
    ) -> Option<Entity<Zoom>> {
        let picture = self.picture()?.clone();
        let view = self.view.get_or_insert_with(|| {
            cx.new(|cx| {
                Zoom::new(MERMAID_PICTURE, picture.clone(), cx)
                    .labeled("Diagram")
                    .with_actions(actions())
                    .heeding(Wheel::WithKey)
                    .down_to(LEAST_SCALE)
            })
        });
        if !view.read(cx).shows(&picture) {
            view.update(cx, |view, cx| view.set_bitmap(picture, cx));
        }
        Some(view.clone())
    }
}

fn phase(growth: Growth) -> Phase {
    match growth {
        Growth::Growing => Phase::Streaming,
        Growth::Complete => Phase::Complete,
    }
}

fn input(source: &str, growth: Growth, cx: &App) -> Input<Arc<Bitmap>> {
    let scheme = scheme(cx);
    Input {
        source: source.to_owned(),
        phase: phase(growth),
        scheme,
        is_safe: is_safe(source),
        known: known(source, scheme, cx),
    }
}

/// The picture alone. In the app for phones, a tap opens a view for it.
pub(super) fn still(picture: Arc<Bitmap>) -> gpui::Stateful<gpui::Div> {
    let draw = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let Size { width, height } = bounds.size;
        let aspect = picture.aspect();
        let fitted = size(width.min(height * aspect), height.min(width / aspect));
        let bounds = Bounds::centered_at(bounds.center(), fitted);
        let scale = window.scale_factor();
        let pixels = fitted.map(|length| DevicePixels((f32::from(length) * scale).round() as i32));
        // One that can't be painted is left out.
        let image = picture.at(pixels);
        let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
    };
    div()
        .named(MERMAID_PICTURE)
        .role(gpui::Role::Button)
        .aria_label("Diagram")
        .size_full()
        .p(px(CODE_PADDING))
        .rounded(px(CODE_RADIUS))
        .child(canvas(|_, _, _| (), draw).size_full())
}
