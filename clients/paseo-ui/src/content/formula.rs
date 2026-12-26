//! Formulas, laid out as KaTeX does it in the original.

use std::rc::Rc;

use gpui::{GlyphId, Hsla, Pixels, Rgba, SharedString, TextRun, black, px};
use ratex_font::{FontId, katex_ttf_glyph_char};
use ratex_layout::layout_box::{BoxContent, LayoutBox};
use ratex_layout::spacing::{MathClass, atom_spacing};
use ratex_layout::{LayoutOptions, layout, to_display_list};
use ratex_parser::parse_node::AtomFamily;
use ratex_parser::{ParseError, ParseNode, parse};
use ratex_types::{Color, DisplayItem, MathStyle, PathCommand};
use serde_json::{Value, json};
use ttf_parser::{Face, OutlineBuilder};

use super::face::{Fonts, Reach};

/// How much larger letters are in a formula than in the text around it.
const LARGER: f32 = 1.21;
/// Of a line, in letters.
const LINE: f32 = 1.2;
/// Of the lines that cross something out, in letters.
const STROKE: f32 = 0.046;
/// Stands for the color of the text around the formula, because nobody can ask for a color like this.
const INHERITED: Color = Color::new(-1., -1., -1., 1.);
/// Stands for the color that a border inherits. RaTeX would take black.
const BORDER: &str = "#010203";
/// So many commands of a formula may be unknown.
const MOST_UNKNOWN: usize = 50;

/// What a formula says, in rows. Only `\\` starts another one.
#[derive(Debug, Clone, Default)]
pub(crate) struct Formula {
    pub rows: Vec<Vec<Rc<Piece>>>,
    /// The number of an equation, which stands at the right.
    pub tag: Vec<Rc<Piece>>,
}

/// A part of a formula that stays on one line. Sizes are in points.
#[derive(Debug, Clone)]
pub(crate) struct Piece {
    pub width: f32,
    /// Around the line that the letters of the text stand on.
    pub reach: Reach,
    pub marks: Vec<Mark>,
}

/// Something to draw. Places are from the start of the piece and from its base line, down.
#[derive(Debug, Clone)]
pub(crate) struct Mark {
    pub x: f32,
    pub y: f32,
    /// None if it has that of the text.
    pub color: Option<Hsla>,
    pub shape: Shape,
}

#[derive(Debug, Clone)]
pub(crate) enum Shape {
    Letter {
        font: gpui::FontId,
        letter: GlyphId,
        size: Pixels,
    },
    /// Its place is its left end, in the middle.
    Line {
        width: f32,
        thickness: f32,
        is_dashed: bool,
    },
    Fill {
        width: f32,
        height: f32,
    },
    Path(Vec<Step>),
    /// Lines of this thickness.
    Strokes(Vec<Step>, f32),
}

/// A part of an outline. Places are from that of its mark.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Step {
    Move([f32; 2]),
    Line([f32; 2]),
    /// The end comes last.
    Curve([[f32; 2]; 2]),
    Cubic([[f32; 2]; 3]),
    Close,
}

/// Reads and lays out a formula in a text of this size. None if it can't be read.
pub(crate) fn formula(source: &str, is_display: bool, size: f32, fonts: &Fonts) -> Option<Formula> {
    let mut nodes = as_katex(read(source)?);
    let options = LayoutOptions {
        style: if is_display {
            MathStyle::Display
        } else {
            MathStyle::Text
        },
        color: INHERITED,
        ..LayoutOptions::default()
    };
    let setter = Setter {
        fonts,
        size: size * LARGER,
    };
    let tag = nodes
        .iter()
        .position(|node| matches!(node, ParseNode::Tag { .. }));
    let tag = match tag.map(|at| nodes.remove(at)) {
        Some(ParseNode::Tag { tag, .. }) => {
            let options = LayoutOptions {
                style: MathStyle::Text,
                ..options.clone()
            };
            setter.pieces(&tag, &options)
        }
        _ => Vec::new(),
    };
    let rows = nodes.split(|node| matches!(node, ParseNode::Cr { .. }));
    Some(Formula {
        rows: rows.map(|row| setter.pieces(row, &options)).collect(),
        tag,
    })
}

