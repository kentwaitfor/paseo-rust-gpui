//! What is written about the changes that a panel shows.

mod feedback;
mod sheet;
mod thread;

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, Focusable, Pixels, ScrollHandle, Subscription, Window, px,
};
use paseo_content::diff::{File, Rooms, Spot};
use paseo_protocol::ReviewAttachment;
use paseo_review::{About, CommentId, Editor, Key, attachment};
use paseo_ui::content::Notes;
use paseo_ui::menu::{Menu, MenuEvent, Opens};
use paseo_ui::sheet::{Cover, CoverGone};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::panel::Shows;
use crate::reviews::{Attached, Feedback, Recipient, Reviews};
use sheet::Inside;

/// In rows. A field that has more in it scrolls.
const INLINE_ROWS: f32 = 2.;
const SHEET_ROWS: f32 = 3.;

/// The comparison that is shown, and the files that it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    pub key: Key,
    pub about: About,
}

pub enum CommentsEvent {
    Send(Feedback),
    /// What goes with the next message is something else now.
    Attached(Option<Attached>),
}

pub struct Comments {
    reviews: Entity<Reviews>,
    shows: Shows,
    /// None as long as nobody knows what the changes are of.
    subject: Option<Subject>,
    files: Vec<Arc<File>>,
    recipients: Vec<Recipient>,
    is_offline: bool,
    writing: Option<Writing>,
    sheet: Entity<Cover>,
    menu: Entity<Menu<String>>,
    attached: Option<Attached>,
    /// What floats below the button already.
    below: Pixels,
    _subscriptions: [Subscription; 3],
}

/// The field for a comment.
struct Writing {
    place: WritingPlace,
    field: Entity<TextField>,
    _changed: Subscription,
}

#[derive(Debug, Clone, PartialEq)]
struct WritingPlace {
    key: Key,
    spot: Spot,
    comment: Option<CommentId>,
    in_sheet: bool,
}

impl EventEmitter<CommentsEvent> for Comments {}

