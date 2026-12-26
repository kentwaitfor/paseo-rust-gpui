//! What is in a file: its text, the page that it describes, or a picture.

mod editing;
mod finding;
mod going;
mod page;
mod states;

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, Pixels, SharedString, Stateful, Subscription,
    Task, Window, div, px,
};
use paseo_files::draft::{Conflict, News, Status};
use paseo_files::{Content, Link, Page, Reader, Source as Presentation, Viewer, size_text};
use paseo_ui::color::Color;
use paseo_ui::content::{
    Choices, Cursor, Enlarged, Followed, Form, KnownPlace, Picture, Press as LinkPress, Source,
    SourceEvent, VimMode,
};
use paseo_ui::font::line_height;
use paseo_ui::layout::Viewport;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::segments::{Segment, small_segments};
use paseo_ui::theme::{ActiveTheme, Theme};
use paseo_ui::tight::tight;
use paseo_ui::toolbar::{End, toolbar};
use paseo_ui::zoom::Zoom;

use crate::names;
pub use editing::Disk;
use editing::Editing;
use finding::Finding;
use going::Going;
use page::Preview;

/// Which file it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// In the workspace, or a full path.
    pub path: String,
    pub workspace: Option<String>,
}

/// What the owner knows about the file.
#[derive(Debug, Clone, PartialEq)]
pub enum FileState {
    Loading,
    Missing,
    /// What went wrong, in words for a person.
    Failed(String),
    Found {
        content: Content,
        /// In bytes.
        size: u64,
        bytes: Bytes,
    },
}

/// What is in a file. It can be left out where [`FileView::needs_bytes`] says so.
#[derive(Clone, PartialEq)]
pub enum Bytes {
    Loading,
    Failed(String),
    Read(Arc<[u8]>),
}

impl std::fmt::Debug for Bytes {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Loading => out.write_str("Loading"),
            Self::Failed(problem) => out.debug_tuple("Failed").field(problem).finish(),
            Self::Read(bytes) => write!(out, "Read({})", bytes.len()),
        }
    }
}

/// What the owner has to do.
#[derive(Debug, Clone)]
pub enum FileEvent {
    /// Look for the file again, and [tell](FileView::tell) what became of it.
    Retry,
    Download,
    /// Somebody pressed a link in the text. It starts from the folder of the file.
    Followed(Followed, LinkPress),
    /// The mouse is over a link in the text.
    Hovered(Followed),
    /// Show this picture of the text larger.
    Enlarged(Enlarged),
    /// Get a picture of the text, and answer with [`FileView::set_picture`].
    /// [`picture_place`](paseo_content::links::picture_place) tells where it is.
    Wanted(String),
}

/// One of the two views of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Preview,
    Source,
}

/// Both views stay once they were seen, and so does how far they are scrolled.
struct Text {
    whole: Arc<str>,
    lines: usize,
    preview: Option<Box<Preview>>,
    source: Option<(Entity<Source>, [Subscription; 2])>,
}

enum Body {
    /// There is nothing to show, or nothing yet.
    Nothing,
    Text(Text),
    Picture {
        zoom: Option<Entity<Zoom>>,
        reading: Option<Task<()>>,
    },
}

pub struct FileView {
    location: Location,
    choices: Choices,
    reader: Reader,
    link: Link,
    state: FileState,
    /// Where it can be changed, if the owner allows that.
    disk: Option<Rc<dyn Disk>>,
    editing: Option<Editing>,
    body: Body,
    view: View,
    /// The line to go to as soon as there is a text.
    wanted_line: Option<usize>,
    /// The pictures of the text that the owner was asked for.
    asked: BTreeSet<String>,
    is_compact: bool,
    known: Option<KnownPlace>,
    finding: Option<Finding>,
    /// The editor asked for the bar to find a text.
    wants_find: bool,
    /// The one that was opened last is the first.
    going: Vec<Going>,
    asks_for_line: bool,
    has_vim_keys: bool,
}

impl EventEmitter<FileEvent> for FileView {}