/// KaTeX writes commands that it doesn't know in red and goes on. RaTeX stops there, and knows more of them.
fn read(source: &str) -> Option<Vec<ParseNode>> {
    let mut source = source.to_owned();
    for name in ["ce", "pu"] {
        source = source.replace(&format!("\\{name}{{"), &format!("{}{{", red(name)));
    }
    for _ in 0..MOST_UNKNOWN {
        match parse(&source) {
            Ok(nodes) => return Some(nodes),
            Err(error) => source = without_unknown(&source, &error)?,
        }
    }
    None
}

fn without_unknown(source: &str, error: &ParseError) -> Option<String> {
    let command = error.message.strip_prefix("Undefined control sequence: ")?;
    let name = command.strip_prefix('\\')?;
    let is_word = name.chars().all(|letter| letter.is_ascii_alphabetic());
    let is_it = |rest: &str| {
        let goes_on = rest.starts_with(|letter: char| letter.is_ascii_alphabetic());
        !(is_word && goes_on)
    };
    let (at, _) = source
        .match_indices(command)
        .find(|(at, _)| is_it(&source[at + command.len()..]))?;
    let red = red(name);
    Some(format!(
        "{}{red}{}",
        &source[..at],
        &source[at + command.len()..]
    ))
}

/// Changes what RaTeX does in another way than KaTeX.
fn as_katex(nodes: Vec<ParseNode>) -> Vec<ParseNode> {
    let changed = serde_json::to_value(&nodes).ok().and_then(|mut value| {
        change(&mut value, BORDER);
        serde_json::from_value(value).ok()
    });
    changed.unwrap_or(nodes)
}

/// `color` is what a border inherits.
fn change(value: &mut Value, color: &str) {
    match value {
        Value::Array(nodes) => {
            nodes.iter_mut().for_each(|node| change(node, color));
            // KaTeX writes signs like these at once, without the space between them.
            let is_sign = |node: &Value| {
                let is_integral = node["name"]
                    .as_str()
                    .is_some_and(|name| name.ends_with("int"));
                node["type"] == "op" && node["symbol"] == true && !is_integral
            };
            for at in (1..nodes.len()).rev() {
                if is_sign(&nodes[at]) && is_sign(&nodes[at - 1]) {
                    let space = json!({ "number": -4., "unit": "mu" });
                    let kern = json!({ "type": "kern", "mode": "math", "dimension": space });
                    nodes.insert(at, kern);
                }
            }
        }
        Value::Object(parts) => {
            let given = parts.get("color").and_then(Value::as_str);
            let color = given.map_or_else(|| color.to_owned(), str::to_owned);
            for part in parts.values_mut() {
                change(part, &color);
            }
            if let (Some(number), Some(unit)) = (
                parts.get("number").and_then(Value::as_f64),
                parts.get("unit").and_then(Value::as_str),
            ) {
                let number = number.min(most(unit));
                parts.insert("number".to_owned(), number.into());
                return;
            }
            change_node(value, color);
        }
        _ => {}
    }
}

/// The original makes nothing larger than twenty letters.
fn most(unit: &str) -> f64 {
    let of_a_letter = match unit {
        "ex" => 2.3,
        "mu" => 18.,
        "pt" | "bp" => 10.,
        "pc" | "cc" => 0.8,
        "mm" => 3.5,
        "cm" => 0.35,
        "in" => 0.14,
        "sp" => 655_360.,
        _ => 1.,
    };
    20. * of_a_letter
}

fn change_node(node: &mut Value, color: String) {
    let is = |part: &Value, kind: &str| part["type"] == kind;
    let is_none = |delimiter: &Value| delimiter == "." || delimiter == "";
    match node["type"].as_str().unwrap_or_default() {
        // It has no space around it.
        "genfrac" => *node = classed("mord", vec![node.take()]),
        "horizBrace" => *node = classed("minner", vec![node.take()]),
        "supsub" if is(&node["base"]["body"][0], "horizBrace") => {
            node["base"] = node["base"]["body"][0].take();
            *node = classed("minner", vec![node.take()]);
        }
        // Its border takes no space beside it.
        "enclose" if node["label"] == "\\fbox" => {
            node["borderColor"] = color.into();
            *node = classed("mord", vec![kern(-0.04), node.take(), kern(-0.04)]);
        }
        // A parenthesis that isn't there has some.
        "leftright" if is_none(&node["left"]) || is_none(&node["right"]) => {
            let width = |delimiter: &Value| if is_none(delimiter) { 0.12 } else { 0. };
            let (left, right) = (width(&node["left"]), width(&node["right"]));
            *node = classed("minner", vec![kern(left), node.take(), kern(right)]);
        }
        // The number of a root is nearer to it. It's half as large, and so is this space.
        "sqrt" if node.get("index").is_some() => {
            let index = node["index"].take();
            node["index"] = classed("mord", vec![index, kern(-0.6556)]);
        }
        // These aren't allowed in the original.
        "href" => *node = refused("href"),
        "html" => *node = refused("htmlClass"),
        _ => {}
    }
}

