//! React Native's styles in GPUI's terms.
//!
//! The defaults are those of React Native for the web, because Paseo's desktop app uses it.

use gpui::{
    AbsoluteLength, AlignContent, AlignItems, DefiniteLength, Display, FlexDirection, FlexWrap,
    FontStyle, FontWeight, Hsla, Length, Overflow, Pixels, Position, Rgba, SharedString,
    StyleRefinement, TextAlign, auto, px, relative,
};
use serde_json::{Map, Value};

#[derive(Debug, Default)]
pub struct NodeStyle {
    pub layout: StyleRefinement,
    pub words: WordStyle,
    /// Of single borders. GPUI has one color for all four.
    pub border_colors: gpui::EdgesRefinement<Hsla>,
    /// A field shows no ring around it when it has the focus.
    pub has_no_ring: bool,
}

/// How letters are changed before they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Letters {
    AsWritten,
    Upper,
    Lower,
    /// The first of each word is large.
    Capital,
}

impl Letters {
    pub fn change(self, words: &str) -> String {
        match self {
            Self::AsWritten => words.into(),
            Self::Upper => words.to_uppercase(),
            Self::Lower => words.to_lowercase(),
            Self::Capital => {
                let mut starts = true;
                let change = |letter: char| {
                    let is_first = std::mem::replace(&mut starts, letter.is_whitespace());
                    let large = is_first.then(|| letter.to_uppercase());
                    let same = (!is_first).then_some(letter);
                    large.into_iter().flatten().chain(same)
                };
                words.chars().flat_map(change).collect()
            }
        }
    }
}

/// How text looks. A text inside another one takes over what it does not set itself.
#[derive(Debug, Default, Clone)]
pub struct WordStyle {
    pub color: Option<Hsla>,
    pub background: Option<Hsla>,
    pub size: Option<Pixels>,
    pub line_height: Option<Pixels>,
    pub weight: Option<FontWeight>,
    pub style: Option<FontStyle>,
    pub family: Option<SharedString>,
    pub align: Option<TextAlign>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub letters: Option<Letters>,
}

impl WordStyle {
    pub fn over(&self, outer: &Self) -> Self {
        Self {
            color: self.color.or(outer.color),
            background: self.background.or(outer.background),
            size: self.size.or(outer.size),
            line_height: self.line_height.or(outer.line_height),
            weight: self.weight.or(outer.weight),
            style: self.style.or(outer.style),
            family: self.family.clone().or_else(|| outer.family.clone()),
            align: self.align.or(outer.align),
            underline: self.underline.or(outer.underline),
            strike: self.strike.or(outer.strike),
            letters: self.letters.or(outer.letters),
        }
    }
}

impl NodeStyle {
    pub fn new(is_text: bool) -> Self {
        let mut layout = StyleRefinement::default();
        layout.flex_shrink = Some(0.);
        layout.position = Some(Position::Relative);
        if is_text {
            layout.display = Some(Display::Block);
        } else {
            layout.display = Some(Display::Flex);
            layout.flex_direction = Some(FlexDirection::Column);
            layout.align_items = Some(AlignItems::Stretch);
            layout.min_size.width = Some(px(0.).into());
            layout.min_size.height = Some(px(0.).into());
        }
        Self {
            layout,
            ..Self::default()
        }
    }
}

/// In this order, so that `paddingTop` wins over `paddingVertical`, and that over `padding`, wherever they are written.
const GENERAL_FIRST: [&str; 27] = [
    "flex",
    "gap",
    "inset",
    "margin",
    "padding",
    "borderWidth",
    "borderRadius",
    "overflow",
    "marginVertical",
    "marginHorizontal",
    "marginBlock",
    "marginInline",
    "paddingVertical",
    "paddingHorizontal",
    "paddingBlock",
    "paddingInline",
    "flexGrow",
    "flexShrink",
    "flexBasis",
    "rowGap",
    "columnGap",
    "top",
    "right",
    "bottom",
    "left",
    "start",
    "end",
];

