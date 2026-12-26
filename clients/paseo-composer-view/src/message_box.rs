//! The box where people write to an agent.

mod creating;
mod holding;
mod keys;
mod large;
mod launching;
mod linked;

use std::mem;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, BoxShadow, ClipboardEntry, ClipboardItem, Context,
    Entity, EventEmitter, FocusHandle, Focusable, Keystroke, Pixels, Rgba, SharedString,
    Subscription, Window, canvas, div, ease_in_out, point, px,
};
use paseo_attachments::{Basket, Body, Item, Part, Upload, picture_type};
use paseo_attachments_view::{Album, Line, LineEvent, Room};
use paseo_client::directory::Choice;
use paseo_client::prompts::When;
use paseo_client::references::Found;
use paseo_completion::{File, Key, Own, Pick, Typed};
use paseo_composer::controls::Controls;
use paseo_composer::{Arrow, Button, Context as Held, Queue, Recall, Situation};
use paseo_shortcuts::Action;
use paseo_ui::alert;
use paseo_ui::color::Color;
use paseo_ui::content::Bitmap;
use paseo_ui::control::{Control, Press};
use paseo_ui::font::{self, line_height};
use paseo_ui::leaving;
use paseo_ui::menu::{Menu, MenuEvent};
use paseo_ui::metrics::Metric;
use paseo_ui::names::Named;
use paseo_ui::picker::PickerEvent;
use paseo_ui::pointer::Pointer;
use paseo_ui::popover::Opens;
use paseo_ui::shell::FocusNext;
use paseo_ui::shortcuts::{self, MESSAGE_INPUT, written};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Help, Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};

use crate::attach::{self, Wanted};
use crate::completion::{Completion, CompletionEvent, Offers};
use crate::controls::{ProfileAct, Row, RowEvent};
use crate::references::{References, Repository};
use crate::sizes::{Sizes, is_compact, is_narrow};
use crate::waiting::{self, Tell};
use crate::{disc, meter, names, quiet};
use holding::Hold;

pub use launching::Launching;

/// Browsers and desktops leave room for two lines, and an iPhone for one.
const LEAST: Pixels = if cfg!(target_os = "ios") {
    px(30.)
} else {
    px(46.)
};
/// The most on a phone, and the least that a large window allows.
const MOST: Pixels = px(160.);
/// How much of a large window the text may take.
const MOST_OF_WINDOW: f32 = 0.5;
const FADE: Duration = Duration::from_millis(200);

/// What the round button does with what is written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Purpose {
    #[default]
    Send,
    /// Makes a workspace, also without a message. What is written stays until it is there.
    Create,
    /// Makes one with a terminal in it.
    Launch(Launching),
}

/// All that the box shows of an agent.
#[derive(Debug, Clone, Default)]
pub struct Feed {
    pub purpose: Purpose,
    /// `None` as long as the agent is not known.
    pub controls: Option<Controls>,
    pub is_connected: bool,
    /// Nothing can be written, added or chosen now, because an agent is starting.
    pub is_locked: bool,
    /// Nothing can be sent now: the agent goes back to an earlier message, or the message is on its way already, from a
    /// page that the user left.
    pub is_blocked: bool,
    /// The user has stopped the agent, but it still works.
    pub is_stopping: bool,
    pub situation: Situation,
    /// `None` as long as there is no agent.
    pub context: Option<Held>,
    /// What the provider tells about the whole session.
    pub session: Rc<[Metric]>,
    pub queue: Queue,
    /// That the agent goes on with another provider from the next message on.
    pub switch: Option<String>,
    /// What the user has sent before, with the newest first.
    pub sent: Rc<[String]>,
    /// The commands and files that it offers.
    pub offers: Offers,
    /// What all chats of the workspace offer to send.
    pub parts: Rc<[Part]>,
    /// Where its issues and pull requests come from.
    pub repository: Repository,
}

impl Feed {
    /// Whether the user can add and choose something.
    fn is_open(&self) -> bool {
        self.is_connected && !self.is_locked
    }
}

/// What the user chose while the agent went to another provider, and why that did not take it.
struct Refused {
    choice: Choice,
    why: SharedString,
}