/// What stands for a command that KaTeX doesn't take.
fn red(name: &str) -> String {
    format!("{{\\color{{#cc0000}}\\text{{\\textbackslash {name}}}}}")
}

fn refused(name: &str) -> Value {
    let node = parse(&red(name)).unwrap_or_default();
    classed("mord", node.iter().map(|node| json!(node)).collect())
}

fn classed(class: &str, body: Vec<Value>) -> Value {
    json!({ "type": "mclass", "mode": "math", "mclass": class, "body": body, "isCharacterBox": false })
}

fn kern(width: f64) -> Value {
    let width = json!({ "number": width, "unit": "em" });
    json!({ "type": "kern", "mode": "math", "dimension": width })
}

struct Setter<'a> {
    fonts: &'a Fonts<'a>,
    /// Of the letters.
    size: f32,
}

impl Setter<'_> {
    fn pieces(&self, nodes: &[ParseNode], options: &LayoutOptions) -> Vec<Rc<Piece>> {
        let whole = layout(nodes, options);
        let pieces = split(nodes, whole);
        pieces
            .iter()
            .map(|piece| self.piece(piece).into())
            .collect()
    }

    fn piece(&self, content: &LayoutBox) -> Piece {
        let list = to_display_list(content);
        let marks = list.items.iter();
        let marks = marks
            .filter_map(|item| self.mark(item, list.height))
            .collect();
        let mut reach = self.reach(FontId::MainRegular, 1.);
        letters(content, 1., &mut |font, scale| {
            reach = reach.max(self.reach(font, scale));
        });
        Piece {
            width: self.points(content.width),
            reach: reach.max(Reach {
                above: self.points(content.height),
                below: self.points(content.depth),
            }),
            marks,
        }
    }

    fn points(&self, letters: f64) -> f32 {
        letters as f32 * self.size
    }

    /// How far a line reaches whose letters are of a font.
    fn reach(&self, font: FontId, scale: f64) -> Reach {
        let size = self.points(scale);
        let reach = file(font).and_then(|file| {
            let face = Face::parse(file.data, 0).ok()?;
            let part = |units: i16| f32::from(units.abs()) / f32::from(face.units_per_em()) * size;
            Some(
                self.fonts
                    .rounded(part(face.ascender()), part(face.descender())),
            )
        });
        let reach = reach.unwrap_or(Reach {
            above: 0.,
            below: 0.,
        });
        reach.in_line(size * LINE, self.fonts.scale)
    }

    fn mark(&self, item: &DisplayItem, base: f64) -> Option<Mark> {
        let place = |x: f64, y: f64, color: &Color, shape| Mark {
            x: self.points(x),
            y: self.points(y - base),
            color: (*color != INHERITED && Color::from_hex(BORDER) != Some(*color)).then(|| {
                let Color { r, g, b, a } = *color;
                Rgba { r, g, b, a }.into()
            }),
            shape,
        };
        Some(match item {
            DisplayItem::GlyphPath {
                x,
                y,
                scale,
                font,
                char_code,
                color,
            } => {
                let font = FontId::parse(font)?;
                let letter = katex_ttf_glyph_char(font, *char_code);
                let shape = self.letter(font, letter, self.points(*scale))?;
                place(*x, *y, color, shape)
            }
            DisplayItem::Line {
                x,
                y,
                width,
                thickness,
                color,
                dashed,
            } => {
                let shape = Shape::Line {
                    width: self.points(*width),
                    thickness: self.points(*thickness),
                    is_dashed: *dashed,
                };
                place(*x, *y, color, shape)
            }
            DisplayItem::Rect {
                x,
                y,
                width,
                height,
                color,
            } => {
                let shape = Shape::Fill {
                    width: self.points(*width),
                    height: self.points(*height),
                };
                place(*x, *y, color, shape)
            }
            DisplayItem::Path {
                x,
                y,
                commands,
                fill,
                color,
            } => {
                let to = |x: f64, y: f64| [self.points(x), self.points(y)];
                let steps = commands.iter().map(|command| match *command {
                    PathCommand::MoveTo { x, y } => Step::Move(to(x, y)),
                    PathCommand::LineTo { x, y } => Step::Line(to(x, y)),
                    PathCommand::QuadTo { x1, y1, x, y } => Step::Curve([to(x1, y1), to(x, y)]),
                    PathCommand::CubicTo {
                        x1,
                        y1,
                        x2,
                        y2,
                        x,
                        y,
                    } => Step::Cubic([to(x1, y1), to(x2, y2), to(x, y)]),
                    PathCommand::Close => Step::Close,
                });
                let steps = steps.collect();
                let shape = if *fill {
                    Shape::Path(steps)
                } else {
                    Shape::Strokes(steps, STROKE * self.size)
                };
                place(*x, *y, color, shape)
            }
        })
    }

    fn letter(&self, id: FontId, letter: char, size: f32) -> Option<Shape> {
        let Some(file) = file(id) else {
            return self.foreign(letter, size);
        };
        let face = Face::parse(file.data, 0).ok()?;
        let letter = face.glyph_index(letter)?;
        if file.is_outlined {
            return outline(&face, letter, size);
        }
        let font = gpui::font(SharedString::new_static(file.family));
        Some(Shape::Letter {
            font: self.fonts.system.resolve_font(&font),
            letter: GlyphId(letter.0.into()),
            size: px(size),
        })
    }

    /// Letters of other scripts come from the fonts of the text.
    fn foreign(&self, letter: char, size: f32) -> Option<Shape> {
        let text = SharedString::from(letter.to_string());
        let run = TextRun {
            len: text.len(),
            font: gpui::font(self.fonts.ui.clone()),
            color: black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = self.fonts.system.layout_line(text, px(size), &[run], None);
        let run = line.runs.first()?;
        Some(Shape::Letter {
            font: run.font_id,
            letter: run.glyphs.first()?.id,
            size: px(size),
        })
    }
}

