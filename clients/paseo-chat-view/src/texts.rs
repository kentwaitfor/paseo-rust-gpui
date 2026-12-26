//! The texts of a chat: what agents wrote, code and output. Each is a view that stays while it is out of sight, so that
//! people can select across all of them.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Window};
use paseo_attachments::{Source, There, written_out};
use paseo_attachments_view::Album;
use paseo_client::chat::{Picture as WrittenOut, Time};
use paseo_content::links::{Lead, PicturePlace, Search, picture_place, shown_path};
use paseo_content::markdown::find::Query;
use paseo_content::markdown::prepare::{Growth, Options};
use paseo_content::markdown::reveal::Reveal;
use paseo_ui::content::{
    Bitmap, Choices, Density, Enlarged, Followed, Hovered, Lettering, Listing, Markdown, Match,
    Picture, Place, Plain, Press, Reshaped, Rows, Selection,
};
use paseo_ui::layout::Viewport;

use crate::order::Order;

/// Which text it is of what row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    pub(crate) row: SharedString,
    pub(crate) part: usize,
}

pub(crate) enum TextsEvent {
    /// This row has another height now.
    Resized(SharedString),
    Followed(Followed, Press),
    /// The mouse is over a link, and only the daemon knows where it leads.
    LookUp(Search),
    /// A command in a reply was pressed.
    Command(String),
    Enlarge(Arc<Bitmap>),
}

pub(crate) struct Texts {
    selection: Entity<Selection>,
    order: Order,
    /// When the messages were written.
    times: HashMap<String, Time>,
    /// Where the agent works.
    folder: Option<String>,
    /// Where the files are that the daemon found there, by the ends of their paths that were written.
    found: HashMap<String, String>,
    /// What the agent can be told to do.
    commands: Vec<String>,
    written: HashMap<Key, Written>,
    listed: HashMap<Key, Listed>,
    plain: HashMap<Key, Entity<Plain>>,
    paced: HashMap<Key, Entity<Paced>>,
    album: Entity<Album>,
    /// The pictures that the texts wait for, as they are written there.
    waiting: Vec<(Key, String, Source)>,
}

struct Written {
    view: Entity<Markdown>,
    /// How much of it was there at the last look, while it grows.
    growing: Option<usize>,
    _heard: [Subscription; 5],
}

struct Listed {
    view: Entity<Listing>,
    /// What it was made of. To color code takes a while.
    lines: Lines,
}

/// What to show in a [`Listing`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Lines {
    Text(String),
    Error(String),
    Command {
        command: String,
        output: Option<String>,
    },
    File {
        text: String,
        path: String,
        first_line: Option<i64>,
    },
    Change {
        path: String,
        unified: Option<String>,
        before: String,
        after: String,
    },
}

impl Lines {
    fn rows(&self) -> Rows {
        use paseo_content::changes::{compare, parse};
        use paseo_ui::content::Tone;
        match self {
            Self::Text(text) => Rows::text(&[(text, Tone::Plain)]),
            Self::Error(text) => Rows::text(&[(text, Tone::Error)]),
            Self::Command { command, output } => {
                let mut pieces = vec![("$ ", Tone::Muted), (command.as_str(), Tone::Plain)];
                if let Some(output) = output {
                    pieces.extend([("\n\n", Tone::Plain), (output, Tone::Plain)]);
                }
                Rows::text(&pieces)
            }
            Self::File {
                text,
                path,
                first_line,
            } => Rows::file(text, path, *first_line),
            Self::Change {
                path,
                unified,
                before,
                after,
            } => {
                let lines = match unified {
                    Some(unified) => parse(unified),
                    None => compare(before, after),
                };
                Rows::change(&lines, path)
            }
        }
    }
}

impl EventEmitter<TextsEvent> for Texts {}

fn is_of_web(address: &str) -> bool {
    let scheme = address.split(':').next().unwrap_or_default();
    ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web))
}

