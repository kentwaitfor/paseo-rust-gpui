//! Pictures in a text, ready to be painted at any size.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Corners, DevicePixels, Global, Image, ImageFormat, ParsedSvg, Pixels, RenderImage,
    SMOOTH_SVG_SCALE_FACTOR, Size, SvgRenderer, SvgSize, Window, canvas, size,
};
use image::{Frame, RgbaImage};
use paseo_content::diagrams::Scheme;

/// What is known of a picture that a text shows.
#[derive(Debug, Clone, Default)]
pub enum Picture {
    /// Its place in the text stays empty.
    #[default]
    Pending,
    Ready(Arc<Bitmap>),
    /// The text shows its description.
    Unavailable,
}

/// By where they are, as somebody wrote it.
pub(crate) type Pictures = HashMap<String, Picture>;

/// A picture that was read.
pub struct Bitmap {
    /// At its own size and then each half as large as the one before, as Chromium keeps them.
    levels: Vec<Arc<RenderImage>>,
    /// Drawings are drawn again for each size.
    drawing: Option<Drawing>,
    diagram: Option<Diagram>,
}

/// What a picture of a diagram was drawn from. A view of its own can draw it again for more room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Diagram {
    pub source: String,
    pub scheme: Scheme,
}

struct Drawing {
    svg: ParsedSvg,
    renderer: SvgRenderer,
    /// The sizes that were painted last.
    drawn: Mutex<Vec<Arc<RenderImage>>>,
}

/// Some sizes are painted at once, when a picture is in a text more than once.
const DRAWN: usize = 4;

/// What the original shows in the place of a picture that it waits for: an icon in an empty square.
const PLACEHOLDER: &[u8] = include_bytes!("../../assets/icons/pending-picture.svg");

struct Placeholder(Arc<Bitmap>);

impl Global for Placeholder {}

pub(crate) fn init(cx: &mut App) {
    let bitmap = Bitmap::drawing(PLACEHOLDER, &cx.svg_renderer()).expect("it can be read");
    cx.set_global(Placeholder(Arc::new(bitmap)));
}

impl Picture {
    /// Reads the contents of a file. This takes a while for a large picture, so it is not for the main thread.
    pub fn read(bytes: Vec<u8>, renderer: &SvgRenderer) -> Self {
        let bitmap = match format(&bytes) {
            Some(ImageFormat::Svg) => Bitmap::drawing(&bytes, renderer),
            Some(format) => Bitmap::photo(Image::from_bytes(format, bytes), renderer),
            None => None,
        };
        bitmap.map_or(Self::Unavailable, |bitmap| Self::Ready(Arc::new(bitmap)))
    }

    /// What to paint for it.
    pub(crate) fn bitmap<'a>(&'a self, cx: &'a App) -> Option<&'a Arc<Bitmap>> {
        match self {
            Self::Ready(bitmap) => Some(bitmap),
            Self::Pending => Some(&cx.global::<Placeholder>().0),
            Self::Unavailable => None,
        }
    }

    /// How wide it is if it is one high. An empty place is a square.
    pub(crate) fn aspect(&self) -> f32 {
        match self {
            Self::Ready(bitmap) => bitmap.aspect(),
            Self::Pending | Self::Unavailable => 1.,
        }
    }
}

/// A small square with as much of a picture as covers it. One that moves stands still.
pub fn thumbnail(bitmap: Arc<Bitmap>, side: Pixels, radius: Pixels) -> impl IntoElement {
    let draw = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let aspect = bitmap.aspect();
        let whole = size(side * aspect.max(1.), side * (1. / aspect).max(1.));
        let whole = Bounds::centered_at(bounds.center(), whole);
        let scale = window.scale_factor();
        let pixels = whole
            .size
            .map(|length| DevicePixels((f32::from(length) * scale).round() as i32));
        // One that can't be painted is left out.
        let _ = window.paint_image(
            bounds,
            whole,
            Corners::all(radius),
            bitmap.at(pixels),
            0,
            false,
        );
    };
    canvas(|_, _, _| (), draw).size(side)
}

/// Finds out what kind of picture it is, among those that a browser shows.
fn format(bytes: &[u8]) -> Option<ImageFormat> {
    let has = |at: usize, text: &[u8]| bytes.get(at..).is_some_and(|rest| rest.starts_with(text));
    if has(0, b"\x89PNG\r\n\x1a\n") {
        return Some(ImageFormat::Png);
    }
    if has(0, b"\xff\xd8\xff") {
        return Some(ImageFormat::Jpeg);
    }
    if has(0, b"GIF8") {
        return Some(ImageFormat::Gif);
    }
    if has(0, b"RIFF") && has(8, b"WEBP") {
        return Some(ImageFormat::Webp);
    }
    if has(0, b"BM") {
        return Some(ImageFormat::Bmp);
    }
    if has(0, b"\0\0\x01\0") {
        return Some(ImageFormat::Ico);
    }
    let text = str::from_utf8(bytes).ok()?;
    text.contains("<svg").then_some(ImageFormat::Svg)
}