/// Finds the letters that make their line higher, with their size. Those that KaTeX puts above or below others don't.
fn letters(content: &LayoutBox, scale: f64, found: &mut dyn FnMut(FontId, f64)) {
    match &content.content {
        BoxContent::HBox(children) => {
            for child in children {
                letters(child, scale, found);
            }
        }
        BoxContent::Glyph { font_id, .. } => found(*font_id, scale),
        BoxContent::GlyphRun { glyphs } => {
            for glyph in glyphs {
                found(glyph.font_id, scale);
            }
        }
        BoxContent::SupSub { base, .. } => letters(base, scale, found),
        BoxContent::LeftRight { left, right, inner } => {
            for part in [left, inner, right] {
                letters(part, scale, found);
            }
        }
        BoxContent::Scaled { body, child_scale } => {
            letters(body, scale * child_scale, found);
        }
        // Large signs are moved to the middle afterwards.
        BoxContent::RaiseBox { body, .. } => letters(body, scale, &mut |font, scale| {
            if font.as_str().starts_with("Size") {
                found(font, scale);
            }
        }),
        _ => {}
    }
}

/// Splits what was laid out after its operators and relations, where KaTeX lets a line end.
fn split(nodes: &[ParseNode], whole: LayoutBox) -> Vec<LayoutBox> {
    let LayoutBox {
        content: BoxContent::HBox(children),
        ..
    } = whole
    else {
        return vec![whole];
    };
    let classes = classes(nodes);
    let mut children = children.into_iter().peekable();
    let mut pieces = Vec::new();
    let mut piece = Vec::new();
    let mut last = None;
    let mut may_end = false;
    for (node, class) in nodes.iter().zip(classes) {
        if let Some((left, right)) = last.zip(class)
            && !matches!(node, ParseNode::Middle { .. })
            && atom_spacing(left, right, false) > 0.
            && children.peek().is_some_and(is_space)
        {
            piece.extend(children.next());
        }
        // Spaces belong to what is before them.
        let is_space = matches!(node, ParseNode::SpacingNode { .. } | ParseNode::Kern { .. });
        if may_end && !is_space {
            pieces.push(hbox(std::mem::take(&mut piece)));
            may_end = false;
        }
        piece.extend(children.next());
        may_end |= matches!(class, Some(MathClass::Bin | MathClass::Rel));
        // One of these keeps together what is around it.
        if matches!(node, ParseNode::SpacingNode { text, .. } if text == "~" || text == "\\nobreakspace")
        {
            may_end = false;
        }
        last = class.or(last);
    }
    piece.extend(children);
    pieces.push(hbox(piece));
    pieces
}