fn source_of(place: PicturePlace) -> Option<Source> {
    match place {
        PicturePlace::File { folder, path } => Some(Source::Daemon(There {
            folder: Some(folder),
            path,
        })),
        PicturePlace::Address(address) => match written_out(&address) {
            Some(bytes) => Some(Source::Here(WrittenOut {
                bytes: bytes.into(),
                id: address,
                name: None,
                // What it is shows in the bytes.
                mime: String::new(),
            })),
            None => is_of_web(&address).then_some(Source::Web(address)),
        },
    }
}

impl Texts {
    pub(crate) fn new(album: Entity<Album>, cx: &mut Context<Self>) -> Self {
        cx.observe(&album, |texts, album, cx| {
            texts.look_for_pictures(&album, cx)
        })
        .detach();
        Self {
            selection: cx.new(Selection::new),
            order: Order::default(),
            times: HashMap::new(),
            folder: None,
            found: HashMap::new(),
            commands: Vec::new(),
            written: HashMap::new(),
            listed: HashMap::new(),
            plain: HashMap::new(),
            paced: HashMap::new(),
            album,
            waiting: Vec::new(),
        }
    }

    pub(crate) fn selection(&self) -> &Entity<Selection> {
        &self.selection
    }

    /// Where a message has what somebody looks for. Only what people and agents wrote is searched.
    pub(crate) fn matches(&self, row: &str, query: &Query, cx: &App) -> Vec<Match> {
        let row = SharedString::from(row);
        let place = self.place(&Key { row, part: 0 });
        place.map_or_else(Vec::new, |place| {
            self.selection.read(cx).matches(place, query)
        })
    }

    pub(crate) fn mark(&self, found: Option<Match>, cx: &mut App) {
        self.selection
            .update(cx, |selection, cx| selection.mark(found, cx));
    }

    /// Where a match starts in the window, if it was drawn last.
    pub(crate) fn top_of(&self, found: &Match, cx: &App) -> Option<Pixels> {
        self.selection.read(cx).top_of(found)
    }

    pub(crate) fn set_commands(&mut self, commands: &[String]) {
        if self.commands != commands {
            self.commands = commands.to_vec();
        }
    }

