//! Drawing diagrams. What does it is a large program, so the app says where it is.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext, Global, Task};
use paseo_content::diagrams::{Drawn, Recent, Scheme};

use crate::content::Bitmap;
use crate::content::picture::Diagram;

/// A diagram to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub source: String,
    pub is_dark: bool,
    /// How wide the page is, in points. Some diagrams fill it.
    pub page_width: f32,
    /// Whether dates are left out that would be on top of others.
    pub thins_dates: bool,
}

/// Draws diagrams as SVG.
pub trait Draws {
    /// `None` if it is no diagram.
    fn draw(&self, wanted: Wanted, cx: &App) -> Task<Option<String>>;
}

struct Diagrams {
    draws: Rc<dyn Draws>,
    recent: Recent<Arc<Bitmap>>,
}

impl Global for Diagrams {}

/// Texts show the sources of their diagrams until this is called.
pub fn draw_with(draws: impl Draws + 'static, cx: &mut App) {
    cx.set_global(Diagrams {
        draws: Rc::new(draws),
        recent: Recent::default(),
    });
}

pub(crate) fn can_be_drawn(cx: &App) -> bool {
    cx.has_global::<Diagrams>()
}

/// One that was drawn before.
pub(crate) fn known(source: &str, scheme: Scheme, cx: &App) -> Option<Drawn<Arc<Bitmap>>> {
    cx.try_global::<Diagrams>()?.recent.get(source, scheme)
}

pub(crate) fn remember(drawn: Drawn<Arc<Bitmap>>, cx: &mut App) {
    if can_be_drawn(cx) {
        cx.global_mut::<Diagrams>().recent.add(drawn);
    }
}

/// Draws it while the app goes on.
pub(crate) fn draw(diagram: Diagram, page_width: f32, cx: &App) -> Task<Option<Arc<Bitmap>>> {
    let Some(diagrams) = cx.try_global::<Diagrams>() else {
        return Task::ready(None);
    };
    let wanted = Wanted {
        source: diagram.source.clone(),
        is_dark: diagram.scheme == Scheme::Dark,
        page_width,
        // Paseo's app for phones forgets this.
        thins_dates: !crate::device::PhoneApp::is_here(cx),
    };
    let svg = diagrams.draws.draw(wanted, cx);
    let renderer = cx.svg_renderer();
    cx.background_spawn(async move {
        let svg = svg.await?;
        Bitmap::of_diagram(&svg, diagram, &renderer).map(Arc::new)
    })
}
