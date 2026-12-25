//! Selects and hovers over the Markdown samples as `compare/markdown-actions.ts` does in the original, and saves
//! pictures of it. No window opens.
//!
//!   cargo run -p paseo-ui --features driver --example markdown-actions -- <folder> [light,dark] [sample]

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;
use std::{env, fs};

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, point, px, size};
use paseo_content::markdown::prepare::Options;
use paseo_ui::content::{Choices, Density, Markdown, Place, Selection, selectable};
use paseo_ui::driver::{Step, picture_after};
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};

const WIDTH: f32 = 804.;
/// Around the text.
const EDGE: f32 = 80.;

struct Page {
    selection: Entity<Selection>,
    markdown: Entity<Markdown>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = div().p(px(EDGE)).child(self.markdown.clone());
        let page = div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .font_family("Liberation Sans");
        page.child(selectable(&self.selection, text, cx))
    }
}

/// What the mouse does, with the texts that it goes to.
enum Action {
    SelectAll,
    Select(&'static str, &'static str),
    Hover(&'static str),
    HoverButton(&'static str),
    PressButton(&'static str),
}

const ACTIONS: [(&str, &str, Action); 13] = [
    (
        "text",
        "select",
        Action::Select("parser now", "h a line of its own"),
    ),
    ("text", "select-all", Action::SelectAll),
    ("lists", "select", Action::SelectAll),
    ("tables", "select", Action::SelectAll),
    ("quotes", "select", Action::SelectAll),
    ("code", "select", Action::SelectAll),
    ("links", "hover", Action::Hover("documentation")),
    ("links", "hover-long", Action::Hover("file,")),
    (
        "links",
        "hover-address",
        Action::Hover("https://example.com/a/very"),
    ),
    ("code", "hover", Action::Hover("export")),
    ("code", "hover-button", Action::HoverButton("export")),
    ("code", "copied", Action::PressButton("export")),
    ("quotes", "hover-inner", Action::Hover("one inside")),
];

fn main() {
    let mut arguments = env::args().skip(1);
    let folder: PathBuf = arguments.next().expect("a folder").into();
    let themes = arguments.next().unwrap_or_else(|| "light".to_owned());
    let only = arguments.next();
    fs::create_dir_all(&folder).expect("a folder to write to");
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/markdown");
    for theme in themes.split(',') {
        let preference = ThemeName::ALL
            .into_iter()
            .find(|name| format!("{name:?}").eq_ignore_ascii_case(theme));
        let preference = Preference::Always(preference.expect("the name of a theme"));
        for (sample, name, action) in &ACTIONS {
            if only.as_ref().is_some_and(|only| only != sample) {
                continue;
            }
            let source =
                fs::read_to_string(samples.join(format!("{sample}.md"))).expect("a sample");
            let markdown = || {
                let choices = Choices {
                    ui: "Liberation Sans".into(),
                    mono: "Liberation Mono".into(),
                    syntax: paseo_highlight::Theme::One,
                };
                Markdown::new(
                    &source,
                    Options {
                        workspace: Some("/w"),
                        ..Options::default()
                    },
                    choices,
                    Density::default(),
                )
            };
            // The steps need the places of the texts, which only a window can tell.
            let (mut steps, mut height) = (Vec::new(), 0.);
            let nowhere = folder.join("places.png");
            picture_after(
                &[],
                &nowhere,
                size(px(WIDTH), px(100.)),
                preference,
                |window, cx| {
                    let markdown = markdown();
                    height = markdown.places(WIDTH, window, cx).0;
                    let place = |text| {
                        let place = markdown
                            .place_of(text, WIDTH, window, cx)
                            .expect("a text of the sample");
                        place + point(px(EDGE), px(EDGE))
                    };
                    let corner = |text| point(px(EDGE + WIDTH - 19.), place(text).y);
                    let inside = |text| place(text) + point(px(2.), px(0.));
                    let rest = Step::Wait(Duration::from_millis(700));
                    steps = match action {
                        Action::SelectAll => {
                            let end = point(px(EDGE + WIDTH), px(EDGE + height - 1.));
                            vec![Step::Drag(point(px(EDGE), px(EDGE + 2.)), end)]
                        }
                        Action::Select(from, to) => vec![Step::Drag(place(from), place(to))],
                        Action::Hover(text) => vec![Step::MoveTo(inside(text)), rest],
                        Action::HoverButton(text) => {
                            vec![Step::MoveTo(inside(text)), Step::MoveTo(corner(text)), rest]
                        }
                        Action::PressButton(text) => {
                            vec![
                                Step::MoveTo(inside(text)),
                                Step::Drag(corner(text), corner(text)),
                                rest,
                            ]
                        }
                    };
                    Empty
                },
            );
            fs::remove_file(nowhere).expect("it was written above");
            let file = folder.join(format!("{sample}-{name}-{theme}-port.png"));
            let area = size(px(WIDTH + 2. * EDGE), px(height + 2. * EDGE));
            picture_after(&steps, &file, area, preference, |_, cx| {
                let selection = cx.new(Selection::new);
                let markdown = markdown().known_places(Rc::new(|link, _| {
                    (!link.url.contains("://")).then(|| link.url.clone())
                }));
                Page {
                    markdown: cx.new(|cx| markdown.selected_in(&selection, Place::default(), cx)),
                    selection,
                }
            });
        }
    }
}

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
