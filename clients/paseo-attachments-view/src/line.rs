//! The line with the attachments. It is always as high as one chip, whatever it shows.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, Pixels, Subscription, Window, canvas, div, px,
};
use paseo_attachments::{Entry, Lead, count, names as titles};
use paseo_ui::content::{Bitmap, Picture};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::popover::{Opens, Popover, PopoverEvent};
use paseo_ui::theme::radius;

use crate::album::{Album, Key};
use crate::chip::{BETWEEN, Chip, HEIGHT, natural_width};
use crate::lead::Face;
use crate::list::List;
use crate::{names, summary};

/// How much room the line has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Room {
    /// As much as what it is in. It finds out for itself.
    Whole,
    /// Up to this, but it takes no more than it needs.
    UpTo(Pixels),
}

pub enum LineEvent {
    /// Somebody wants to see a picture larger.
    View(Arc<Bitmap>),
    /// Somebody wants to open something else, by its key.
    Open(String),
    Remove(String),
}

/// What the list shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Listed {
    All,
    /// Only one, because its chip has no room for all that there is to say.
    One(String),
}

pub struct Line {
    message: String,
    entries: Vec<Entry>,
    room: Room,
    /// Measured, for [`Room::Whole`].
    width: Option<Pixels>,
    album: Entity<Album>,
    pictures: HashMap<Key, Picture>,
    list: Entity<Popover>,
    listed: Listed,
    _heard: [Subscription; 2],
}

impl EventEmitter<LineEvent> for Line {}

impl Line {
    /// `message` tells it from other lines in the window.
    pub fn new(
        message: impl Into<String>,
        room: Room,
        opens: Opens,
        album: Entity<Album>,
        cx: &mut Context<Self>,
    ) -> Self {
        let own = cx.weak_entity();
        let make = move |_: &mut Window, cx: &mut Context<List>| List::new(own.clone(), cx);
        let list = cx.new(|cx| Popover::fitting(names::BOX, "", opens, make, cx));
        Self {
            message: message.into(),
            entries: Vec::new(),
            room,
            width: None,
            _heard: [
                cx.observe(&album, |line, album, cx| line.look_for_pictures(&album, cx)),
                cx.subscribe(&list, |_, _, _: &PopoverEvent, cx| cx.notify()),
            ],
            album,
            pictures: HashMap::new(),
            list,
            listed: Listed::All,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Shows these. A list that is open closes if nothing of it is left.
    pub fn show(&mut self, entries: Vec<Entry>, window: &mut Window, cx: &mut Context<Self>) {
        if self.entries == entries {
            return;
        }
        self.entries = entries;
        let mut old = std::mem::take(&mut self.pictures);
        for entry in &self.entries {
            if let Lead::Picture(source) = &entry.lead {
                let key = Key::of(source);
                let picture = old.remove(&key);
                let picture = picture.unwrap_or_else(|| {
                    self.album
                        .update(cx, |album, cx| album.ask(source, None, cx))
                });
                self.pictures.insert(key, picture);
            }
        }
        let is_left = match &self.listed {
            Listed::All => self.entries.len() > 1,
            Listed::One(key) => self.entries.iter().any(|entry| entry.key == *key),
        };
        if !is_left {
            self.list.update(cx, |list, cx| list.close(window, cx));
        }
        self.name_list(cx);
        cx.notify();
    }

    pub fn set_room(&mut self, room: Room, cx: &mut Context<Self>) {
        if self.room != room {
            self.room = room;
            cx.notify();
        }
    }

    fn look_for_pictures(&mut self, album: &Entity<Album>, cx: &mut Context<Self>) {
        let mut is_new = false;
        for entry in &self.entries {
            let Lead::Picture(source) = &entry.lead else {
                continue;
            };
            let own = self.pictures.get_mut(&Key::of(source));
            let own = own.filter(|own| matches!(own, Picture::Pending));
            let Some(own) = own else { continue };
            match album.read(cx).get(source, None) {
                None | Some(Picture::Pending) => {}
                Some(there) => {
                    *own = there.clone();
                    is_new = true;
                }
            }
        }
        if is_new {
            cx.notify();
        }
    }

    fn face(&self, entry: &Entry) -> Face {
        match &entry.lead {
            Lead::Glyph(glyph) => Face::Glyph(*glyph),
            Lead::Loading => Face::Loading,
            Lead::Picture(source) => {
                let picture = self.pictures.get(&Key::of(source));
                Face::Picture(picture.cloned().unwrap_or_default())
            }
        }
    }

    /// Whether a press on it does something now. A picture has to be here first.
    fn opens(&self, entry: &Entry) -> bool {
        match self.face(entry) {
            Face::Picture(picture) => entry.opens && matches!(picture, Picture::Ready(_)),
            Face::Glyph(_) | Face::Loading => entry.opens,
        }
    }

    pub(crate) fn message(&self) -> &str {
        &self.message
    }

    /// What is in the list, and whether each can be opened.
    pub(crate) fn listed(&self) -> impl Iterator<Item = (&Entry, Face, bool)> {
        let is_listed = |entry: &&Entry| match &self.listed {
            Listed::All => true,
            Listed::One(key) => entry.key == *key,
        };
        let entries = self.entries.iter().filter(is_listed);
        entries.map(|entry| (entry, self.face(entry), self.opens(entry)))
    }

    pub(crate) fn sizing(window: &Window, cx: &App) -> Sizing {
        let size = window.viewport_size();
        let viewport = Viewport::new(size.width.into(), size.height.into());
        if viewport.is_compact() || Pointer::of(cx).is_finger() {
            Sizing::Touch
        } else {
            Sizing::Pointer
        }
    }

    fn name_list(&self, cx: &mut Context<Self>) {
        let title = match &self.listed {
            Listed::All => count(&self.entries),
            Listed::One(key) => {
                let mut entries = self.entries.iter();
                let entry = entries.find(|entry| entry.key == *key);
                entry.map(|entry| entry.title.clone()).unwrap_or_default()
            }
        };
        self.list.update(cx, |list, cx| list.set_title(title, cx));
    }

    fn open_list(&mut self, listed: Listed, window: &mut Window, cx: &mut Context<Self>) {
        self.listed = listed;
        self.name_list(cx);
        self.list.update(cx, |list, cx| list.open(window, cx));
        cx.notify();
    }

    fn open(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self.entries.iter().find(|entry| entry.key == key);
        let Some(entry) = entry else { return };
        if entry.tells_more() {
            self.open_list(Listed::One(key.into()), window, cx);
        } else if let Face::Picture(picture) = self.face(entry) {
            // The list stays behind it.
            if let Picture::Ready(bitmap) = picture {
                cx.emit(LineEvent::View(bitmap));
            }
        } else if entry.opens {
            self.list.update(cx, |list, cx| list.close(window, cx));
            cx.emit(LineEvent::Open(key.into()));
        }
    }

    pub(crate) fn press_open(line: &Entity<Self>, key: &str) -> Press {
        let (line, key) = (line.downgrade(), key.to_owned());
        Box::new(move |_, window, cx| {
            // The message may be gone by then.
            let _ = line.update(cx, |line, cx| line.open(&key, window, cx));
        })
    }

    pub(crate) fn press_remove(line: &Entity<Self>, entry: &Entry) -> Option<Press> {
        entry.remove_label.as_ref()?;
        let (line, key) = (line.downgrade(), entry.key.clone());
        Some(Box::new(move |_, _, cx| {
            let _ = line.update(cx, |_, cx| cx.emit(LineEvent::Remove(key.clone())));
        }))
    }

    /// Hears how wide the line is.
    fn measure(cx: &Context<Self>) -> impl IntoElement + use<> {
        let own = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                // It counts from the next frame on, because this one is being drawn.
                window.defer(cx, move |_, cx| {
                    let _ = own.update(cx, |own, cx| {
                        if own.width != Some(bounds.size.width) {
                            own.width = Some(bounds.size.width);
                            cx.notify();
                        }
                    });
                });
            },
            |_, (), _, _| {},
        );
        measure.absolute().size_full()
    }