/// What the user wants.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxEvent {
    /// The provider gets this once more, after [`MessageBox::refuse`].
    ChooseAgain(Choice),
    /// The text or what goes with it is another one.
    Changed,
    /// The user does not want this part of the workspace any more, by its key.
    Dropped(String),
    /// The user wants to see the changes that comments are about.
    OpenChanges,
    /// The user can write in it now.
    Focused,
    /// The user wants to choose something that goes with the message.
    Attach(Wanted),
    /// These files go with the message, if they are pictures.
    AttachPictures(Vec<PathBuf>),
    /// The box waits until its owner tells it with [`MessageBox::sent`] what came of it.
    Send {
        text: String,
        items: Vec<Item>,
        when: When,
    },
    Stop,
    /// A model from the list. It can be one of another provider.
    Pick {
        provider: String,
        model: String,
    },
    /// Something else for the agent, such as another mode.
    Choose(Choice),
    /// Something with the agent profiles of the daemon.
    Profile(ProfileAct),
    /// Stay with the provider that the agent has.
    CancelSwitch,
    /// Look again whether a provider works. [`MessageBox::retried`] ends it.
    RetryProvider(String),
    /// These are for messages that wait, by their IDs.
    Edit(String),
    SendNow(String),
    Cancel(String),
    RetryQueue,
    /// Look for files with this text. [`MessageBox::found_files`] tells what came of it.
    SearchFiles(String),
    /// The user begins to write a command, so the list of them is needed now.
    ListCommands,
    /// Ask for the commands of the provider again.
    RetryCommands,
    /// Look for issues and pull requests with this text. [`MessageBox::found_references`] tells what
    /// came of it.
    SearchReferences(String),
    /// [`MessageBox::wants_forge`] can be something else now.
    ListedReferences,
    /// The text of the first agent of a workspace has a link to one more change request.
    LinkedChange,
    /// It was found, and goes with the message now.
    FoundChange(Box<Found>),
    /// Do this instead of sending something. [`MessageBox::sent`] ends it.
    Run(Own),
    /// [`MessageBox::is_large`] is something else now.
    Resized,
}

/// Somebody wants to see a picture larger.
pub struct Enlarge(pub Arc<Bitmap>);

/// A message on its way.
struct Sending {
    text: String,
    items: Vec<Item>,
    /// The number of the text that was left behind.
    revision: u64,
    /// It is still to see in the box.
    is_shown: bool,
}

pub struct MessageBox {
    feed: Feed,
    field: Entity<TextField>,
    /// What goes with the text.
    basket: Basket,
    line: Entity<Line>,
    attach: Entity<Menu<Wanted>>,
    /// Goes up with every change of the text and of what goes with it.
    revision: u64,
    sending: Option<Sending>,
    error: Option<SharedString>,
    refused: Option<Refused>,
    recall: Recall,
    is_focused: bool,
    /// How often it got or lost the focus, so that only a change of it fades.
    fades: usize,
    row: Entity<Row>,
    completion: Entity<Completion>,
    references: Entity<References>,
    /// How wide it was drawn.
    width: Option<Pixels>,
    /// How many lines the text had then.
    rows: usize,
    is_large: bool,
    hold: Hold,
    _heard: [Subscription; 8],
}

impl EventEmitter<BoxEvent> for MessageBox {}

impl EventEmitter<Enlarge> for MessageBox {}

impl Focusable for MessageBox {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl MessageBox {
    /// `text` and `items` are what the user had written and added before. `agent` tells the box from
    /// others.
    pub fn new(
        agent: &str,
        feed: Feed,
        (text, items): (&str, Vec<Item>),
        album: Entity<Album>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let own = cx.weak_entity();
        let kind = kind(window);
        let field = cx.new(|cx| {
            let help = Help {
                knows_words: true,
                ..Help::default()
            };
            let label = match feed.purpose {
                Purpose::Send | Purpose::Create => "Message agent...",
                Purpose::Launch(_) => "Terminal prompt",
            };
            let field = TextField::new(names::TEXT, label, kind, window, cx);
            let mut field = field.help(help).on_key(move |key, window, cx| {
                let hear = own.update(cx, |own, cx| own.hear_key(key, window, cx));
                hear.unwrap_or(false)
            });
            field.set_text(text, window, cx);
            field
        });
        let row = cx.new(|cx| Row::new(feed.controls.clone(), feed.is_open(), cx));
        let line = format!("composer-{agent}");
        let line = cx.new(|cx| Line::new(line, Room::Whole, Opens::Above, album, cx));
        let attach = cx.new(attach::menu);
        let offers = feed.offers.clone();
        let completion = cx.new(|cx| {
            let mut completion = Completion::new();
            completion.offer(offers, cx);
            completion
        });
        let references = cx.new(References::new);
        let picker = references.read(cx).picker().clone();
        let repository = feed.repository.clone();
        let mut own = Self {
            _heard: [
                cx.subscribe(&field, Self::hear_field),
                cx.subscribe_in(&row, window, Self::hear_row),
                cx.subscribe(&line, Self::hear_line),
                cx.subscribe_in(&attach, window, Self::hear_menu),
                cx.subscribe_in(&completion, window, Self::hear_completion),
                cx.subscribe(&references, Self::hear_references),
                // It may have been the last that the message waits for.
                cx.observe(&references, |_, _, cx| cx.notify()),
                cx.subscribe(&picker, |_, _, _: &PickerEvent<_>, cx| {
                    cx.emit(BoxEvent::ListedReferences);
                }),
            ],
            basket: Basket::new(items),
            line,
            attach,
            feed: Feed {
                // It comes right after this.
                repository: Repository::default(),
                ..feed
            },
            field,
            revision: 0,
            sending: None,
            error: None,
            refused: None,
            recall: Recall::default(),
            is_focused: false,
            fades: 0,
            row,
            completion,
            references,
            width: None,
            rows: 1,
            is_large: false,
            hold: Hold::None,
        };
        shortcuts::answer(&cx.entity(), window, cx);
        own.show_repository(&repository, cx);
        own.follow_links(cx);
        own.feed.repository = repository;
        own
    }