impl FileView {
    pub fn new(location: Location, choices: Choices, reader: Reader) -> Self {
        Self {
            location,
            choices,
            reader,
            link: Link::Online,
            state: FileState::Loading,
            disk: None,
            editing: None,
            body: Body::Nothing,
            view: View::Preview,
            wanted_line: None,
            asked: BTreeSet::new(),
            is_compact: false,
            known: None,
            finding: None,
            wants_find: false,
            going: Vec::new(),
            asks_for_line: false,
            has_vim_keys: false,
        }
    }

    /// Tells where the links of its text lead.
    #[must_use]
    pub fn known_places(mut self, known: KnownPlace) -> Self {
        self.known = Some(known);
        self
    }

    /// Lets a person change the file, where Paseo has an editor. The view reads and saves the text by itself then, also
    /// when it is dropped, so the owner only [tells the news](Self::tell_news).
    #[must_use]
    pub fn editable(mut self, disk: Rc<dyn Disk>, cx: &mut Context<Self>) -> Self {
        self.disk = Some(disk);
        cx.on_release(Self::finish_editing).detach();
        self
    }

    pub fn location(&self) -> &Location {
        &self.location
    }

    /// Whether there is a view that shows such a file, so that it has to be read.
    pub fn needs_bytes(&self, content: Content, size: u64) -> bool {
        match self.viewer(content) {
            None => false,
            Some(Viewer::Picture) => true,
            Some(Viewer::Page(_) | Viewer::Source) => match self.reader.source(size) {
                Presentation::Editable => self.disk.is_none(),
                Presentation::Colored | Presentation::Plain => true,
                Presentation::TooLarge => false,
            },
        }
    }

    pub fn tell_link(&mut self, link: Link, cx: &mut Context<Self>) {
        if self.link != link {
            self.link = link;
            cx.notify();
        }
    }

    /// Shows what is known now. A file that says something else stays where it was scrolled to.
    pub fn tell(&mut self, state: FileState, cx: &mut Context<Self>) {
        if self.state == state {
            return;
        }
        if self.draft().is_some_and(paseo_files::Draft::is_open) {
            // What is open stays, also if the connection is lost.
            match state {
                FileState::Loading | FileState::Failed(_) => return,
                FileState::Missing => return self.tell_news(News::Deleted, cx),
                FileState::Found { .. } => {}
            }
        }
        self.state = state;
        self.follow(cx);
        cx.notify();
    }

    /// Goes to a line, whose number is from one on.
    pub fn show_line(&mut self, number: usize, cx: &mut Context<Self>) {
        self.wanted_line = Some(number);
        self.view = View::Source;
        self.fill(cx);
        cx.notify();
    }

    pub fn set_look(&mut self, choices: Choices, cx: &mut Context<Self>) {
        if self.choices == choices {
            return;
        }
        self.choices = choices.clone();
        let (form, code) = (self.form(), self.code_choices());
        if let Body::Text(text) = &mut self.body {
            if let Some((source, _)) = &text.source {
                source.update(cx, |source, cx| source.set_look(form, code, cx));
            }
            if let Some(preview) = &mut text.preview {
                preview.set_look(choices, self.is_compact, cx);
            }
        }
        cx.notify();
    }

    /// Turns Vim's keys in the editor on or off, as the settings say.
    pub fn set_vim_keys(&mut self, is_on: bool, cx: &mut Context<Self>) {
        if self.has_vim_keys != is_on {
            self.has_vim_keys = is_on;
            self.start_vim_keys(cx);
        }
    }

    fn start_vim_keys(&self, cx: &mut Context<Self>) {
        if let Body::Text(Text {
            source: Some((source, _)),
            ..
        }) = &self.body
        {
            source.update(cx, |source, cx| source.use_vim(self.has_vim_keys, cx));
        }
    }

    /// Answers [`FileEvent::Wanted`].
    pub fn set_picture(&mut self, source: &str, picture: Picture, cx: &mut Context<Self>) {
        if let Body::Text(text) = &self.body
            && let Some(preview) = &text.preview
        {
            preview.set_picture(source, picture, cx);
        }
    }

    fn viewer(&self, content: Content) -> Option<Viewer> {
        Viewer::of(&self.location.path, content)
    }