    fn options(&self, has_commands: bool) -> Options<'_> {
        Options {
            workspace: self.folder.as_deref(),
            commands: if has_commands { &self.commands } else { &[] },
            ..Options::default()
        }
    }

    /// Whether a link is one of the commands, and not only a text that looks like it.
    fn is_command(&self, link: &Followed) -> bool {
        let name = link.url.strip_prefix('/');
        let name = name.filter(|_| link.is_code || !link.is_found);
        name.is_some_and(|name| self.commands.iter().any(|command| command == name))
    }

    pub(crate) fn set_folder(&mut self, folder: Option<&str>) {
        if self.folder.as_deref() != folder {
            self.folder = folder.map(String::from);
            self.found.clear();
        }
    }

    pub(crate) fn lead(&self, link: &Followed) -> Lead {
        Lead::of(&link.url, link.origin(), self.folder.as_deref(), None)
    }

    /// The daemon found a file at this path of the folder.
    pub(crate) fn add_found(&mut self, search: &Search, path: String) {
        self.found.insert(search.ending.clone(), path);
    }

    /// Where a link leads, as far as anybody knows.
    fn known_place(&self, link: &Followed) -> Option<String> {
        let folder = self.folder.as_deref();
        let file = match self.lead(link) {
            Lead::File(file) => file,
            Lead::LookFor(search) => search.found(folder?, self.found.get(&search.ending)?),
            Lead::Nowhere | Lead::Outside => return None,
        };
        Some(shown_path(&file, folder))
    }

    /// Takes the rows that there are now, from the first to the last, each of them once.
    pub(crate) fn arrange(&mut self, rows: &[(&str, Option<Time>)]) {
        let times = rows.iter().copied();
        let rows = rows.iter().map(|(id, _)| *id);
        if self.order.is_of(rows.clone()) {
            return;
        }
        let times = times.filter_map(|(id, time)| Some((id.to_owned(), time?)));
        self.times = times.collect();
        let gone = self.order.set(rows.map(String::from).collect());
        let stays = |key: &Key| !gone.iter().any(|row| *row == key.row);
        self.written.retain(|key, _| stays(key));
        self.listed.retain(|key, _| stays(key));
        self.plain.retain(|key, _| stays(key));
        self.paced.retain(|key, _| stays(key));
        self.waiting.retain(|(key, ..)| stays(key));
    }

    fn place(&self, key: &Key) -> Option<Place> {
        let message = self.order.number(&key.row)?;
        let part = key.part;
        Some(Place { message, part })
    }

    fn write(
        &mut self,
        what: Prose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Markdown> {
        let size = window.viewport_size();
        let density = Density {
            is_narrow: Viewport::new(size.width.into(), size.height.into()).is_compact(),
            ..what.density
        };
        let choices = Choices::of(cx);
        let view = match self.written.get(&what.key) {
            Some(written) => written.view.clone(),
            None => self.start(&what, choices.clone(), density, cx),
        };
        let options = self.options(what.has_commands);
        let (shown, missing) = view.update(cx, |view, cx| {
            view.set_look(choices, density, cx);
            view.grow(&what.text, what.growth, options, window, cx);
            let shown = (what.growth == Growth::Growing).then(|| view.shown_length());
            (shown, view.missing_pictures())
        });
        for source in missing {
            self.ask_for_picture(&what.key, &view, source, cx);
        }
        if let Some(written) = self.written.get_mut(&what.key) {
            written.growing = shown;
        }
        view
    }

    fn start(
        &mut self,
        what: &Prose,
        choices: Choices,
        density: Density,
        cx: &mut Context<Self>,
    ) -> Entity<Markdown> {
        let place = self.place(&what.key).filter(|_| what.is_selectable);
        let options = self.options(what.has_commands);
        let texts = cx.weak_entity();
        let known = move |link: &Followed, cx: &App| texts.upgrade()?.read(cx).known_place(link);
        let view = cx.new(|cx| {
            let view = Markdown::new(&what.text, options, choices, density);
            let view = view.known_places(Rc::new(known));
            match place {
                Some(place) => view.selected_in(&self.selection, place, cx),
                None => view,
            }
        });
        let (key, has_commands) = (what.key.clone(), what.has_commands);
        let row = key.row.clone();
        let heard = [
            cx.subscribe(&view, move |_, _, _: &Reshaped, cx| {
                cx.emit(TextsEvent::Resized(row.clone()));
            }),
            cx.observe(&view, move |texts, view, cx| texts.look(&key, &view, cx)),
            cx.subscribe(
                &view,
                move |texts, _, (followed, press): &(Followed, Press), cx| {
                    if !has_commands || !texts.is_command(followed) {
                        cx.emit(TextsEvent::Followed(followed.clone(), *press));
                    } else if matches!(press, Press::Click { .. }) {
                        cx.emit(TextsEvent::Command(followed.url.clone()));
                    }
                },
            ),
            cx.subscribe(&view, |texts, _, Hovered(link), cx| {
                if let Lead::LookFor(search) = texts.lead(link)
                    && !texts.found.contains_key(&search.ending)
                {
                    cx.emit(TextsEvent::LookUp(search));
                }
            }),
            cx.subscribe(&view, |_, _, Enlarged(picture), cx| {
                cx.emit(TextsEvent::Enlarge(picture.clone()));
            }),
        ];
        let written = Written {
            view: view.clone(),
            growing: None,
            _heard: heard,
        };
        self.written.insert(what.key.clone(), written);
        view
    }

    fn ask_for_picture(
        &mut self,
        key: &Key,
        view: &Entity<Markdown>,
        written: String,
        cx: &mut Context<Self>,
    ) {
        let mut waiting = self.waiting.iter();
        if waiting.any(|(text, source, _)| text == key && *source == written) {
            return;
        }
        let since = self.times.get(&*key.row).copied();
        let place = picture_place(&written, None, self.folder.as_deref());
        let picture = match place.and_then(source_of) {
            Some(source) => {
                let picture = self
                    .album
                    .update(cx, |album, cx| album.ask(&source, since, cx));
                if matches!(picture, Picture::Pending) {
                    self.waiting.push((key.clone(), written, source));
                    return;
                }
                picture
            }
            None => Picture::Unavailable,
        };
        view.update(cx, |view, cx| view.set_picture(&written, picture, cx));
    }

    fn look_for_pictures(&mut self, album: &Entity<Album>, cx: &mut Context<Self>) {
        let mut waiting = std::mem::take(&mut self.waiting);
        waiting.retain(|(key, written, source)| {
            let since = self.times.get(&*key.row).copied();
            let picture = match album.read(cx).get(source, since) {
                None | Some(Picture::Pending) => return true,
                Some(picture) => picture.clone(),
            };
            if let Some(text) = self.written.get(key) {
                text.view
                    .update(cx, |view, cx| view.set_picture(written, picture, cx));
                cx.emit(TextsEvent::Resized(key.row.clone()));
            }
            false
        });
        self.waiting = waiting;
    }

    /// Something about a text is new. It has another height only if there is more of it.
    fn look(&mut self, key: &Key, view: &Entity<Markdown>, cx: &mut Context<Self>) {
        let written = self.written.get_mut(key);
        let Some(length) = written.and_then(|written| written.growing.as_mut()) else {
            return;
        };
        let now = view.read(cx).shown_length();
        if std::mem::replace(length, now) != now {
            cx.emit(TextsEvent::Resized(key.row.clone()));
        }
    }

    fn list(&mut self, key: Key, lines: Lines, cx: &mut Context<Self>) -> Entity<Listing> {
        let choices = Choices::of(cx);
        if let Some(listed) = self.listed.get_mut(&key) {
            listed.view.update(cx, |view, cx| {
                view.set_look(choices, cx);
                if listed.lines != lines {
                    view.set_rows(lines.rows(), cx);
                }
            });
            listed.lines = lines;
            return listed.view.clone();
        }
        let place = self.place(&key);
        let view = cx.new(|cx| {
            let view = Listing::new(lines.rows(), choices);
            match place {
                Some(place) => view.selected_in(&self.selection, place, cx),
                None => view,
            }
        });
        let listed = Listed {
            view: view.clone(),
            lines,
        };
        self.listed.insert(key, listed);
        view
    }

    fn letter(
        &mut self,
        key: &Key,
        text: &str,
        lettering: Lettering,
        cx: &mut Context<Self>,
    ) -> Entity<Plain> {
        let choices = Choices::of(cx);
        if let Some(view) = self.plain.get(key) {
            view.update(cx, |view, cx| {
                view.set_look(lettering, choices, cx);
                view.set_text(text, cx);
            });
            return view.clone();
        }
        let place = self.place(key);
        let view = cx.new(|cx| {
            let view = Plain::new(text, lettering, choices);
            match place {
                Some(place) => view.selected_in(&self.selection, place, cx),
                None => view,
            }
        });
        self.plain.insert(key.clone(), view.clone());
        view
    }

    /// Text that comes at an even pace while it grows.
    fn pace(
        &mut self,
        what: &Letters,
        growth: Growth,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Plain> {
        let key = what.key.clone();
        let paced = self.paced.entry(key.clone()).or_insert_with(|| {
            let paced = cx.new(|cx| Paced::new(&what.text, cx));
            cx.observe(&paced, move |texts, paced, cx| {
                if let Some(view) = texts.plain.get(&key) {
                    let shown = paced.read(cx).shown().to_owned();
                    view.update(cx, |view, cx| view.set_text(&shown, cx));
                }
                cx.emit(TextsEvent::Resized(key.row.clone()));
            })
            .detach();
            paced
        });
        let shown = paced.update(cx, |paced, cx| {
            paced.set_text(&what.text, growth, window, cx);
            paced.shown().to_owned()
        });
        self.letter(&what.key, &shown, what.lettering, cx)
    }
}

/// The texts of one row.
#[derive(Clone)]
pub(crate) struct Shelf {
    pub(crate) texts: Entity<Texts>,
    pub(crate) row: SharedString,
}

impl Shelf {
    fn key(&self, part: usize) -> Key {
        let row = self.row.clone();
        Key { row, part }
    }

    /// What an agent wrote.
    pub(crate) fn prose(&self, part: usize, text: &str) -> Prose {
        Prose {
            texts: self.texts.clone(),
            key: self.key(part),
            text: SharedString::from(text),
            growth: Growth::Complete,
            density: Density::default(),
            is_selectable: true,
            has_commands: false,
        }
    }

    pub(crate) fn code(&self, part: usize, lines: Lines) -> Code {
        Code {
            texts: self.texts.clone(),
            key: self.key(part),
            lines,
        }
    }

    /// Text without Markdown.
    pub(crate) fn letters(&self, part: usize, text: &str, lettering: Lettering) -> Letters {
        Letters {
            texts: self.texts.clone(),
            key: self.key(part),
            text: SharedString::from(text),
            lettering,
            growth: None,
        }
    }
}

/// Text with Markdown in it.
#[derive(IntoElement)]
pub(crate) struct Prose {
    pub(crate) texts: Entity<Texts>,
    pub(crate) key: Key,
    pub(crate) text: SharedString,
    pub(crate) growth: Growth,
    pub(crate) density: Density,
    pub(crate) is_selectable: bool,
    /// The commands of the agent are links in it.
    has_commands: bool,
}

impl Prose {
    pub(crate) fn growing(mut self, growth: Growth) -> Self {
        self.growth = growth;
        self
    }

    pub(crate) fn with_commands(mut self) -> Self {
        self.has_commands = true;
        self
    }

    /// For one of the cards that wait for the user.
    pub(crate) fn small(mut self, is_muted: bool) -> Self {
        self.density.is_small = true;
        self.density.is_muted = is_muted;
        self
    }

    /// For what is pressed itself.
    pub(crate) fn not_selectable(mut self) -> Self {
        self.is_selectable = false;
        self
    }
}

impl RenderOnce for Prose {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let texts = self.texts.clone();
        texts.update(cx, |texts, cx| texts.write(self, window, cx))
    }
}