/// `unsupported` hears the name of each style that is left out.
pub fn read(from: &Map<String, Value>, to: &mut NodeStyle, unsupported: &mut dyn FnMut(String)) {
    let general = GENERAL_FIRST
        .iter()
        .filter_map(|name| from.get_key_value(*name));
    let others = from
        .iter()
        .filter(|(name, _)| !GENERAL_FIRST.contains(&name.as_str()));
    for (name, value) in general.chain(others) {
        if !value.is_null() && set(name, value, to).is_none() {
            unsupported(format!("style {name}: {value}"));
        }
    }
}

fn set(name: &str, value: &Value, to: &mut NodeStyle) -> Option<()> {
    let NodeStyle {
        layout,
        words,
        border_colors,
        has_no_ring,
    } = to;
    let word = || value.as_str();
    match name {
        "flex" => {
            let flex = number(value)?;
            let (grow, shrink) = if flex < 0. {
                (0., 1.)
            } else {
                (flex, if flex > 0. { 1. } else { 0. })
            };
            layout.flex_grow = Some(grow);
            layout.flex_shrink = Some(shrink);
            layout.flex_basis = Some(if flex > 0. {
                relative(0.).into()
            } else {
                auto()
            });
        }
        "flexGrow" => layout.flex_grow = Some(number(value)?),
        "flexShrink" => layout.flex_shrink = Some(number(value)?),
        "flexBasis" => layout.flex_basis = Some(length(value)?),
        "flexDirection" => {
            layout.flex_direction = Some(match word()? {
                "row" => FlexDirection::Row,
                "row-reverse" => FlexDirection::RowReverse,
                "column" => FlexDirection::Column,
                "column-reverse" => FlexDirection::ColumnReverse,
                _ => return None,
            });
        }
        "flexWrap" => {
            layout.flex_wrap = Some(match word()? {
                "wrap" => FlexWrap::Wrap,
                "nowrap" => FlexWrap::NoWrap,
                "wrap-reverse" => FlexWrap::WrapReverse,
                _ => return None,
            });
        }
        "alignItems" => layout.align_items = Some(align(word()?)?),
        "alignSelf" => {
            layout.align_self = if word()? == "auto" {
                None
            } else {
                Some(align(word()?)?)
            };
        }
        "justifyContent" => layout.justify_content = Some(spread(word()?)?),
        "alignContent" => layout.align_content = Some(spread(word()?)?),
        "display" => {
            layout.display = Some(match word()? {
                "none" => Display::None,
                "flex" => Display::Flex,
                _ => return None,
            });
        }
        "position" => {
            layout.position = Some(match word()? {
                "absolute" => Position::Absolute,
                "relative" | "static" => Position::Relative,
                _ => return None,
            });
        }
        "overflow" => {
            let overflow = match word()? {
                "visible" => Overflow::Visible,
                "hidden" => Overflow::Hidden,
                _ => return None,
            };
            layout.overflow.x = Some(overflow);
            layout.overflow.y = Some(overflow);
        }
        "gap" => {
            layout.gap.width = Some(definite(value)?);
            layout.gap.height = Some(definite(value)?);
        }
        "rowGap" => layout.gap.height = Some(definite(value)?),
        "columnGap" => layout.gap.width = Some(definite(value)?),
        "width" => layout.size.width = Some(length(value)?),
        "height" => layout.size.height = Some(length(value)?),
        "minWidth" => layout.min_size.width = Some(length(value)?),
        "minHeight" => layout.min_size.height = Some(length(value)?),
        "maxWidth" => layout.max_size.width = Some(length(value)?),
        "maxHeight" => layout.max_size.height = Some(length(value)?),
        "aspectRatio" => layout.aspect_ratio = Some(number(value)?),
        "inset" => sides(&mut layout.inset, "", length(value)?)?,
        "top" | "right" | "bottom" | "left" => sides(&mut layout.inset, name, length(value)?)?,
        // Text only runs from left to right here.
        "start" => layout.inset.left = Some(length(value)?),
        "end" => layout.inset.right = Some(length(value)?),
        "opacity" => layout.opacity = Some(number(value)?),
        "backgroundColor" => layout.background = Some(color(value)?.into()),
        "borderColor" => layout.border_color = Some(color(value)?),
        "borderStyle" => {
            layout.border_style = Some(match word()? {
                "solid" => gpui::BorderStyle::Solid,
                "dashed" => gpui::BorderStyle::Dashed,
                _ => return None,
            });
        }
        "color" => words.color = Some(color(value)?),
        "fontSize" => words.size = Some(px(number(value)?)),
        "lineHeight" => words.line_height = Some(px(number(value)?)),
        "fontFamily" => words.family = Some(family(word()?)),
        "textTransform" => {
            words.letters = Some(match word()? {
                "none" => Letters::AsWritten,
                "uppercase" => Letters::Upper,
                "lowercase" => Letters::Lower,
                "capitalize" => Letters::Capital,
                _ => return None,
            });
        }
        // Nothing here can be selected by accident.
        "userSelect" => {}
        "outlineWidth" => *has_no_ring = number(value)? == 0.,
        "outlineStyle" => *has_no_ring = word()? == "none",
        "fontWeight" => {
            words.weight = Some(FontWeight(match value.as_str() {
                Some("normal") => 400.,
                Some("bold") => 700.,
                Some(weight) => weight.parse().ok()?,
                None => number(value)?,
            }));
        }
        "fontStyle" => {
            words.style = Some(match word()? {
                "normal" => FontStyle::Normal,
                "italic" => FontStyle::Italic,
                _ => return None,
            });
        }
        "textAlign" => {
            words.align = Some(match word()? {
                "auto" | "left" | "start" => TextAlign::Left,
                "center" => TextAlign::Center,
                "right" | "end" => TextAlign::Right,
                _ => return None,
            });
        }
        "textDecorationLine" => {
            let lines = word()?;
            words.underline = Some(lines.contains("underline"));
            words.strike = Some(lines.contains("line-through"));
        }
        _ => {
            if let Some(side) = name.strip_prefix("margin") {
                sides(&mut layout.margin, side, length(value)?)?;
            } else if let Some(side) = name.strip_prefix("padding") {
                sides(&mut layout.padding, side, definite(value)?)?;
            } else if let Some(corner) = name
                .strip_prefix("border")
                .and_then(|name| name.strip_suffix("Radius"))
            {
                corners(&mut layout.corner_radii, corner, px(number(value)?).into())?;
            } else if let Some(side) = name
                .strip_prefix("border")
                .and_then(|name| name.strip_suffix("Color"))
            {
                sides(border_colors, side, color(value)?)?;
            } else if let Some(side) = name
                .strip_prefix("border")
                .and_then(|name| name.strip_suffix("Width"))
            {
                sides(&mut layout.border_widths, side, px(number(value)?).into())?;
            } else {
                return None;
            }
        }
    }
    Some(())
}