    fn chips(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> gpui::Div {
        let own = cx.entity();
        let names = titles(&self.entries);
        let chips = self.entries.iter().zip(&names).map(|(entry, name)| {
            let can_open = entry.tells_more() || self.opens(entry);
            let chip = Chip {
                message: &self.message,
                entry,
                name,
                face: &self.face(entry),
                open: can_open.then(|| Self::press_open(&own, &entry.key)),
                remove: Self::press_remove(&own, entry),
            };
            chip.draw(sizing, window, cx)
        });
        div()
            .min_w_0()
            .flex()
            .items_start()
            .gap(BETWEEN)
            .children(chips)
    }

    fn summary(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Control {
        let faces: Vec<_> = self.entries.iter().map(|entry| self.face(entry)).collect();
        let button = summary::draw(&self.message, &self.entries, &faces, sizing, window, cx);
        let press = cx.listener(|line: &mut Self, _: &ClickEvent, window, cx| {
            line.open_list(Listed::All, window, cx);
        });
        let name = names::summary(&self.message);
        Control::new(name, button, Ring::Around(radius::MD)).on_click(Box::new(press))
    }
}

/// Widths are rounded to whole pixels of the screen, so equal ones can differ by this.
const TOLERANCE: Pixels = px(0.5);

impl Render for Line {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_empty() {
            return gpui::Empty.into_any_element();
        }
        let sizing = Self::sizing(window, cx);
        let room = match self.room {
            Room::Whole => self.width,
            Room::UpTo(room) => Some(room),
        };
        let line = div()
            .named(names::line(&self.message))
            .relative()
            .h(HEIGHT)
            .flex()
            .map(|line| match self.room {
                Room::Whole => line.w_full().child(Self::measure(cx)),
                Room::UpTo(room) => line.max_w(room),
            });
        // One is cut short if it has to, and several are not.
        let fits = if self.entries.len() == 1 {
            Some(true)
        } else {
            let names = titles(&self.entries);
            let wanted = natural_width(&self.entries, &names, window, cx);
            room.map(|room| wanted <= room + TOLERANCE)
        };
        let line = match fits {
            // Better nothing for a moment than chips that go away again.
            None => line,
            Some(true) => line.child(self.chips(sizing, window, cx)),
            Some(false) => line.child(self.summary(sizing, window, cx)),
        };
        line.child(self.list.clone()).into_any_element()
    }
}