    /// The view of what was found, if there is one.
    fn found(&self) -> Option<(Viewer, u64)> {
        match self.state {
            FileState::Found { content, size, .. } => Some((self.viewer(content)?, size)),
            _ => None,
        }
    }

    fn presentation(&self) -> Presentation {
        if self.editing.is_some() {
            return Presentation::Editable;
        }
        let size = self.found().map_or(0, |(_, size)| size);
        self.reader.source(size)
    }

    fn page(&self) -> Option<Page> {
        match self.found()?.0 {
            Viewer::Page(page) => Some(page),
            Viewer::Picture | Viewer::Source => None,
        }
    }

    fn form(&self) -> Form {
        match (self.reader, self.presentation()) {
            (Reader::Phone, _) => Form::Phone,
            (_, Presentation::Editable) => Form::Editor {
                wraps: self.page() == Some(Page::Markdown),
            },
            _ => Form::Plain,
        }
    }

    /// The family of what Paseo's browser app forgets to set in the one for code. Everybody has that
    /// app on a computer, and it is not in use on phones.
    fn forgotten(&self) -> SharedString {
        match self.reader {
            Reader::Computer => self.choices.ui.clone(),
            Reader::Phone => self.choices.mono.clone(),
        }
    }

    /// The choices for the source.
    fn code_choices(&self) -> Choices {
        let mut choices = self.choices.clone();
        if self.form() == Form::Plain {
            choices.mono = self.forgotten();
        }
        choices
    }

    fn shows_preview(&self) -> bool {
        self.page().is_some() && self.view == View::Preview
    }

    /// Whether the file opens in the editor.
    fn can_edit(&self) -> bool {
        let Some((Viewer::Page(_) | Viewer::Source, size)) = self.found() else {
            return false;
        };
        self.disk.is_some() && self.reader.source(size) == Presentation::Editable
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        // Even if it is another kind of file now, what was typed is still here.
        if self.is_modified() {
            return;
        }
        if self.can_edit() {
            if let (None, Some(disk)) = (&self.editing, self.disk.clone()) {
                self.body = Body::Nothing;
                self.start_editing(disk, cx);
            }
            return;
        }
        if self.editing.take().is_some() {
            self.body = Body::Nothing;
        }
        let FileState::Found { bytes, .. } = &self.state else {
            self.body = Body::Nothing;
            return;
        };
        let Bytes::Read(bytes) = bytes.clone() else {
            self.body = Body::Nothing;
            return;
        };
        match self.found() {
            None => self.body = Body::Nothing,
            Some((Viewer::Picture, _)) => self.show_picture(bytes, cx),
            Some(_) if self.presentation() == Presentation::TooLarge => self.body = Body::Nothing,
            Some(_) => {
                let whole = String::from_utf8_lossy(&bytes);
                let whole = Arc::from(whole.strip_prefix('\u{feff}').unwrap_or(&whole));
                match &mut self.body {
                    Body::Text(text) => text.set(whole),
                    _ => self.body = Body::Text(Text::new(whole)),
                }
                self.fill(cx);
            }
        }
    }

    fn show_picture(&mut self, bytes: Arc<[u8]>, cx: &mut Context<Self>) {
        let renderer = cx.svg_renderer();
        let work = cx
            .background_executor()
            .spawn(async move { Picture::read(bytes.to_vec(), &renderer) });
        let task = cx.spawn(async move |view, cx| {
            let picture = work.await;
            // It may be closed by then.
            let _ = view.update(cx, |view: &mut Self, cx| view.set_zoom(picture, cx));
        });
        match &mut self.body {
            Body::Picture { reading, .. } => *reading = Some(task),
            _ => {
                self.body = Body::Picture {
                    zoom: None,
                    reading: Some(task),
                };
            }
        }
    }

    fn set_zoom(&mut self, picture: Picture, cx: &mut Context<Self>) {
        let Body::Picture { zoom, reading } = &mut self.body else {
            return;
        };
        *reading = None;
        match (picture, zoom) {
            (Picture::Ready(bitmap), Some(zoom)) => {
                zoom.update(cx, |zoom, cx| zoom.set_bitmap(bitmap, cx));
            }
            (Picture::Ready(bitmap), zoom) => {
                *zoom = Some(cx.new(|cx| Zoom::new(names::PICTURE, bitmap, cx)));
            }
            (Picture::Pending | Picture::Unavailable, zoom) => *zoom = None,
        }
        cx.notify();
    }