    /// Shows what is new.
    pub fn show(&mut self, feed: Feed, cx: &mut Context<Self>) {
        self.row.update(cx, |row, cx| {
            row.show(feed.controls.clone(), feed.is_open(), cx);
        });
        let offers = feed.offers.clone();
        self.completion.update(cx, |own, cx| own.offer(offers, cx));
        self.show_repository(&feed.repository, cx);
        self.basket.show_parts(feed.parts.clone());
        self.field
            .update(cx, |field, cx| field.set_disabled(feed.is_locked, cx));
        self.feed = feed;
        cx.notify();
    }

    pub fn text<'a>(&self, cx: &'a App) -> &'a str {
        self.field.read(cx).text()
    }

    pub fn is_connected(&self) -> bool {
        self.feed.is_connected
    }

    /// What goes with the text.
    pub fn items(&self) -> &[Item] {
        self.basket.items()
    }

    pub fn is_focused(&self) -> bool {
        self.is_focused
    }

    /// Nothing happens if nobody can write in it.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if self.fixed().is_some() {
            return;
        }
        self.field.read(cx).focus_handle(cx).focus(window, cx);
    }

    /// Puts another text in place of what is written, and the caret behind it.
    pub fn replace(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| {
            let all = 0..field.text().len();
            field.replace(all, text, window, cx);
        });
        self.changed(cx);
    }

    /// Writes a command such as `/review` behind what is written, and lets the user go on there.
    pub fn write_command(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let is_apart = text.is_empty() || text.ends_with(char::is_whitespace);
        let space = if is_apart { "" } else { " " };
        let text = format!("{text}{space}{command} ");
        self.replace(&text, window, cx);
        self.focus(window, cx);
    }

    /// Puts another message in place of what is written and added.
    pub fn put_back(
        &mut self,
        text: &str,
        items: Vec<Item>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.basket.replace(items);
        self.replace(text, window, cx);
    }

    /// As [`MessageBox::put_back`], but only if nothing is written and added. False if there was
    /// something, or if there is nothing to put.
    pub fn put_back_if_empty(
        &mut self,
        text: &str,
        items: Vec<Item>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let has_any = |text: &str, has_items| !text.trim().is_empty() || has_items;
        let is_empty = !has_any(self.text(cx), self.basket.has_items());
        let is_free = is_empty && !self.is_busy() && has_any(text, !items.is_empty());
        if is_free {
            self.put_back(text, items, window, cx);
        }
        is_free
    }

    /// Adds these to the message.
    pub fn add(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        if !items.is_empty() {
            self.basket.add(items);
            self.changed(cx);
        }
    }

    /// Shows files that are on their way to the daemon, by their names. The message waits until
    /// [`MessageBox::uploaded`] ends that.
    pub fn uploads(&mut self, names: Vec<String>, cx: &mut Context<Self>) -> Upload {
        cx.notify();
        self.basket.uploads(names)
    }

    pub fn uploaded(&mut self, upload: &Upload, items: Vec<Item>, cx: &mut Context<Self>) {
        self.basket.uploaded(upload);
        self.add(items, cx);
        cx.notify();
    }

    /// Whether something is on its way, so that nothing can be sent or added.
    pub fn is_busy(&self) -> bool {
        self.sending.is_some() || self.basket.is_uploading()
    }

    /// Adds the picture that was copied last.
    pub fn paste_picture(&mut self, cx: &mut Context<Self>) {
        let copied = cx.read_from_clipboard();
        let entries = copied.map(ClipboardItem::into_entries);
        if !self.take_in(entries.into_iter().flatten(), cx) {
            let why = "No image in the current clipboard. Try pasting from your keyboard.";
            toast::show(Toast::error(why), cx);
        }
    }

    /// Takes the pictures out of what was copied. False if there were none.
    fn take_in(
        &mut self,
        entries: impl IntoIterator<Item = ClipboardEntry>,
        cx: &mut Context<Self>,
    ) -> bool {
        let (mut pictures, mut files) = (vec![], vec![]);
        for entry in entries {
            match entry {
                ClipboardEntry::Image(image) => {
                    let mime = image.format.mime_type();
                    // Paseo's browser names them so. A drawing has no type here.
                    let name = format!("image.{}", mime.rsplit('/').next().unwrap_or_default());
                    if picture_type(&name).is_some() {
                        pictures.push(Item::picture(name, mime, image.bytes));
                    }
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    let paths = paths.paths().iter();
                    let is_picture =
                        |path: &&PathBuf| picture_type(&path.to_string_lossy()).is_some();
                    files.extend(paths.filter(is_picture).cloned());
                }
                ClipboardEntry::String(_) => {}
            }
        }
        let has_any = !pictures.is_empty() || !files.is_empty();
        self.add(pictures, cx);
        if !files.is_empty() {
            cx.emit(BoxEvent::AttachPictures(files));
        }
        has_any
    }

    /// Takes away what it says that went wrong.
    pub fn forgive(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }

    /// What came of the message. One that failed comes back, unless something else is written by
    /// now.
    pub fn sent(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sending = self.sending.take();
        self.basket.arrived(result.is_ok());
        if let Err(why) = result {
            let is_gone = |own: &Sending| !own.is_shown && own.revision == self.revision;
            if let Some(sending) = sending.filter(is_gone) {
                self.put_back(&sending.text, sending.items, window, cx);
            }
            self.fail(why, cx);
        }
        cx.notify();
    }

    /// The daemon has looked again at a provider.
    pub fn retried(&mut self, cx: &mut Context<Self>) {
        self.row.update(cx, |row, cx| row.retried(cx));
    }

    /// Says above the text why a message was not sent, until the next one is.
    pub fn fail(&mut self, why: String, cx: &mut Context<Self>) {
        self.error = Some(why.into());
        cx.notify();
    }

    /// Says above the text why the agent's new provider did not take what the user chose for it. The
    /// user can try it again.
    pub fn refuse(&mut self, choice: Choice, why: String, cx: &mut Context<Self>) {
        let why = why.into();
        self.refused = Some(Refused { choice, why });
        cx.notify();
    }

    /// The provider took it.
    pub fn accept(&mut self, cx: &mut Context<Self>) {
        self.refused = None;
        cx.notify();
    }

    /// Also for Escape. Nothing happens if there is nothing to stop.
    pub fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.feed.situation.is_working && self.feed.is_connected {
            cx.emit(BoxEvent::Stop);
            self.focus(window, cx);
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        self.follow_typed(cx);
        self.follow_links(cx);
        cx.emit(BoxEvent::Changed);
        cx.notify();
    }

    fn hear_field(&mut self, _: Entity<TextField>, event: &TextFieldEvent, cx: &mut Context<Self>) {
        match event {
            TextFieldEvent::Changed => self.changed(cx),
            TextFieldEvent::Focused | TextFieldEvent::Blurred => {
                self.is_focused = *event == TextFieldEvent::Focused;
                if self.is_focused {
                    cx.emit(BoxEvent::Focused);
                }
                self.fades += 1;
                cx.notify();
            }
            TextFieldEvent::Pasted(entries)
                if self.feed.is_connected && self.launching().is_none() =>
            {
                self.take_in(entries.clone(), cx);
            }
            TextFieldEvent::Moved => self.follow_typed(cx),
            TextFieldEvent::Return | TextFieldEvent::Pasted(_) => {}
        }
    }

    fn hear_line(&mut self, _: Entity<Line>, event: &LineEvent, cx: &mut Context<Self>) {
        match event {
            LineEvent::View(picture) => cx.emit(Enlarge(picture.clone())),
            LineEvent::Remove(key) if self.basket.part(key).is_some() => {
                let is_review = |part: &Part| matches!(part.body, Body::Review(..));
                if self.basket.part(key).is_some_and(is_review) {
                    self.basket.hide_part(key);
                    self.changed(cx);
                } else {
                    cx.emit(BoxEvent::Dropped(key.clone()));
                }
            }
            LineEvent::Remove(key) => {
                let gone = self.basket.remove(key);
                if let Some(reference) = gone.as_ref().and_then(Item::reference) {
                    self.references.update(cx, |own, _| own.refuse(reference));
                }
                self.changed(cx);
            }
            // Only the comments on changes among them open.
            LineEvent::Open(key) if self.basket.part(key).is_some() => {
                cx.emit(BoxEvent::OpenChanges);
            }
            LineEvent::Open(key) => {
                if let Some(address) = self.basket.address(key).map(str::to_owned) {
                    // What can be attached is on the web, so it is no place in Paseo.
                    let _ = leaving::open(&address, cx);
                }
            }
        }
    }

    fn hear_menu(
        &mut self,
        _: &Entity<Menu<Wanted>>,
        event: &MenuEvent<Wanted>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            MenuEvent::Chosen(Wanted::Copied) => self.paste_picture(cx),
            MenuEvent::Chosen(Wanted::References) => {
                self.references.update(cx, |own, cx| own.open(window, cx));
            }
            MenuEvent::Chosen(wanted) => cx.emit(BoxEvent::Attach(*wanted)),
            MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
        }
    }

    fn hear_row(
        &mut self,
        _: &Entity<Row>,
        event: &RowEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            RowEvent::Pick { provider, model } => cx.emit(BoxEvent::Pick {
                provider: provider.clone(),
                model: model.clone(),
            }),
            RowEvent::Choose(choice) => cx.emit(BoxEvent::Choose(choice.clone())),
            RowEvent::Profile(act) => cx.emit(BoxEvent::Profile(act.clone())),
            RowEvent::Retry(provider) => cx.emit(BoxEvent::RetryProvider(provider.clone())),
            // On a phone, this would only bring the keyboard back.
            RowEvent::Done if Pointer::of(cx).is_finger() => {}
            RowEvent::Done => self.focus(window, cx),
        }
    }

    /// True keeps the key from the text.
    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let keys = &key.modifiers;
        if !Pointer::of(cx).is_finger() && self.press_completion(&key.key, window, cx) {
            return true;
        }
        let is_plain = !keys.modified();
        let arrow = match key.key.as_str() {
            "up" => Arrow::Up,
            "down" => Arrow::Down,
            // The keyboard of a phone has no other key for a new line. While a message is on its
            // way, there is a new line too, as in Paseo.
            "enter" if !keys.shift && !Pointer::of(cx).is_finger() && !self.is_blocked(cx) => {
                let when = self.feed.situation.press(keys.control || keys.platform);
                if let Some(when) = when {
                    self.submit(when, window, cx);
                }
                return when.is_some();
            }
            _ => return false,
        };
        if !is_plain {
            return false;
        }
        let field = self.field.read(cx);
        let (text, selected) = (field.text(), field.selection());
        let recalled = self.recall.press(arrow, text, &selected, &self.feed.sent);
        let Some(text) = recalled else { return false };
        self.replace(&text, window, cx);
        true
    }

    /// False if there is no other choice.
    fn send(&mut self, when: When, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx).trim().to_owned();
        if text.is_empty() && !self.basket.has_any() || self.is_blocked(cx) {
            return;
        }
        self.set_large(false, cx);
        let own = Own::sent(&text, self.basket.has_any());
        if let Some(own) = own.filter(|_| self.feed.offers.has_own) {
            self.run(own, window, cx);
            return;
        }
        let items = self.basket.replace(Vec::new());
        self.replace("", window, cx);
        self.error = None;
        self.sending = Some(Sending {
            text: text.clone(),
            items: items.clone(),
            revision: self.revision,
            is_shown: false,
        });
        let mut items = items;
        items.extend(self.basket.take_parts());
        cx.emit(BoxEvent::Send { text, items, when });
    }

    fn button(&self, cx: &App) -> Button {
        if self.feed.purpose != Purpose::Send {
            return self.create_button(cx);
        }
        let has_any = !self.text(cx).trim().is_empty() || self.basket.has_any();
        let situation = self.feed.situation;
        match situation.button(has_any, self.is_busy()) {
            // The large box is only there to write.
            Button::Stop if self.is_large => Button::Nothing,
            Button::Send if self.feed.is_blocked => Button::Nothing,
            button => button,
        }
    }

    fn press(&self, cx: &Context<Self>) -> Press {
        let own = cx.weak_entity();
        Box::new(move |click, window, cx| {
            // The box may be gone by then.
            let _ = own.update(cx, |own, cx| match own.button(cx) {
                _ if own.hold.end() && !click.is_keyboard() => {}
                Button::Send => {
                    let when = own.feed.situation.send();
                    own.submit(when, window, cx);
                    let stays = own.feed.purpose == Purpose::Send;
                    // On a phone, this would only bring the keyboard back.
                    if stays && !Pointer::of(cx).is_finger() {
                        own.focus(window, cx);
                    }
                }
                Button::Stop | Button::Sending => own.stop(window, cx),
                Button::Nothing => {}
            });
        })
    }

    fn border(&self, is_focused: bool, cx: &App) -> Color {
        let colors = &cx.theme().colors;
        if is_focused {
            colors.border_focus
        } else {
            colors.border
        }
    }

    /// The text, and at its right how to get there.
    fn draw_text(
        &self,
        is_compact: bool,
        sizes: Sizes,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let size = theme.font_sizes.content;
        // Paseo's phone app has none, but its web page also has it on a phone.
        let has_hint = !cfg!(target_os = "ios") && !self.is_large;
        let fixed = self.fixed().cloned();
        let has_hint = has_hint && !self.is_focused && self.text(cx).is_empty() && fixed.is_none();
        let hint = has_hint.then(|| {
            let size = theme.font_sizes.sm;
            // Without any keys, Paseo leaves their place empty.
            let keys = written(Action::FocusMessage, cx).unwrap_or_default();
            let keys = keys.into_iter().next().unwrap_or_default();
            div()
                .named(names::FOCUS_HINT)
                .flex_none()
                .pl_2()
                .text_size(size)
                .line_height(line_height(size, window))
                .text_color(theme.colors.foreground_muted)
                .opacity(0.5)
                .child(format!("{keys} to focus"))
        });
        // On a phone there is room for the button that makes the box larger, unless the hint is there.
        let can_grow = is_compact && !self.is_large && fixed.is_none();
        let after = if can_grow && !has_hint {
            px(36.)
        } else {
            px(0.)
        };
        let enlarge = can_grow.then(|| self.draw_enlarge(sizes, cx)).flatten();
        div()
            .relative()
            .min_h_0()
            .flex()
            .map(|text| match self.is_large {
                true => text.flex_1(),
                false => text.items_start(),
            })
            .text_size(size)
            .line_height(size * 1.4)
            .text_color(theme.colors.foreground)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pr(after)
                    .when(self.launching().is_some(), |text| {
                        text.font_family(font::code(cx))
                    })
                    .map(|text| match fixed {
                        Some(command) => text.child(Self::draw_fixed(command, cx)),
                        None => text.child(self.field.clone()),
                    }),
            )
            .children(hint)
            .children(enlarge)
    }

    fn draw_disc(&self, sizes: Sizes, window: &Window, cx: &Context<Self>) -> Control {
        let feed = &self.feed;
        let (button, press) = (self.button(cx), self.press(cx));
        let button = match &feed.purpose {
            Purpose::Create => disc::create(button, press, sizes, cx),
            Purpose::Launch(launching) => {
                let has_label = matches!(launching, Launching::Fixed(_));
                disc::launch(button, has_label, press, sizes, window, cx)
            }
            Purpose::Send => disc::draw(
                button,
                feed.situation,
                feed.is_connected,
                feed.is_stopping,
                press,
                sizes,
                cx,
            ),
        };
        button.child(self.draw_hold(cx))
    }

    fn draw_buttons(&self, sizes: Sizes, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let feed = &self.feed;
        let button = self.draw_disc(sizes, window, cx);
        let choices = self.launching().is_none().then(|| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(sizes.gap)
                .child(
                    attach::button(&self.attach, feed.is_open(), sizes, cx)
                        .child(self.references.read(cx).picker().clone()),
                )
                .child(self.row.clone())
        });
        div()
            .flex_none()
            .min_h(sizes.row)
            .ml(-sizes.overhang_before)
            .mr(-sizes.overhang)
            .flex()
            .items_center()
            .children(choices)
            .child(
                div()
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap(sizes.gap)
                    .children(
                        feed.context
                            .map(|context| meter::draw(context, &feed.session, sizes, window, cx)),
                    )
                    .child(button),
            )
    }

    /// The line around the box. It is an element of its own, because each fade needs a new name, and a
    /// button in an element that gets one between the press and the release would not be clicked.
    fn draw_border(&self, sizes: Sizes, cx: &App) -> AnyElement {
        let is_fixed = self.fixed().is_some();
        let from = self.border(!self.is_focused && !is_fixed, cx);
        let to = self.border(self.is_focused && !is_fixed, cx);
        // It lies over the edge of what is inside the box's own border.
        let edge = px(-1.);
        let line = div()
            .absolute()
            .top(edge)
            .right(edge)
            .bottom(edge)
            .left(edge)
            .rounded(sizes.radius)
            .border_1()
            // Paseo's is dotted, which GPUI does not have.
            .when(is_fixed, Styled::border_dashed)
            .border_color(to);
        if self.fades == 0 {
            return line.into_any_element();
        }
        let fade = Animation::new(FADE).with_easing(ease_in_out);
        line.with_animation(("fade", self.fades), fade, move |line, part| {
            line.border_color(between(from.into(), to.into(), part))
        })
        .into_any_element()
    }

    fn draw_box(
        &self,
        is_compact: bool,
        sizes: Sizes,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let shadow = theme.shadows.sm;
        let shadow = BoxShadow {
            color: shadow.color.into(),
            offset: point(px(0.), shadow.drop),
            // GPUI's is how far half of it reaches, and that of a browser is twice as much.
            blur_radius: shadow.blur / 2.,
            spread_radius: px(0.),
            inset: false,
        };
        div()
            .named(names::BOX)
            .key_context(MESSAGE_INPUT)
            .relative()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .pt(sizes.top)
            .px(sizes.side)
            .pb(sizes.bottom)
            .rounded(sizes.radius)
            .border_1()
            .border_color(Color::TRANSPARENT)
            .bg(theme.colors.surface1)
            .when(is_compact, |surface| surface.shadow(vec![shadow]))
            .on_action(cx.listener(|own, _: &FocusNext, _, cx| {
                let completion = own.completion.clone();
                if !own.is_focused || !completion.update(cx, |own, cx| own.choose(cx)) {
                    cx.propagate();
                }
            }))
            .child(self.draw_border(sizes, cx))
            .when(!self.line.read(cx).is_empty(), |surface| {
                let line = self.line.clone();
                surface.child(div().named(names::TRAY).flex_none().w_full().child(line))
            })
            .child(self.draw_text(is_compact, sizes, window, cx))
            .child(self.draw_buttons(sizes, window, cx))
    }
}

