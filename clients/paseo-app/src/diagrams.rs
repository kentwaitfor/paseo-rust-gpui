//! Draws Mermaid diagrams. Desktops and phones have the program for it in the app, and browsers
//! load it for the first diagram.

use std::borrow::Cow;
use std::sync::{Arc, OnceLock};

use gpui::{App, Font, SvgRenderer, SvgTextFont, TextSystem, font, px};
use paseo_ui::diagrams::draw_with;

pub(crate) fn init(cx: &mut App) {
    draw_with(Mermaid, cx);
}

struct Mermaid;

/// The letters that GPUI draws pictures with.
struct Letters {
    pictures: SvgRenderer,
    texts: Arc<TextSystem>,
}

impl Letters {
    fn new(cx: &App) -> Self {
        Self {
            pictures: cx.svg_renderer(),
            texts: cx.text_system().clone(),
        }
    }

    fn width(&self, text: &str, family: &str, size: f64, weight: &str) -> f64 {
        let font = SvgTextFont {
            family: &own(family),
            size: size as f32,
            weight,
            style: "normal",
        };
        let wide = self.pictures.measure_text_width(text, &font);
        wide.map_or(0., f64::from)
    }

    /// How far they go above and below their line. A browser has whole points for it.
    fn reach(&self, family: &str, size: f64) -> (f64, f64) {
        let id = self.texts.resolve_font(&self.first_of(&own(family)));
        let size = px(size as f32);
        let whole = |length: gpui::Pixels| f64::from(f32::from(length).abs().round());
        (
            whole(self.texts.ascent(id, size)),
            whole(self.texts.descent(id, size)),
        )
    }

    /// The first family that there is, and the interface's if there is none.
    fn first_of(&self, families: &str) -> Font {
        static INSTALLED: OnceLock<Vec<String>> = OnceLock::new();
        let installed = INSTALLED.get_or_init(|| self.texts.all_font_names());
        let found = families.split(',').find_map(|family| {
            let family = family.trim().trim_matches(['"', '\'']);
            let mut installed = installed.iter();
            installed.find(|name| name.eq_ignore_ascii_case(family))
        });
        font(found.map_or_else(paseo_ui::font::family, |name| name.clone().into()))
    }
}

/// Names the fonts of a diagram as this device has them, in an SVG or in a list of families.
///
/// A page in a browser has only its own. On Linux, a browser knows which font is like Arial.
fn own(text: &str) -> Cow<'_, str> {
    let known = if cfg!(target_family = "wasm") {
        "Inter"
    } else if cfg!(target_os = "linux") {
        "verdana,arial,Liberation Sans"
    } else {
        return text.into();
    };
    let named = text
        .replace("verdana, arial", "verdana,arial")
        .replace("verdana,arial", known);
    if !cfg!(target_family = "wasm") {
        return named.into();
    }
    // Dates have no family of their own.
    if named == "sans-serif" {
        return known.into();
    }
    named
        .replace(r#"font-family="sans-serif""#, r#"font-family="Inter""#)
        .into()
}

#[cfg(not(target_family = "wasm"))]
mod native {
    use gpui::{App, AppContext, Task};
    use paseo_mermaid::{Font, Look, Reach, draw};
    use paseo_ui::diagrams::{Draws, Wanted};

    use super::{Letters, Mermaid, own};

    impl paseo_mermaid::Letters for Letters {
        fn width(&self, text: &str, font: Font) -> f64 {
            self.width(text, font.family, font.size, font.weight)
        }

        fn reach(&self, font: Font) -> Reach {
            let (above, below) = self.reach(font.family, font.size);
            Reach { above, below }
        }
    }

    impl Draws for Mermaid {
        fn draw(&self, wanted: Wanted, cx: &App) -> Task<Option<String>> {
            let letters = Letters::new(cx);
            let look = Look {
                is_dark: wanted.is_dark,
                page_width: wanted.page_width.into(),
                thins_dates: wanted.thins_dates,
            };
            // People see the source of what is no diagram, so nobody has to be told why.
            cx.background_spawn(async move {
                let svg = draw(&wanted.source, look, letters).ok()?;
                Some(own(&svg).into_owned())
            })
        }
    }
}

#[cfg(target_family = "wasm")]
mod browser {
    use std::rc::Rc;

    use gpui::{App, Task};
    use js_sys::{Function, Object, Promise, Reflect};
    use paseo_ui::diagrams::{Draws, Wanted};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;

    use super::{Letters, Mermaid, own};

    #[wasm_bindgen]
    extern "C" {
        /// The page has it. It loads the program at the first call.
        #[wasm_bindgen(js_name = paseoDrawDiagram)]
        fn draw_diagram(source: &str, look: &Object, width: &Function, reach: &Function)
        -> Promise;
    }

    impl Draws for Mermaid {
        fn draw(&self, wanted: Wanted, cx: &App) -> Task<Option<String>> {
            let letters = Rc::new(Letters::new(cx));
            cx.spawn(async move |_| {
                let drawn = draw(&wanted, letters).await;
                // It can also fail because the program could not be loaded.
                let drawn = drawn.map_err(|why| web_sys::console::debug_1(&why));
                let svg = drawn.ok()?.as_string()?;
                Some(own(&svg).into_owned())
            })
        }
    }

    async fn draw(wanted: &Wanted, letters: Rc<Letters>) -> Result<JsValue, JsValue> {
        let look = Object::new();
        let page_width = f64::from(wanted.page_width);
        Reflect::set(&look, &"isDark".into(), &wanted.is_dark.into())?;
        Reflect::set(&look, &"pageWidth".into(), &page_width.into())?;
        Reflect::set(&look, &"thinsDates".into(), &wanted.thins_dates.into())?;
        let reaching = letters.clone();
        let width = move |text: String, family: String, size: f64, weight: String| {
            letters.width(&text, &family, size, &weight)
        };
        let reach = move |family: String, size: f64| {
            let (above, below) = reaching.reach(&family, size);
            vec![above, below]
        };
        let width = Closure::<dyn Fn(String, String, f64, String) -> f64>::new(width);
        let reach = Closure::<dyn Fn(String, f64) -> Vec<f64>>::new(reach);
        let drawn = draw_diagram(
            &wanted.source,
            &look,
            width.as_ref().unchecked_ref(),
            reach.as_ref().unchecked_ref(),
        );
        JsFuture::from(drawn).await
    }
}