impl Bitmap {
    fn photo(image: Image, renderer: &SvgRenderer) -> Option<Self> {
        let full = image.to_image_data(renderer.clone()).ok()?;
        let mut levels = vec![full];
        // Moving pictures are rarely large.
        if levels[0].frame_count() == 1 {
            while let Some(half) = levels.last().and_then(|last| half(last)) {
                levels.push(Arc::new(half));
            }
        }
        Some(Self {
            levels,
            drawing: None,
            diagram: None,
        })
        .filter(Self::has_area)
    }

    fn drawing(bytes: &[u8], renderer: &SvgRenderer) -> Option<Self> {
        let svg = renderer.parse_svg(bytes).ok()?;
        let full = renderer.render_parsed(&svg, 1.).ok()?;
        Some(Self {
            levels: vec![full],
            drawing: Some(Drawing {
                svg,
                renderer: renderer.clone(),
                drawn: Vec::new().into(),
            }),
            diagram: None,
        })
        .filter(Self::has_area)
    }

    /// A diagram that was drawn as SVG.
    pub(crate) fn of_diagram(svg: &str, diagram: Diagram, renderer: &SvgRenderer) -> Option<Self> {
        let drawing = Self::drawing(svg.as_bytes(), renderer)?;
        Some(Self {
            diagram: Some(diagram),
            ..drawing
        })
    }

    pub(crate) fn diagram(&self) -> Option<&Diagram> {
        self.diagram.as_ref()
    }

    /// How large it is by itself, in whole points.
    pub(crate) fn own_size(&self) -> Size<f32> {
        // GPUI draws them larger, so that they look smooth.
        let scale = self
            .drawing
            .as_ref()
            .map_or(1., |_| SMOOTH_SVG_SCALE_FACTOR);
        self.levels[0]
            .size(0)
            .map(|pixels| (pixels.0 as f32 / scale).ceil())
    }

    fn has_area(&self) -> bool {
        let size = self.levels[0].size(0);
        size.width.0 > 0 && size.height.0 > 0
    }

    pub(crate) fn aspect(&self) -> f32 {
        let size = self.levels[0].size(0);
        size.width.0 as f32 / size.height.0 as f32
    }

    /// The one to paint at a size.
    pub(crate) fn at(&self, size: Size<DevicePixels>) -> Arc<RenderImage> {
        let full = &self.levels[0];
        if let Some(drawing) = &self.drawing {
            return drawing.at(size).unwrap_or_else(|| full.clone());
        }
        let scale = |of: DevicePixels, to: DevicePixels| of.0 as f32 / to.0.max(1) as f32;
        let own = full.size(0);
        let scale = (scale(own.width, size.width) * scale(own.height, size.height)).sqrt();
        let level = scale.max(1.).log2().round() as usize;
        self.levels[level.min(self.levels.len() - 1)].clone()
    }

    /// Whether it moves, and then which of its frames is seen after a time and for how long it stays.
    pub(crate) fn frame(&self, after: Duration) -> Option<(usize, Duration)> {
        let full = &self.levels[0];
        if full.frame_count() < 2 {
            return None;
        }
        let delay = |at| {
            // Browsers slow down what is too fast to see.
            let delay = Duration::from(full.delay(at));
            if delay <= Duration::from_millis(10) {
                Duration::from_millis(100)
            } else {
                delay
            }
        };
        let whole: Duration = (0..full.frame_count()).map(delay).sum();
        let mut left = Duration::from_nanos((after.as_nanos() % whole.as_nanos()) as u64);
        for at in 0..full.frame_count() {
            let delay = delay(at);
            if left < delay {
                return Some((at, delay - left));
            }
            left -= delay;
        }
        None
    }
}

/// Only a picture itself is the same as itself.
impl PartialEq for Bitmap {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Bitmap")
            .field(&self.levels[0].size(0))
            .finish()
    }
}

impl Drawing {
    fn at(&self, size: Size<DevicePixels>) -> Option<Arc<RenderImage>> {
        let mut drawn = self.drawn.lock().ok()?;
        if let Some(found) = drawn.iter().find(|image| image.size(0) == size) {
            return Some(found.clone());
        }
        let image = self
            .renderer
            .render_parsed(&self.svg, SvgSize::ExactSize(size))
            .ok()?;
        if drawn.len() == DRAWN {
            drawn.remove(0);
        }
        drawn.push(image.clone());
        Some(image)
    }
}