/// The first of a list. The general names mean here what they mean to a browser.
fn family(names: &str) -> SharedString {
    let first = names.split(',').next().unwrap_or_default().trim();
    let mono = if cfg!(target_os = "macos") {
        "Menlo"
    } else {
        "DejaVu Sans Mono"
    };
    match first.trim_matches(['"', '\'']) {
        "monospace" | "ui-monospace" => mono.into(),
        "System" | "system-ui" | "sans-serif" => ".SystemUIFont".into(),
        name => name.to_owned().into(),
    }
}

fn number(value: &Value) -> Option<f32> {
    value.as_f64().map(|number| number as f32)
}

fn definite(value: &Value) -> Option<DefiniteLength> {
    if let Some(number) = number(value) {
        return Some(px(number).into());
    }
    let text = value.as_str()?;
    match text.strip_suffix('%') {
        Some(share) => Some(relative(share.trim().parse::<f32>().ok()? / 100.)),
        None => Some(px(text.strip_suffix("px")?.parse().ok()?).into()),
    }
}

fn length(value: &Value) -> Option<Length> {
    if value.as_str() == Some("auto") {
        Some(auto())
    } else {
        definite(value).map(Length::Definite)
    }
}

fn align(name: &str) -> Option<AlignItems> {
    Some(match name {
        "flex-start" => AlignItems::FlexStart,
        "flex-end" => AlignItems::FlexEnd,
        "center" => AlignItems::Center,
        "stretch" => AlignItems::Stretch,
        "baseline" => AlignItems::Baseline,
        _ => return None,
    })
}

