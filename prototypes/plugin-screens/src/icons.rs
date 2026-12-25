//! Lucide's icons. They stay on this side, so that a plugin's engine does not have to hold them.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Written by `tools/icons.mjs`.
static ICONS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../js/dist/icons.json")).expect("the tool writes JSON")
});

pub fn has(name: &str) -> bool {
    ICONS.contains_key(name)
}

/// An icon as SVG, with lines of this width.
pub fn svg(name: &str, stroke: f32) -> Option<Vec<u8>> {
    let shapes = ICONS.get(name)?;
    let start = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000""##;
    Some(
        format!(
            r#"{start} stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round">{shapes}</svg>"#
        )
        .into_bytes(),
    )
}