fn is_space(content: &LayoutBox) -> bool {
    matches!(content.content, BoxContent::Kern)
}

fn hbox(children: Vec<LayoutBox>) -> LayoutBox {
    ratex_layout::hbox::make_hbox(children)
}

/// What each part of a formula is for the space around it. An operator with nothing beside it that it could connect is
/// none.
fn classes(nodes: &[ParseNode]) -> Vec<Option<MathClass>> {
    use MathClass::{Bin, Close, Op, Open, Punct, Rel};
    let mut classes: Vec<_> = nodes.iter().map(class).collect();
    let given = classes.clone();
    for at in 0..classes.len() {
        let before = at.checked_sub(1).and_then(|at| given[at]);
        let after = given.get(at + 1).copied().flatten();
        let connects = !matches!(before, None | Some(Bin | Open | Rel | Op | Punct))
            && !matches!(after, None | Some(Rel | Close | Punct));
        if given[at] == Some(Bin) && !connects {
            classes[at] = Some(MathClass::Ord);
        }
    }
    classes
}

fn class(node: &ParseNode) -> Option<MathClass> {
    let named = |name: &str| match name {
        "mop" => MathClass::Op,
        "mbin" => MathClass::Bin,
        "mrel" => MathClass::Rel,
        "mopen" => MathClass::Open,
        "mclose" => MathClass::Close,
        "mpunct" => MathClass::Punct,
        "minner" => MathClass::Inner,
        _ => MathClass::Ord,
    };
    let is_there = |delimiter: &Option<String>| {
        delimiter
            .as_ref()
            .is_some_and(|delimiter| !delimiter.is_empty() && delimiter != ".")
    };
    Some(match node {
        ParseNode::Atom { family, .. } => match family {
            AtomFamily::Bin => MathClass::Bin,
            AtomFamily::Close => MathClass::Close,
            AtomFamily::Inner => MathClass::Inner,
            AtomFamily::Open => MathClass::Open,
            AtomFamily::Punct => MathClass::Punct,
            AtomFamily::Rel => MathClass::Rel,
        },
        ParseNode::OpToken { .. } | ParseNode::Op { .. } | ParseNode::OperatorName { .. } => {
            MathClass::Op
        }
        ParseNode::GenFrac {
            left_delim,
            right_delim,
            ..
        } if !is_there(left_delim) && !is_there(right_delim) => MathClass::Inner,
        ParseNode::LeftRight { .. } => MathClass::Inner,
        ParseNode::XArrow { .. } | ParseNode::CdArrow { .. } => MathClass::Rel,
        ParseNode::MClass { mclass, .. } | ParseNode::DelimSizing { mclass, .. } => named(mclass),
        ParseNode::SupSub { base, .. } => return class(base.as_deref()?),
        ParseNode::HtmlMathMl { html: body, .. } | ParseNode::Html { body, .. } => {
            return body.iter().find_map(class);
        }
        ParseNode::SpacingNode { .. } | ParseNode::Kern { .. } | ParseNode::Lap { .. } => {
            return None;
        }
        _ => MathClass::Ord,
    })
}

/// A font of KaTeX.
struct File {
    /// Every file has its own, because they don't say which of them are bold or italic.
    family: &'static str,
    data: &'static [u8],
    /// GPUI doesn't take fonts without an "m". The letters of these are drawn by their outlines.
    is_outlined: bool,
}

