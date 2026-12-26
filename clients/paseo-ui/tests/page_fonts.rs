//! Drawing where only the page's own font is there, as in a browser.

use std::borrow::Cow;
use std::io;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    Bounds, Context, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, HeadlessAppContext,
    LineLayout, NoopTextSystem, Pixels, PlatformTextSystem, RenderGlyphParams, Result, Size,
    TextRenderingMode, Window, deferred, div, px, size,
};
use paseo_ui::tight::tight;

const PAGE: &str = "Of the page";

/// Knows one family. GPUI stops the app when it has to draw with another one.
struct OneFamily(NoopTextSystem);

impl PlatformTextSystem for OneFamily {
    fn font_id(&self, font: &Font) -> Result<FontId> {
        if font.family != PAGE {
            return Err(io::Error::other(format!("there is no {}", font.family)).into());
        }
        self.0.font_id(font)
    }

    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.0.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        vec![PAGE.into()]
    }

    fn font_metrics(&self, font: FontId) -> FontMetrics {
        self.0.font_metrics(font)
    }

    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> Result<Bounds<f32>> {
        self.0.typographic_bounds(font, glyph)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> Result<Size<f32>> {
        self.0.advance(font, glyph)
    }

    fn glyph_for_char(&self, font: FontId, letter: char) -> Option<GlyphId> {
        self.0.glyph_for_char(font, letter)
    }

    fn glyph_raster_bounds(&self, glyph: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.0.glyph_raster_bounds(glyph)
    }

    fn rasterize_glyph(
        &self,
        glyph: &RenderGlyphParams,
        bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.0.rasterize_glyph(glyph, bounds)
    }

    fn layout_line(&self, text: &str, size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.0.layout_line(text, size, runs)
    }

    fn recommended_rendering_mode(&self, font: FontId, size: Pixels) -> TextRenderingMode {
        self.0.recommended_rendering_mode(font, size)
    }
}

struct Page;

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let floating = deferred(div().child(tight("Ctrl+E")));
        div().size_full().font_family(PAGE).child(floating)
    }
}

#[test]
fn keys_in_something_that_floats_have_the_font_of_the_page() {
    let mut app = HeadlessAppContext::new(Arc::new(OneFamily(NoopTextSystem::new())));
    app.open_window(size(px(200.), px(100.)), |_, cx| cx.new(|_| Page))
        .expect("the page can be drawn");
}
