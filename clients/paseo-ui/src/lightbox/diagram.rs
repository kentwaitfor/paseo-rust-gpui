//! A diagram that fills the window. It is drawn again for this, because some have more to show then.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, Pixels, Size, Stateful, Task, WeakEntity, Window, div,
    px,
};
use paseo_content::markdown::prepare::Options;

use super::Lightbox;
use crate::content::picture::Diagram;
use crate::content::{Bitmap, Choices, Density, Markdown};
use crate::device::PhoneApp;
use crate::diagrams;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{MERMAID_CLOSE, MERMAID_SOURCE, MERMAID_WINDOW, Name, Named};
use crate::popup::is_compact;
use crate::theme::{ActiveTheme, radius};
use crate::zoom::{Action, Zoom};

/// Between the picture and the edges of the window.
const PADDING: Pixels = px(24.);

pub(super) struct DiagramView {
    zoom: Entity<Zoom>,
    source: Entity<Markdown>,
    /// Only the app for phones has a button for it.
    shows_source: bool,
    _drawing: Task<()>,
}

impl DiagramView {
    pub fn new(
        picture: Arc<Bitmap>,
        diagram: Diagram,
        window: &Window,
        cx: &mut Context<Lightbox>,
    ) -> Self {
        let is_phone = PhoneApp::is_here(cx);
        let source = fenced(&diagram.source);
        let density = Density {
            is_narrow: is_compact(window),
            ..Density::default()
        };
        let choices = Choices::of(cx);
        let source = Markdown::new(&source, Options::default(), choices, density);
        let own = cx.weak_entity();
        let zoom = cx.new(|cx| {
            let zoom = Zoom::new(MERMAID_WINDOW, picture, cx).labeled("Diagram");
            if is_phone {
                return zoom.without_toolbar();
            }
            zoom.padded(PADDING)
                .below_mouse()
                .with_actions(vec![closing(own.clone())])
                .on_press_beside(move |window, cx| close(&own, window, cx))
        });
        let width = zoom.read(cx).first_width(room(window));
        let drawing = diagrams::draw(diagram, width.into(), cx);
        let shown = zoom.downgrade();
        let drawing = cx.spawn(async move |_, cx| {
            // The one from the text stays if this one can't be drawn.
            if let Some(picture) = drawing.await {
                // It may be closed by then.
                let _ = shown.update(cx, |zoom, cx| zoom.set_bitmap(picture, cx));
            }
        });
        Self {
            zoom,
            source: cx.new(|_| source.without_diagrams()),
            shows_source: false,
            _drawing: drawing,
        }
    }

    pub fn render(&self, window: &Window, cx: &Context<Lightbox>) -> Div {
        let insets = window.insets().safe_area;
        let surface = cx.theme().colors.surface0;
        let picture = div()
            .absolute()
            .top(insets.top)
            .right(insets.right)
            .bottom(insets.bottom)
            .left(insets.left)
            .child(self.zoom.clone());
        let page = div().size_full().bg(surface);
        if !PhoneApp::is_here(cx) {
            return page.child(picture);
        }
        let source = div()
            .named(Name::new("mermaid-source"))
            .absolute()
            .size_full()
            .overflow_y_scroll()
            .bg(surface)
            .pt_12()
            .px_4()
            .pb_4()
            .child(self.source.clone());
        let picture = picture.when(self.shows_source, |picture| picture.child(source));
        let buttons = div()
            .absolute()
            .top(insets.top + px(12.))
            .right_4()
            // Else the picture below takes a finger on them.
            .occlude()
            .flex()
            .gap_2()
            .children(self.phone_buttons(cx));
        page.child(picture).child(buttons)
    }

    fn phone_buttons(&self, cx: &Context<Lightbox>) -> [AnyElement; 2] {
        let turn = cx.listener(|lightbox, _, _, cx| {
            if let Some(diagram) = &mut lightbox.diagram {
                diagram.shows_source = !diagram.shows_source;
                cx.notify();
            }
        });
        let close = cx.listener(|lightbox, _, window, cx| lightbox.close(window, cx));
        let (label, icon) = if self.shows_source {
            ("View diagram", Icon::Workflow)
        } else {
            ("View source", Icon::Code)
        };
        [
            phone_button((MERMAID_SOURCE, label), icon, cx)
                .on_click(turn)
                .into_any_element(),
            phone_button((MERMAID_CLOSE, "Close"), Icon::X, cx)
                .on_click(close)
                .into_any_element(),
        ]
    }
}

fn close(lightbox: &WeakEntity<Lightbox>, window: &mut Window, cx: &mut App) {
    // The window may be closing.
    let _ = lightbox.update(cx, |lightbox, cx| lightbox.close(window, cx));
}

fn closing(lightbox: WeakEntity<Lightbox>) -> Action {
    Action {
        name: MERMAID_CLOSE,
        label: "Close",
        icon: Icon::X,
        act: std::rc::Rc::new(move |window, cx| close(&lightbox, window, cx)),
    }
}

/// How much of the window is there for the picture.
fn room(window: &Window) -> Size<Pixels> {
    let insets = window.insets().safe_area;
    let area = window.viewport_size();
    Size {
        width: area.width - insets.left - insets.right,
        height: area.height - insets.top - insets.bottom,
    }
}

fn phone_button((name, label): (Name, &'static str), icon: Icon, cx: &App) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    div()
        .named(name)
        .role(gpui::Role::Button)
        .aria_label(label)
        .p_2()
        .rounded(radius::LG)
        .bg(colors.surface2)
        .child(
            icon.draw(px(20.), Sizing::Pointer)
                .text_color(colors.foreground),
        )
}

/// The source as code of a text.
fn fenced(source: &str) -> String {
    let runs = source.split(|letter| letter != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or_default().max(2) + 1);
    format!("{fence}mermaid\n{source}\n{fence}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_with_fences_stays_whole() {
        assert_eq!(fenced("a"), "```mermaid\na\n```");
        assert_eq!(fenced("a\n```\nb"), "````mermaid\na\n```\nb\n````");
    }
}