/// Makes a picture half as large. Where a side has an odd length, each pixel takes part of three.
fn half(image: &RenderImage) -> Option<RenderImage> {
    let size = image.size(0);
    let (width, height) = (size.width.0 as usize, size.height.0 as usize);
    if width < 2 && height < 2 {
        return None;
    }
    let bytes = image.as_bytes(0)?;
    let parts = |length: usize| -> &'static [u32] {
        match length {
            1 => &[1],
            _ if length.is_multiple_of(2) => &[1, 1],
            _ => &[1, 2, 1],
        }
    };
    let (across, down) = (parts(width), parts(height));
    let all = across.iter().sum::<u32>() * down.iter().sum::<u32>();
    let (new_width, new_height) = ((width / 2).max(1), (height / 2).max(1));
    let mut halved = Vec::with_capacity(new_width * new_height * 4);
    for y in 0..new_height {
        for x in 0..new_width {
            // Colors count as much as they can be seen.
            let (mut colors, mut alphas) = ([0; 3], 0);
            for (row, down) in down.iter().enumerate() {
                for (column, across) in across.iter().enumerate() {
                    let at = ((2 * y + row) * width + 2 * x + column) * 4;
                    let alpha = u32::from(bytes[at + 3]) * down * across;
                    alphas += alpha;
                    for (color, byte) in colors.iter_mut().zip(&bytes[at..]) {
                        *color += u32::from(*byte) * alpha;
                    }
                }
            }
            let color = |sum: u32| ((sum + alphas / 2) / alphas.max(1)) as u8;
            halved.extend(colors.map(color));
            halved.push(((alphas + all / 2) / all) as u8);
        }
    }
    let halved = RgbaImage::from_raw(new_width as u32, new_height as u32, halved)?;
    Some(RenderImage::new(vec![Frame::new(halved)]))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use gpui::{SvgRenderer, size};

    use super::*;

    fn read(bytes: &[u8]) -> Picture {
        Picture::read(bytes.to_vec(), &SvgRenderer::new(Arc::new(())))
    }

    fn bitmap(bytes: &[u8]) -> Arc<Bitmap> {
        match read(bytes) {
            Picture::Ready(bitmap) => bitmap,
            other => panic!("it is {other:?}"),
        }
    }

    fn painted(bitmap: &Bitmap, width: i32, height: i32) -> (i32, i32) {
        let at = bitmap.at(size(DevicePixels(width), DevicePixels(height)));
        (at.size(0).width.0, at.size(0).height.0)
    }

    #[test]
    fn a_photo_is_painted_from_the_size_that_fits_best() {
        let photo = bitmap(include_bytes!("../../tests/pictures/photo.jpg"));
        assert_eq!(painted(&photo, 1600, 1200), (1600, 1200));
        assert_eq!(painted(&photo, 3200, 2400), (1600, 1200));
        assert_eq!(painted(&photo, 1200, 900), (1600, 1200));
        assert_eq!(painted(&photo, 900, 675), (800, 600));
        assert_eq!(painted(&photo, 56, 42), (50, 37));
        assert_eq!(painted(&photo, 1, 1), (1, 1));
    }

    #[test]
    fn a_drawing_is_drawn_at_each_size() {
        let badge = bitmap(include_bytes!("../../tests/pictures/badge.svg"));
        assert_eq!(badge.aspect(), 4.5);
        assert_eq!(painted(&badge, 189, 42), (189, 42));
        assert_eq!(painted(&badge, 1608, 357), (1608, 357));
    }

    #[test]
    fn half_a_picture_has_its_mean_colors() {
        let of = |width, height, pixels: &[[u8; 4]]| {
            let image = RgbaImage::from_raw(width, height, pixels.concat()).unwrap();
            half(&RenderImage::new(vec![Frame::new(image)]))
                .map(|half| half.as_bytes(0).unwrap().to_vec())
        };
        // What can't be seen does not color the rest.
        let (red, green, none) = ([200, 0, 0, 255], [0, 100, 0, 255], [0, 0, 255, 0]);
        assert_eq!(of(2, 1, &[red, green]).unwrap(), [100, 50, 0, 255]);
        assert_eq!(of(2, 1, &[red, none]).unwrap(), [200, 0, 0, 128]);
        // The pixel in the middle counts twice.
        assert_eq!(of(3, 1, &[red, green, red]).unwrap(), [100, 50, 0, 255]);
        assert_eq!(of(1, 1, &[red]), None);
    }

    #[test]
    fn a_moving_picture_starts_again_after_its_last_frame() {
        let moving = bitmap(include_bytes!("../../tests/pictures/moving.gif"));
        let millis = Duration::from_millis;
        assert_eq!(moving.frame(millis(0)), Some((0, millis(200))));
        assert_eq!(moving.frame(millis(210)), Some((1, millis(40))));
        assert_eq!(moving.frame(millis(250)), Some((0, millis(200))));
        let still = bitmap(include_bytes!("../../tests/pictures/icon.svg"));
        assert_eq!(still.frame(millis(0)), None);
    }

    #[test]
    fn what_is_no_picture_is_unavailable() {
        for bytes in [
            &b"text"[..],
            b"",
            b"\x89PNG\r\n\x1a\nbroken",
            b"<svg",
            b"%PDF-1.7",
            b"\xff\xfe",
        ] {
            assert!(matches!(read(bytes), Picture::Unavailable), "{bytes:?}");
        }
    }
}