/// Lines that keep their width.
#[derive(IntoElement)]
pub(crate) struct Code {
    pub(crate) texts: Entity<Texts>,
    pub(crate) key: Key,
    pub(crate) lines: Lines,
}

impl RenderOnce for Code {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { texts, key, lines } = self;
        texts.update(cx, |texts, cx| texts.list(key, lines, cx))
    }
}

/// Text without Markdown.
#[derive(IntoElement)]
pub(crate) struct Letters {
    texts: Entity<Texts>,
    key: Key,
    text: SharedString,
    lettering: Lettering,
    /// If it comes at an even pace.
    growth: Option<Growth>,
}

impl Letters {
    pub(crate) fn paced(mut self, growth: Growth) -> Self {
        self.growth = Some(growth);
        self
    }

    /// How high it gets in this width.
    pub(crate) fn height(&self, width: Pixels, window: &Window, cx: &mut App) -> Pixels {
        let view = self.texts.clone().update(cx, |texts, cx| {
            texts.letter(&self.key, &self.text, self.lettering, cx)
        });
        view.update(cx, |view, cx| view.height(width, window, cx))
    }
}

impl RenderOnce for Letters {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let texts = self.texts.clone();
        texts.update(cx, |texts, cx| match self.growth {
            Some(growth) => texts.pace(&self, growth, window, cx),
            None => texts.letter(&self.key, &self.text, self.lettering, cx),
        })
    }
}

struct Paced {
    reveal: Reveal,
    clock: Rc<dyn Fn(&App) -> Duration>,
    /// Whether the next frame will show more.
    is_waiting: bool,
}

impl Paced {
    fn new(text: &str, cx: &App) -> Self {
        let start = cx.background_executor().now();
        Self {
            reveal: Reveal::new(text),
            clock: Rc::new(move |cx| cx.background_executor().now() - start),
            is_waiting: false,
        }
    }

    fn set_text(
        &mut self,
        text: &str,
        growth: Growth,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reveal.set_text(text, growth);
        self.go_on(window, cx);
    }

    fn shown(&self) -> &str {
        self.reveal.shown().trim_end()
    }

    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reveal.is_settled() || self.is_waiting {
            return;
        }
        self.is_waiting = true;
        cx.on_next_frame(window, |paced, window, cx| {
            paced.is_waiting = false;
            if !paced.reveal.is_settled() {
                paced.reveal.advance((paced.clock)(cx));
                cx.notify();
            }
            paced.go_on(window, cx);
        });
    }
}