fn between(from: Rgba, to: Rgba, part: f32) -> Rgba {
    let mix = |from: f32, to: f32| from + (to - from) * part;
    Rgba {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
}

fn kind(window: &Window) -> Kind {
    let height = (window.viewport_size().height * MOST_OF_WINDOW).floor();
    let most = if is_compact(window) {
        MOST
    } else {
        height.max(MOST)
    };
    Kind::Lines { least: LEAST, most }
}

/// The commands and files that it offers.
impl MessageBox {
    /// What came of a search for files with this text.
    pub fn found_files(
        &self,
        query: &str,
        files: Result<Vec<File>, String>,
        cx: &mut Context<Self>,
    ) {
        self.completion
            .update(cx, |own, cx| own.found(query, files, cx));
    }

    /// Something lies over the box, so what it offers has to wait.
    pub fn set_covered(&self, is_covered: bool, cx: &mut Context<Self>) {
        self.completion
            .update(cx, |own, cx| own.set_covered(is_covered, cx));
    }

    /// Whether the user writes a command right now.
    pub fn is_in_command(&self, cx: &App) -> bool {
        self.completion.read(cx).is_command()
    }

    fn typed(&self, cx: &App) -> Option<Typed> {
        let field = self.field.read(cx);
        Typed::at(field.text(), field.selection().start)
    }

    fn follow_typed(&self, cx: &mut Context<Self>) {
        // A message that was recalled is sent as it is.
        let is_recalled = self.recall.is_showing(self.text(cx));
        let offers = !is_recalled && !self.is_large && self.launching().is_none();
        let typed = self.typed(cx).filter(|_| offers);
        self.completion.update(cx, |own, cx| own.follow(typed, cx));
    }

    /// Whether the key is for the list.
    fn press_completion(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let clears = self.completion.read(cx).clears();
        match key {
            // While the agent works, Escape is there to stop it.
            "escape" if clears && !self.feed.situation.is_working => {
                self.replace("", window, cx);
                true
            }
            "up" => self.completion.update(cx, |own, cx| own.go(Key::Up, cx)),
            "down" => self.completion.update(cx, |own, cx| own.go(Key::Down, cx)),
            "enter" => self.completion.update(cx, |own, cx| own.choose(cx)),
            _ => false,
        }
    }

    fn hear_completion(
        &mut self,
        _: &Entity<Completion>,
        event: &CompletionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CompletionEvent::Chosen(pick) => {
                self.take(pick, window, cx);
                self.focus(window, cx);
            }
            CompletionEvent::Command => cx.emit(BoxEvent::ListCommands),
            CompletionEvent::Search(query) => cx.emit(BoxEvent::SearchFiles(query.clone())),
            CompletionEvent::Retry => {
                cx.emit(BoxEvent::RetryCommands);
                self.focus(window, cx);
            }
        }
    }

    fn take(&mut self, pick: &Pick, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typed) = self.typed(cx) else { return };
        let text = self.text(cx);
        let (text, caret) = match (pick, typed) {
            (Pick::Own(own), Typed::Command(_)) if !self.basket.has_any() => {
                self.run(*own, window, cx);
                return;
            }
            (Pick::Own(own), Typed::Command(slash)) => slash.complete(text, own.name()),
            (Pick::Command(name), Typed::Command(slash)) => slash.complete(text, name),
            (Pick::File(path), Typed::File(mention)) => mention.complete(text, path),
            _ => return,
        };
        self.replace(&text, window, cx);
        self.field
            .update(cx, |field, cx| field.select(caret..caret, window, cx));
    }

    fn run(&mut self, own: Own, window: &mut Window, cx: &mut Context<Self>) {
        self.replace("", window, cx);
        self.error = None;
        cx.emit(BoxEvent::Run(own));
    }
}