    /// Makes the view that is seen, or gives it the text of now.
    fn fill(&mut self, cx: &mut Context<Self>) {
        let (form, page) = (self.form(), self.page());
        let choices = self.code_choices();
        let is_colored = self.presentation() != Presentation::Plain;
        let shows_preview = self.shows_preview();
        let Body::Text(text) = &mut self.body else {
            return;
        };
        let whole = text.whole.clone();
        // An editor has its own kind of line breaks.
        let lines = self.editing.as_ref().map(|editing| editing.draft.lines());
        if let Some(page) = page.filter(|_| shows_preview) {
            let look = (self.choices.clone(), self.is_compact);
            match &mut text.preview {
                Some(preview) => preview.set_text(&whole, &self.location, cx),
                None => {
                    let known = self.known.clone();
                    let preview = Preview::new(page, &whole, &self.location, look, known, cx);
                    text.preview = Some(Box::new(preview));
                }
            }
            self.ask_for_pictures(cx);
            return;
        }
        let has_vim_keys = self.has_vim_keys && text.source.is_none();
        let (source, _) = text.source.get_or_insert_with(|| {
            let choices = choices.clone();
            let label = "File content";
            let source = cx.new(|cx| {
                let source = Source::new(names::EDITOR, label, "", form, choices, cx);
                if lines.is_some() {
                    source.editable()
                } else {
                    source
                }
            });
            let changes = cx.observe(&source, |file, source, cx| {
                file.show_found(&source, cx);
                cx.notify();
            });
            let events = cx.subscribe(&source, |file, _, event, cx| match event {
                SourceEvent::Edited => file.typed(cx),
                SourceEvent::Saves => file.change(paseo_files::Draft::save, cx),
                SourceEvent::Finds => {
                    file.wants_find = true;
                    cx.notify();
                }
                SourceEvent::StopsFinding => file.stop_finding(cx),
                SourceEvent::AsksForLine => {
                    file.asks_for_line = true;
                    cx.notify();
                }
            });
            (source, [changes, events])
        });
        let line = self.wanted_line.take();
        let path = &self.location.path;
        source.update(cx, |source, cx| {
            source.set_look(form, choices, cx);
            if source.set_text(lines.as_deref().unwrap_or(&whole), cx) && is_colored {
                source.color_as(path, cx);
            }
            if has_vim_keys {
                source.use_vim(true, cx);
            }
            if let Some(line) = line {
                source.show_line(line, cx);
            }
        });
    }

    fn ask_for_pictures(&mut self, cx: &mut Context<Self>) {
        let Body::Text(Text {
            preview: Some(preview),
            ..
        }) = &self.body
        else {
            return;
        };
        let missing = preview.missing_pictures(cx);
        self.asked.retain(|source| missing.contains(source));
        for source in missing {
            if self.asked.insert(source.clone()) {
                cx.emit(FileEvent::Wanted(source));
            }
        }
    }

    fn choose(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        // The original starts another editor each time.
        self.stop_finding(cx);
        self.going.clear();
        self.start_vim_keys(cx);
        self.fill(cx);
        cx.notify();
    }