impl Comments {
    pub fn new(reviews: Entity<Reviews>, shows: Shows, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| {
            Menu::new(names::FEEDBACK_MENU, Opens::AboveCentered, cx)
                .sheet_on_phones(Some("Choose an agent".into()))
        });
        let own = cx.weak_entity();
        let inside = cx.new(|_| Inside(own));
        let sheet = cx.new(|cx| {
            let title = (None, sheet::TITLE);
            Cover::new(names::COMMENT_SHEET, title, inside, ScrollHandle::new(), cx)
                .covers(0.5, 0.9, cx)
        });
        Self {
            _subscriptions: [
                cx.observe(&reviews, |comments, _, cx| comments.refresh(cx)),
                cx.subscribe(&menu, |comments, _, event: &MenuEvent<String>, cx| {
                    if let MenuEvent::Chosen(agent) = event {
                        comments.send(agent, cx);
                    }
                }),
                cx.subscribe(&sheet, |comments, _, _: &CoverGone, cx| {
                    comments.cancel(cx);
                }),
            ],
            reviews,
            shows,
            subject: None,
            files: vec![],
            recipients: vec![],
            is_offline: false,
            writing: None,
            sheet,
            menu,
            attached: None,
            below: px(0.),
        }
    }

    pub fn follow(
        &mut self,
        subject: Option<Subject>,
        files: Vec<Arc<File>>,
        (recipients, is_offline): (Vec<Recipient>, bool),
        cx: &mut Context<Self>,
    ) {
        self.subject = subject;
        self.files = files;
        self.recipients = recipients;
        self.is_offline = is_offline;
        self.refresh(cx);
    }

    pub fn set_below(&mut self, below: Pixels, cx: &mut Context<Self>) {
        if self.below != below {
            self.below = below;
            cx.notify();
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let attached = self.subject.as_ref().and_then(|subject| {
            Some(Attached {
                key: subject.key.clone(),
                attachment: self.attachment(subject, cx)?,
            })
        });
        if self.attached != attached {
            self.attached.clone_from(&attached);
            cx.emit(CommentsEvent::Attached(attached));
        }
        cx.notify();
    }

    fn attachment(&self, subject: &Subject, cx: &Context<Self>) -> Option<ReviewAttachment> {
        let comments = self.reviews.read(cx).comments(&subject.key);
        attachment(
            &subject.about,
            comments,
            self.files.iter().map(|file| &**file),
        )
    }

    fn key(&self) -> Option<Key> {
        self.subject.as_ref().map(|subject| subject.key.clone())
    }

    fn editor<'a>(&self, cx: &'a gpui::App) -> Option<&'a Editor> {
        let subject = self.subject.as_ref()?;
        self.reviews.read(cx).editor(&subject.key, self.shows)
    }

    /// Does something with the comments that are shown.
    fn with_reviews(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Reviews, &Key, Shows, &mut Context<Reviews>),
    ) {
        if let Some(key) = self.key() {
            let shows = self.shows;
            self.reviews
                .update(cx, |reviews, cx| act(reviews, &key, shows, cx));
        }
    }

    pub fn start(&mut self, spot: Spot, cx: &mut Context<Self>) {
        self.with_reviews(cx, |reviews, key, shows, cx| {
            reviews.start(key, shows, spot, cx);
        });
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.with_reviews(cx, |reviews, key, shows, cx| reviews.cancel(key, shows, cx));
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.with_reviews(cx, |reviews, key, shows, cx| reviews.save(key, shows, cx));
    }

    /// Makes the field for the comment that is written, or takes it away. This has to come before the page is drawn.
    pub fn prepare(&mut self, is_compact: bool, window: &mut Window, cx: &mut Context<Self>) {
        let place = self
            .editor(cx)
            .zip(self.key())
            .map(|(editor, key)| WritingPlace {
                key,
                spot: editor.spot.clone(),
                comment: editor.comment.clone(),
                in_sheet: is_compact,
            });
        if self.writing.as_ref().map(|writing| &writing.place) == place.as_ref() {
            return;
        }
        let was_in_sheet = self
            .writing
            .take()
            .is_some_and(|writing| writing.place.in_sheet);
        let Some(place) = place else {
            if was_in_sheet {
                let sheet = self.sheet.clone();
                window.defer(cx, move |window, cx| {
                    sheet.update(cx, |sheet, cx| sheet.hide(window, cx));
                });
            }
            return;
        };
        let text = self.editor(cx).map(|editor| editor.text.clone());
        let field = self.field(is_compact, &text.unwrap_or_default(), window, cx);
        if is_compact {
            let below = sheet::subtitle(&place.spot);
            let sheet = self.sheet.clone();
            window.defer(cx, move |window, cx| {
                sheet.update(cx, |sheet, cx| {
                    sheet.set_subtitle(below, cx);
                    sheet.open(window, cx);
                });
            });
        } else {
            let focus = field.focus_handle(cx);
            window.defer(cx, move |window, cx| focus.focus(window, cx));
        }
        self.writing = Some(Writing {
            place,
            _changed: cx.subscribe(&field, |comments, field, event, cx| match event {
                TextFieldEvent::Changed => {
                    let text = field.read(cx).text().to_owned();
                    comments.with_reviews(cx, |reviews, key, shows, cx| {
                        reviews.write(key, shows, &text, cx);
                    });
                }
                TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
                _ => {}
            }),
            field,
        });
    }

    fn field(
        &self,
        in_sheet: bool,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextField> {
        let sizes = cx.theme().font_sizes;
        let (name, height) = if in_sheet {
            (names::SHEET_INPUT, (sizes.base * 1.4).round() * SHEET_ROWS)
        } else {
            (names::EDITOR_INPUT, sizes.content * 1.4 * INLINE_ROWS)
        };
        let kind = Kind::Lines {
            least: height,
            most: height,
        };
        let own = cx.weak_entity();
        cx.new(|cx| {
            let mut field = TextField::new(name, "Review comment", kind, window, cx)
                .clear_placeholder()
                .on_key(move |key, _, cx| {
                    let held = key.modifiers;
                    let saves =
                        key.key == "enter" && !held.shift && (held.platform || held.control);
                    let cancels = key.key == "escape";
                    if in_sheet || !(saves || cancels) {
                        return false;
                    }
                    // The field is not in use, but its owner can't change while this one is.
                    let own = own.clone();
                    cx.defer(move |cx| {
                        // The panel may be gone by then.
                        let _ = own.update(cx, |comments, cx| match cancels {
                            true => comments.cancel(cx),
                            false => comments.save(cx),
                        });
                    });
                    true
                });
            field.set_placeholder("Leave a comment", cx);
            field.set_text(text, window, cx);
            // As in a browser, whose fields begin at the start of their text.
            field.select(0..0, window, cx);
            field
        })
    }

    /// What the page draws below its lines. None if nobody can write there.
    pub fn notes(&self, is_compact: bool, cx: &mut Context<Self>) -> Option<Notes> {
        let subject = self.subject.as_ref()?;
        let comments = self.reviews.read(cx).comments(&subject.key);
        let editor = self.editor(cx).filter(|_| !is_compact);
        let spots = comments.iter().map(|comment| &comment.spot);
        let spots = spots.chain(editor.map(|editor| &editor.spot));
        let rooms = spots.map(|spot| {
            let here = comments.iter().filter(|comment| comment.spot == *spot);
            let editor = editor.filter(|editor| editor.spot == *spot);
            (spot.clone(), thread::height(here, editor))
        });
        let rooms: Rooms = rooms.collect();
        let own = cx.entity();
        Some(Notes {
            rooms,
            draw: Rc::new(move |spot, window, cx| {
                own.update(cx, |comments, cx| comments.thread(spot, window, cx))
            }),
        })
    }
}