impl MessageBox {
    /// What went wrong, and what can be done about it.
    fn draw_error(
        &self,
        sizes: Sizes,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let refused = self.refused.as_ref();
        let what = self.error.clone();
        let what = what.or_else(|| Some(refused?.why.clone()))?;
        let actions = refused.map(|refused| {
            let choice = refused.choice.clone();
            let again = cx.listener(move |own, _, _, cx| {
                own.error = None;
                cx.emit(BoxEvent::ChooseAgain(choice.clone()));
                cx.notify();
            });
            let leave = cx.listener(|own, _, _, cx| {
                own.error = None;
                own.accept(cx);
            });
            let button = |name, label: &str, look, press: Press| {
                let button = TextButton::new(name, label.to_owned(), look).small();
                let button = button.draw(sizes.sizing, window, cx);
                button.on_click(press).into_any_element()
            };
            vec![
                button(names::CHOOSE_AGAIN, "Retry", Look::Second, Box::new(again)),
                button(names::LEAVE_CHOICE, "Dismiss", Look::Bare, Box::new(leave)),
            ]
        });
        let actions = actions.unwrap_or_default();
        Some(alert::error_with(names::ERROR, what, actions, window, cx))
    }

    /// Hears how wide the box is, and how many lines its text has.
    fn measure(cx: &Context<Self>) -> impl IntoElement + use<> {
        let own = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                let width = bounds.size.width;
                // It counts from the next frame on, because this one is being drawn.
                window.defer(cx, move |_, cx| {
                    let _ = own.update(cx, |own, cx| {
                        let rows = own.field.read(cx).row_count();
                        if width > px(0.) && (own.width, own.rows) != (Some(width), rows) {
                            (own.width, own.rows) = (Some(width), rows);
                            cx.notify();
                        }
                    });
                });
            },
            |_, (), _, _| {},
        );
        measure.absolute().size_full()
    }
}