fn spread(name: &str) -> Option<AlignContent> {
    Some(match name {
        "flex-start" => AlignContent::FlexStart,
        "flex-end" => AlignContent::FlexEnd,
        "center" => AlignContent::Center,
        "stretch" => AlignContent::Stretch,
        "space-between" => AlignContent::SpaceBetween,
        "space-around" => AlignContent::SpaceAround,
        "space-evenly" => AlignContent::SpaceEvenly,
        _ => return None,
    })
}

fn sides<T: Clone + Default + std::fmt::Debug + PartialEq>(
    edges: &mut gpui::EdgesRefinement<T>,
    side: &str,
    value: T,
) -> Option<()> {
    let (top, right, bottom, left) = match side {
        "" => (true, true, true, true),
        "Vertical" | "Block" => (true, false, true, false),
        "Horizontal" | "Inline" => (false, true, false, true),
        "Top" | "top" => (true, false, false, false),
        "Right" | "right" | "End" => (false, true, false, false),
        "Bottom" | "bottom" => (false, false, true, false),
        "Left" | "left" | "Start" => (false, false, false, true),
        _ => return None,
    };
    for (wanted, edge) in [
        (top, &mut edges.top),
        (right, &mut edges.right),
        (bottom, &mut edges.bottom),
        (left, &mut edges.left),
    ] {
        if wanted {
            *edge = Some(value.clone());
        }
    }
    Some(())
}

fn corners(
    to: &mut gpui::CornersRefinement<AbsoluteLength>,
    corner: &str,
    radius: AbsoluteLength,
) -> Option<()> {
    let all = corner.is_empty();
    let mut found = all;
    for (names, at) in [
        (["TopLeft", "TopStart"], &mut to.top_left),
        (["TopRight", "TopEnd"], &mut to.top_right),
        (["BottomRight", "BottomEnd"], &mut to.bottom_right),
        (["BottomLeft", "BottomStart"], &mut to.bottom_left),
    ] {
        if all || names.contains(&corner) {
            *at = Some(radius);
            found = true;
        }
    }
    found.then_some(())
}

pub fn color(value: &Value) -> Option<Hsla> {
    let text = value.as_str()?.trim();
    if text == "transparent" {
        return Some(gpui::transparent_black());
    }
    if text.starts_with('#') {
        return Rgba::try_from(text).ok().map(Hsla::from);
    }
    let named = match text {
        "white" => 0xffffff,
        "black" => 0x000000,
        "red" => 0xff0000,
        _ => {
            let inside = text
                .strip_prefix("rgba(")
                .or_else(|| text.strip_prefix("rgb("))?
                .strip_suffix(')')?;
            let parts: Vec<f32> = inside
                .split([',', ' ', '/'])
                .filter(|part| !part.is_empty())
                .map(|part| part.parse().ok())
                .collect::<Option<_>>()?;
            let (&[r, g, b], a) = (
                parts.get(..3)?.try_into().ok()?,
                parts.get(3).copied().unwrap_or(1.),
            );
            return Some(
                Rgba {
                    r: r / 255.,
                    g: g / 255.,
                    b: b / 255.,
                    a,
                }
                .into(),
            );
        }
    };
    Some(gpui::rgb(named).into())
}
