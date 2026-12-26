//! Draws Mermaid diagrams in a program of its own, so that the app for browsers starts without it.
//! The page of the app loads it for the first diagram.
#![cfg(target_family = "wasm")]

use std::cell::RefCell;

use js_sys::{Array, Float64Array, Function, Reflect};
use paseo_mermaid::{Font, Letters, Look, NoDiagram, Reach};
use wasm_bindgen::prelude::*;

thread_local! {
    /// The app's answers about its letters. They cannot leave their thread, so they do not go along.
    static ANSWERS: RefCell<Answers> = RefCell::default();
}

#[derive(Default)]
struct Answers {
    width: Function,
    reach: Function,
}

/// The diagram as SVG, or why there is none.
///
/// Only the app has the fonts. `width` gets a text, and the family, size and weight of its font.
/// `reach` gets only the font, and gives how far its letters go above and below their line.
#[wasm_bindgen]
pub fn draw(
    source: &str,
    look: &JsValue,
    width: Function,
    reach: Function,
) -> Result<String, String> {
    ANSWERS.set(Answers { width, reach });
    let NamedLook(look) = look.into();
    paseo_mermaid::draw(source, look, AppLetters).map_err(|NoDiagram(why)| why)
}

struct NamedLook(Look);

impl From<&JsValue> for NamedLook {
    fn from(look: &JsValue) -> Self {
        let field = |name: &str| Reflect::get(look, &name.into()).unwrap_or_default();
        Self(Look {
            is_dark: field("isDark").is_truthy(),
            page_width: field("pageWidth").as_f64().unwrap_or_default(),
            thins_dates: field("thinsDates").is_truthy(),
        })
    }
}

struct AppLetters;

impl Letters for AppLetters {
    fn width(&self, text: &str, font: Font) -> f64 {
        let asked = Array::of4(
            &text.into(),
            &font.family.into(),
            &font.size.into(),
            &font.weight.into(),
        );
        let wide = ANSWERS.with_borrow(|to| to.width.apply(&JsValue::NULL, &asked));
        wide.ok().and_then(|wide| wide.as_f64()).unwrap_or_default()
    }

    fn reach(&self, font: Font) -> Reach {
        let asked = Array::of3(&font.family.into(), &font.size.into(), &font.weight.into());
        let reach = ANSWERS.with_borrow(|to| to.reach.apply(&JsValue::NULL, &asked));
        let reach = reach.map(|reach| Float64Array::new(&reach).to_vec());
        match reach.as_deref() {
            Ok(&[above, below]) => Reach { above, below },
            _ => Reach {
                above: font.size,
                below: 0.,
            },
        }
    }
}