    /// The editor that is seen.
    fn editor<'cx>(&self, cx: &'cx App) -> Option<&'cx Source> {
        let Body::Text(text) = &self.body else {
            return None;
        };
        let is_edited = self.presentation() == Presentation::Editable && !self.shows_preview();
        let (source, _) = text.source.as_ref().filter(|_| is_edited)?;
        Some(source.read(cx))
    }

    fn bar(&self, text: &Text, window: &Window, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let theme = cx.theme();
        let size = size_text(self.found().map_or(0, |(_, size)| size));
        // Also for one, as in the original.
        let lines = format!("{} lines", text.lines);
        let about = |name, label: String, text: String| whisper(name, label, text, window, theme);
        let size = about(names::FILE_SIZE, format!("File size {size}"), size);
        let lead = div().flex_1().min_w_0().flex().items_center().gap_2();
        let status = self.status().map(|status| self.saving(status, window, cx));
        let editor = self.editor(cx);
        let mode = editor.and_then(Source::vim_mode).map(|mode| {
            let mode = match mode {
                VimMode::Normal => "NORMAL",
                VimMode::Insert => "INSERT",
                VimMode::Visual => "VISUAL",
                VimMode::Replace => "REPLACE",
            };
            about(
                names::FILE_VIM_MODE,
                format!("Vim mode {mode}"),
                mode.to_owned(),
            )
            .flex_none()
            .font_family(self.forgotten())
            .text_color(theme.colors.foreground_muted)
        });
        let cursor = editor.map(Source::cursor);
        let cursor = cursor.map(|Cursor { line, column }| {
            let label = format!("Line {line}, column {column}");
            about(
                names::FILE_CURSOR,
                label,
                format!("Ln {line}, Col {column}"),
            )
            .flex_none()
        });
        let views = self.page().map(|_| {
            let choice = |name, label: &'static str, view| Segment {
                name,
                label: label.into(),
                icon: None,
                is_selected: self.view == view,
                why_not: None,
                tooltip: None,
                is_disabled: false,
                on_choose: Box::new(cx.listener(move |file: &mut Self, _, _, cx| {
                    file.choose(view, cx);
                })),
            };
            let choices = [
                choice(names::FILE_PREVIEW, "Preview", View::Preview),
                choice(names::FILE_SOURCE, "Source", View::Source),
            ];
            small_segments(names::FILE_VIEWS, choices, sizing(window, cx), window, cx)
        });
        toolbar(names::FILE_BAR, End::Frame, sizing(window, cx), theme)
            .px_3()
            .gap_3()
            .child(
                lead.child(size)
                    .child(about(names::FILE_LINES, lines.clone(), lines)),
            )
            // The original has an empty place there, with a gap on each side.
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(status.flatten())
                    .children(mode)
                    .children(cursor),
            )
            .children(views)
    }

    /// What the bar says about saving.
    fn saving(&self, status: &Status, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme();
        let says = |text: &'static str, color: Color| {
            whisper(names::FILE_STATUS, text, text, window, theme).text_color(color)
        };
        Some(match status {
            Status::Dirty => div()
                .named(names::FILE_STATUS)
                .role(gpui::Role::Label)
                .aria_label("Unsaved changes")
                .size(px(6.))
                .rounded_full()
                .bg(theme.colors.foreground_extra_muted)
                .into_any_element(),
            Status::Saving => {
                let muted = theme.colors.foreground_muted;
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(spinner_of(names::FILE_SAVING, px(14.), muted))
                    .child(says("Saving...", muted))
                    .into_any_element()
            }
            Status::Unsaved(_) => says("Save failed", FAILED).into_any_element(),
            Status::Loading | Status::Unread(_) | Status::Clean | Status::Conflict(_) => {
                return None;
            }
        })
    }

    /// Lets the person choose between their text and the one on the disk.
    fn conflict(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(Status::Conflict(conflict)) = self.status() else {
            return None;
        };
        let overwrites = self.is_modified();
        let answers: Option<[Option<states::Press>; 2]> =
            (*conflict == Conflict::Changed).then(|| {
                let overwrite = cx.listener(|file: &mut Self, _: &gpui::ClickEvent, _, cx| {
                    file.change(paseo_files::Draft::overwrite, cx);
                });
                let reload = cx.listener(|file: &mut Self, _: &gpui::ClickEvent, window, cx| {
                    file.reload(window, cx);
                });
                [
                    overwrites.then(|| Box::new(overwrite) as states::Press),
                    Some(Box::new(reload)),
                ]
            });
        Some(states::conflict(answers, window, cx))
    }

    fn body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.link == Link::Offline && !matches!(self.state, FileState::Found { .. }) {
            return states::problem(paseo_files::DISCONNECTED, None, window, cx);
        }
        let retry = || -> Option<states::Press> {
            Some(Box::new(cx.listener(|file, _, _, cx| file.retry(cx))))
        };
        let (content, size, bytes) = match &self.state {
            FileState::Loading => return states::loading(window, cx),
            FileState::Missing => {
                return states::problem("File not found", retry(), window, cx);
            }
            FileState::Failed(problem) => {
                return states::problem(problem, retry(), window, cx);
            }
            FileState::Found {
                content,
                size,
                bytes,
            } => (*content, *size, bytes),
        };
        match self.status() {
            Some(Status::Loading) => return states::loading(window, cx),
            Some(Status::Unread(problem)) => {
                return states::problem(problem, retry(), window, cx);
            }
            Some(_) if let Body::Text(text) = &self.body => return self.text(text, window, cx),
            _ => {}
        }
        if self.viewer(content).is_none() {
            let download = cx.listener(|_, _, _, cx| cx.emit(FileEvent::Download));
            return states::no_view(size, Box::new(download), window, cx);
        }
        if !self.needs_bytes(content, size) {
            return states::too_large(size, window, cx);
        }
        match (bytes, &self.body) {
            (Bytes::Loading, _) => states::loading(window, cx),
            (Bytes::Failed(problem), _) => {
                // Only what can be changed is read again there.
                let is_text = content == Content::Text;
                let is_edited = is_text && self.presentation() == Presentation::Editable;
                let retry = is_edited.then(retry).flatten();
                states::problem(problem, retry, window, cx)
            }
            (Bytes::Read(_), Body::Text(text)) => self.text(text, window, cx),
            (
                Bytes::Read(_),
                Body::Picture {
                    zoom: None,
                    reading: Some(_),
                },
            ) => states::loading(window, cx),
            (Bytes::Read(_), Body::Picture { zoom, .. }) => {
                div().size_full().children(zoom.clone()).into_any_element()
            }
            (Bytes::Read(_), Body::Nothing) => div().into_any_element(),
        }
    }
}

