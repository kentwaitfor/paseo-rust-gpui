//! What a view of Markdown knows of its text, from its source to where everything is on the page.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::Window;
use paseo_content::diagrams;
use paseo_content::markdown::prepare::{
    Destinations, Growth, Image, ImageState, Options, Parts, Prepared, prepare,
};
use paseo_content::markdown::{Breaks, Kind, Node, parse};

use super::blocks::{self, Blocks, Media};
use super::diagram::Frame;
use super::face::Fonts;
use super::page::{Page, lay};
use super::picture::{Bitmap, Picture, Pictures};
use super::style::Style;

/// What the text was read with.
#[derive(Debug)]
struct Reading {
    workspace: Option<String>,
    commands: Vec<String>,
    sigils: Vec<char>,
    destinations: Destinations,
    hides_svg: bool,
}

impl From<Options<'_>> for Reading {
    fn from(options: Options) -> Self {
        Self {
            workspace: options.workspace.map(str::to_owned),
            commands: options.commands.to_vec(),
            sigils: options.sigils.to_vec(),
            destinations: options.destinations,
            hides_svg: options.hides_svg,
        }
    }
}

impl Reading {
    fn options(&self) -> Options<'_> {
        Options {
            workspace: self.workspace.as_deref(),
            commands: &self.commands,
            sigils: &self.sigils,
            destinations: self.destinations,
            hides_svg: self.hides_svg,
        }
    }
}

/// A part of the text that is read for itself.
struct Part {
    source: String,
    prepared: Prepared,
    /// How many blocks it has.
    blocks: usize,
}

/// A document, and what is known of how to show it.
pub(crate) struct Document {
    source: String,
    growth: Growth,
    reading: Reading,
    splitting: Parts,
    parts: Vec<Part>,
    pictures: Pictures,
    /// The sources of the diagrams in it.
    diagrams: Vec<String>,
    /// For each diagram, `None` if people see its source.
    frames: Vec<Option<Frame>>,
    /// The blocks of all parts.
    node: Node,
    blocks: Option<(Style, f32, Rc<Blocks>)>,
    page: Option<(f32, Rc<Page>)>,
}

impl Document {
    pub fn new(source: &str, options: Options) -> Self {
        let mut document = Self {
            source: source.to_owned(),
            growth: Growth::Complete,
            reading: options.into(),
            splitting: Parts::default(),
            parts: Vec::new(),
            pictures: Pictures::new(),
            diagrams: Vec::new(),
            frames: Vec::new(),
            node: Node::new(Kind::Document),
            blocks: None,
            page: None,
        };
        document.read(false);
        document
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether this would change nothing.
    pub fn is_of(&self, source: &str, growth: Growth, options: Option<Options>) -> bool {
        self.source == source && self.growth == growth && self.is_read_with(options)
    }

    fn is_read_with(&self, options: Option<Options>) -> bool {
        options.is_none_or(|options| self.reading.options() == options)
    }

    /// Reads another text, or the same one with more in it. Then only its end is read. Without options, they stay the
    /// same.
    pub fn set_source(&mut self, source: &str, growth: Growth, options: Option<Options>) {
        let is_same_reading = self.is_read_with(options);
        if let Some(options) = options.filter(|_| !is_same_reading) {
            self.reading = options.into();
        }
        source.clone_into(&mut self.source);
        self.growth = growth;
        self.read(is_same_reading);
    }

    /// Reads the parts that are new or not the same as before.
    fn read(&mut self, is_same_reading: bool) {
        let parts = self.splitting.of(&self.source, self.growth);
        let same = self
            .parts
            .iter()
            .zip(&parts)
            .take_while(|(known, part)| is_same_reading && known.source == **part)
            .count();
        self.parts.truncate(same);
        let blocks = self.parts.iter().map(|part| part.blocks).sum();
        self.node.children.truncate(blocks);
        for part in parts.into_iter().skip(same) {
            let prepared = prepare(&part, self.reading.options());
            let node = read(&prepared, &self.pictures);
            self.parts.push(Part {
                source: part.into_owned(),
                prepared,
                blocks: node.children.len(),
            });
            self.node.children.extend(node.children);
        }
        self.diagrams = diagrams::sources(&self.node);
        self.blocks = None;
        self.page = None;
    }

    pub fn growth(&self) -> Growth {
        self.growth
    }

    pub fn diagrams(&self) -> &[String] {
        &self.diagrams
    }

    /// Whether anything about this is new.
    pub fn set_frames(&mut self, frames: Vec<Option<Frame>>) -> bool {
        if self.frames == frames {
            return false;
        }
        self.frames = frames;
        self.blocks = None;
        self.page = None;
        true
    }

    pub fn images(&self) -> impl Iterator<Item = &Image> {
        self.parts.iter().flat_map(|part| &part.prepared.images)
    }

    pub fn pictures(&self) -> &Pictures {
        &self.pictures
    }

    /// Whether nothing is known yet about a picture.
    pub fn is_waiting_for(&self, source: &str) -> bool {
        matches!(self.pictures.get(source), None | Some(Picture::Pending))
    }

    pub fn set_picture(&mut self, source: String, picture: Picture) {
        self.pictures.insert(source, picture);
        self.node.children.clear();
        for part in &mut self.parts {
            let node = read(&part.prepared, &self.pictures);
            part.blocks = node.children.len();
            self.node.children.extend(node.children);
        }
        self.blocks = None;
        self.page = None;
    }

    /// The picture of a figure, if it is there.
    pub fn bitmap(&self, figure: usize) -> Option<&Arc<Bitmap>> {
        let figure = self.blocks()?.figures.get(figure)?;
        match self.pictures.get(&figure.source)? {
            Picture::Ready(bitmap) => Some(bitmap),
            Picture::Pending | Picture::Unavailable => None,
        }
    }

    /// For how long the pictures in sight stay as they are, if one of them moves.
    pub fn rest(
        &self,
        figures: impl Iterator<Item = usize>,
        elapsed: Duration,
    ) -> Option<Duration> {
        let moving = figures.filter_map(|figure| self.bitmap(figure)?.frame(elapsed));
        moving.map(|(_, rest)| rest).min()
    }

    pub fn node(&self) -> &Node {
        &self.node
    }

    /// What the page consists of that was made last.
    pub fn blocks(&self) -> Option<&Rc<Blocks>> {
        self.blocks.as_ref().map(|(_, _, blocks)| blocks)
    }

    /// One of the quotes, in the order in which they start.
    pub fn quote(&self, number: usize) -> Option<&Node> {
        fn find<'n>(node: &'n Node, left: &mut usize) -> Option<&'n Node> {
            if node.kind == Kind::Quote {
                if *left == 0 {
                    return Some(node);
                }
                *left -= 1;
            }
            node.children.iter().find_map(|child| find(child, left))
        }
        find(&self.node, &mut { number })
    }

    pub fn page(&mut self, style: &Style, width: f32, window: &Window) -> Rc<Page> {
        let scale = window.scale_factor();
        let fonts = Fonts {
            system: window.text_system(),
            ui: &style.choices.ui,
            mono: &style.choices.mono,
            scale,
        };
        let is_current = |(of, at, _): &(Style, f32, Rc<Blocks>)| of == style && *at == scale;
        if !self.blocks.as_ref().is_some_and(is_current) {
            let media = Media {
                pictures: &self.pictures,
                frames: &self.frames,
            };
            let blocks = Rc::new(blocks::read(&self.node, style, &fonts, media));
            self.blocks = Some((style.clone(), scale, blocks));
            self.page = None;
        }
        let (_, _, blocks) = self.blocks.as_ref().expect("they were read above");
        match &self.page {
            Some((of, page)) if *of == width => page.clone(),
            _ => {
                let page = Rc::new(lay(blocks, width, &fonts));
                self.page = Some((width, page.clone()));
                page
            }
        }
    }
}