fn file(id: FontId) -> Option<File> {
    macro_rules! file {
        ($name:literal, $is_outlined:literal) => {
            File {
                family: concat!("KaTeX_", $name),
                data: include_bytes!(concat!("../../assets/fonts/katex/KaTeX_", $name, ".ttf")),
                is_outlined: $is_outlined,
            }
        };
    }
    macro_rules! font {
        ($name:literal) => {
            file!($name, false)
        };
    }
    macro_rules! outlined {
        ($name:literal) => {
            file!($name, true)
        };
    }
    Some(match id {
        FontId::AmsRegular => outlined!("AMS-Regular"),
        FontId::CaligraphicRegular => outlined!("Caligraphic-Regular"),
        FontId::FrakturRegular => font!("Fraktur-Regular"),
        FontId::FrakturBold => font!("Fraktur-Bold"),
        FontId::MainBold => font!("Main-Bold"),
        FontId::MainBoldItalic => font!("Main-BoldItalic"),
        FontId::MainItalic => font!("Main-Italic"),
        FontId::MainRegular => font!("Main-Regular"),
        FontId::MathBoldItalic => font!("Math-BoldItalic"),
        FontId::MathItalic => font!("Math-Italic"),
        FontId::SansSerifBold => font!("SansSerif-Bold"),
        FontId::SansSerifItalic => font!("SansSerif-Italic"),
        FontId::SansSerifRegular => font!("SansSerif-Regular"),
        FontId::ScriptRegular => outlined!("Script-Regular"),
        FontId::Size1Regular => outlined!("Size1-Regular"),
        FontId::Size2Regular => outlined!("Size2-Regular"),
        FontId::Size3Regular => outlined!("Size3-Regular"),
        FontId::Size4Regular => outlined!("Size4-Regular"),
        FontId::TypewriterRegular => font!("Typewriter-Regular"),
        FontId::CjkRegular | FontId::CjkFallback | FontId::EmojiFallback => return None,
    })
}

/// The fonts that GPUI draws, for it to load.
pub(crate) fn files() -> impl Iterator<Item = Vec<u8>> {
    let ids = [
        FontId::FrakturRegular,
        FontId::FrakturBold,
        FontId::MainBold,
        FontId::MainBoldItalic,
        FontId::MainItalic,
        FontId::MainRegular,
        FontId::MathBoldItalic,
        FontId::MathItalic,
        FontId::SansSerifBold,
        FontId::SansSerifItalic,
        FontId::SansSerifRegular,
        FontId::TypewriterRegular,
    ];
    ids.into_iter()
        .filter_map(|id| Some(with_own_family(file(id)?.data)))
}

/// Gives a font the family that its full name is, such as `KaTeX_Main-Italic`.
fn with_own_family(data: &[u8]) -> Vec<u8> {
    const FAMILY: u16 = 1;
    const FULL_NAME: u16 = 4;
    let mut data = data.to_vec();
    let number = |data: &[u8], at: usize| u16::from_be_bytes([data[at], data[at + 1]]);
    let tables = usize::from(number(&data, 4));
    let table = (0..tables)
        .map(|table| 12 + table * 16)
        .find(|at| data[*at..].starts_with(b"name"));
    let Some(table) = table else {
        return data;
    };
    let names =
        usize::from(number(&data, table + 8)) << 16 | usize::from(number(&data, table + 10));
    let count = usize::from(number(&data, names + 2));
    let find = |id: u16| {
        (0..count)
            .map(|record| names + 6 + record * 12)
            .find(|at| number(&data, at + 6) == id)
    };
    // The last four bytes of a record say where its text is.
    if let Some((family, name)) = find(FAMILY).zip(find(FULL_NAME)) {
        data.copy_within(name + 8..name + 12, family + 8);
    }
    data
}

fn outline(face: &Face, letter: ttf_parser::GlyphId, size: f32) -> Option<Shape> {
    let mut outline = Outline {
        scale: size / f32::from(face.units_per_em()),
        steps: Vec::new(),
    };
    face.outline_glyph(letter, &mut outline)?;
    Some(Shape::Path(outline.steps))
}

struct Outline {
    scale: f32,
    steps: Vec<Step>,
}

impl Outline {
    /// In a font, up is positive.
    fn to(&self, x: f32, y: f32) -> [f32; 2] {
        [x * self.scale, -y * self.scale]
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Move(self.to(x, y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Line(self.to(x, y)));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let curve = [self.to(x1, y1), self.to(x, y)];
        self.steps.push(Step::Curve(curve));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let curve = [self.to(x1, y1), self.to(x2, y2), self.to(x, y)];
        self.steps.push(Step::Cubic(curve));
    }

    fn close(&mut self) {
        self.steps.push(Step::Close);
    }
}