impl Render for MessageBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_compact = is_compact(window);
        let is_narrow = is_narrow(self.width, window);
        self.row.update(cx, |row, cx| row.set_narrow(is_narrow, cx));
        let usual = if is_narrow {
            "Message, @files, /commands"
        } else {
            "Message the agent, tag @files, or use /commands and /skills"
        };
        let placeholder = self.placeholder().cloned().unwrap_or(usual.into());
        let field_kind = self.field_kind(window);
        self.field.update(cx, |field, cx| {
            field.set_kind(field_kind, cx);
            field.set_placeholder(placeholder, cx);
        });
        self.line
            .update(cx, |line, cx| line.show(self.basket.entries(), window, cx));
        let sizes = Sizes::now(window, cx);
        if self.is_large {
            return div()
                .relative()
                .size_full()
                .child(Self::measure(cx))
                .child(self.draw_large(sizes, window, cx));
        }
        let own = cx.weak_entity();
        let tell: Tell = Rc::new(move |event, cx| {
            // The box may be gone by then.
            let _ = own.update(cx, |_, cx| cx.emit(event));
        });
        let queue = waiting::draw(&self.feed.queue, is_compact, sizes, &tell, window, cx);
        let switch = self.feed.switch.clone();
        let switch = switch.map(|what| quiet::switch(what.into(), sizes.sizing, &tell, window, cx));
        div()
            .relative()
            .w_full()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(Self::measure(cx))
            .children(queue)
            .children(switch)
            .children(self.draw_error(sizes, window, cx))
            .child(
                div()
                    .relative()
                    .w_full()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.completion.clone())
                    .child(self.draw_box(is_compact, sizes, window, cx)),
            )
    }
}