/// What stands for a picture that is there while its text is read. Its own address may be one that can't be written.
const READY: &str = "paseo-picture:";

fn read(prepared: &Prepared, pictures: &Pictures) -> Node {
    let names: HashMap<&str, String> = prepared
        .images
        .iter()
        .enumerate()
        .map(|(at, image)| (image.source.as_str(), format!("{READY}{at}")))
        .collect();
    let shown = prepared.render(|source| match pictures.get(source) {
        None | Some(Picture::Pending) => ImageState::Pending,
        Some(Picture::Ready(_)) => ImageState::Ready(names.get(source).map(String::as_str)),
        Some(Picture::Unavailable) => ImageState::Unavailable,
    });
    let mut node = parse(&shown, Breaks::Hard);
    name(&mut node, &prepared.images);
    prepared.links.apply(&mut node);
    node
}

/// Gives pictures their own addresses back.
fn name(node: &mut Node, images: &[Image]) {
    if let Kind::Image(target) = &mut node.kind {
        let number = target.url.strip_prefix(READY);
        let image = number.and_then(|number| images.get(number.parse::<usize>().ok()?));
        if let Some(image) = image {
            target.url.clone_from(&image.source);
        }
    }
    for child in &mut node.children {
        name(child, images);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    const OPTIONS: Options = Options {
        workspace: Some("/w"),
        commands: &[],
        sigils: &['#'],
        destinations: Destinations::Workspace,
        hides_svg: false,
    };

    fn empty() -> Document {
        Document::new("", Options::default())
    }

    #[test]
    fn a_text_that_grew_is_like_one_that_was_always_there() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/markdown");
        for file in fs::read_dir(folder).expect("the samples") {
            let file = file.expect("a sample").path();
            // Long enough for several parts.
            let text = fs::read_to_string(&file).expect("a text").repeat(4);
            let mut grown = empty();
            let ends = text.char_indices().map(|(at, _)| at).step_by(61);
            for end in ends.chain([text.len()]) {
                grown.set_source(&text[..end], Growth::Growing, Some(OPTIONS));
                let mut new = empty();
                new.set_source(&text[..end], Growth::Growing, Some(OPTIONS));
                assert_eq!(grown.node, new.node, "{end} of {}", file.display());
            }
            grown.set_source(&text, Growth::Complete, Some(OPTIONS));
            assert_eq!(grown.node, Document::new(&text, OPTIONS).node);
        }
    }

    #[test]
    fn other_options_read_all_of_a_text_again() {
        let mut document = Document::new("See #12 here", Options::default());
        let before = document.node.clone();
        assert!(document.is_of("See #12 here", Growth::Complete, Some(Options::default())));
        assert!(!document.is_of("See #12 here", Growth::Complete, Some(OPTIONS)));
        document.set_source("See #12 here", Growth::Complete, Some(OPTIONS));
        assert_ne!(document.node, before);
    }
}