impl FileView {
    fn text(&self, text: &Text, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let shown = match (&text.preview, &text.source) {
            (Some(preview), _) if self.shows_preview() => {
                preview.draw(&self.forgotten(), self.is_compact, window, cx)
            }
            (_, Some((source, _))) => source.clone().into_any_element(),
            (_, None) => div().into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.bar(text, window, cx))
            .children(self.conflict(window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(shown)
                    .children(self.find_bar(cx)),
            )
            .children(self.line_dialogs(window, cx))
            .into_any_element()
    }
}

/// The same red in all themes.
const FAILED: Color = Color::hex(0xfca5a5);

impl Text {
    fn new(whole: Arc<str>) -> Self {
        Self {
            lines: whole.split('\n').count(),
            whole,
            preview: None,
            source: None,
        }
    }

    fn set(&mut self, whole: Arc<str>) {
        self.lines = whole.split('\n').count();
        self.whole = whole;
    }
}

/// Something small and pale in the bar.
fn whisper(
    name: Name,
    label: impl Into<SharedString>,
    text: impl Into<SharedString>,
    window: &Window,
    theme: &Theme,
) -> Stateful<gpui::Div> {
    let size: Pixels = theme.font_sizes.sm;
    div()
        .named(name)
        .role(gpui::Role::Label)
        .aria_label(label)
        .min_w_0()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_extra_muted)
        .child(tight(text).shortens())
}

impl Render for FileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = window.viewport_size();
        self.is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        if let Body::Text(Text {
            preview: Some(preview),
            ..
        }) = &mut self.body
        {
            preview.set_look(self.choices.clone(), self.is_compact, cx);
            preview.start(window, cx);
        }
        if std::mem::take(&mut self.wants_find) {
            let view = cx.weak_entity();
            // Not while it is drawn. It may be closed by then.
            window.defer(cx, move |window, cx| {
                let _ = view.update(cx, |view, cx| view.find(window, cx));
            });
        }
        if std::mem::take(&mut self.asks_for_line) {
            let view = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                let _ = view.update(cx, |view, cx| view.ask_for_line(window, cx));
            });
        }
        let background = cx.theme().colors.surface0;
        let body = self.body(window, cx);
        div()
            .named(names::FILE)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(background)
            .on_key_down(cx.listener(Self::hear_find_key))
            .child(body)
    }
}
