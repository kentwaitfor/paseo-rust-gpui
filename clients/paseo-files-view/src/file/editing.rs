//! Reads and saves a file while somebody writes in it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Context, PromptButton, PromptLevel, Task, Window};
use paseo_files::Draft;
use paseo_files::draft::{
    Contents, News, NotRead, NotWritten, Over, PAUSE, Status, Version, Wish, Write,
};

use super::{Body, FileEvent, FileView, Text};

/// Where the file is. It belongs to the owner, because a view may be gone before everything is saved.
pub trait Disk: 'static {
    fn read(&self, cx: &mut App) -> Task<Result<Contents, NotRead>>;

    /// Writes only over the version that it is told. The text is the whole file.
    fn write(&self, write: Write, cx: &mut App) -> Task<Result<Version, NotWritten>>;
}

/// What the view leaves behind.
#[derive(Default)]
struct Rest {
    is_writing: bool,
    /// What is written as soon as the disk has answered.
    write: Option<Write>,
}

pub(super) struct Editing {
    pub(super) draft: Draft,
    disk: Rc<dyn Disk>,
    rest: Rc<RefCell<Rest>>,
    waiting: Option<Task<()>>,
}

impl Editing {
    fn new(disk: Rc<dyn Disk>) -> Self {
        Self {
            draft: Draft::open(),
            disk,
            rest: Rc::default(),
            waiting: None,
        }
    }

    /// Saves what is not saved yet, because the view closes.
    fn finish(self, cx: &mut App) {
        let Some(write) = self.draft.rest() else {
            return;
        };
        let mut rest = self.rest.borrow_mut();
        if rest.is_writing {
            rest.write = Some(write);
        } else {
            self.disk.write(write, cx).detach();
        }
    }
}

impl FileView {
    pub(super) fn draft(&self) -> Option<&Draft> {
        self.editing.as_ref().map(|editing| &editing.draft)
    }

    /// Whether there is something that is not saved yet, so that a tab asks before it closes.
    pub fn is_modified(&self) -> bool {
        self.draft().is_some_and(Draft::is_modified)
    }

    /// Nothing is saved from now on, while the person is asked whether to give up what is not saved.
    pub fn hold(&mut self, cx: &mut Context<Self>) {
        self.change(Draft::hold, cx);
    }

    /// They want to keep it.
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.change(Draft::let_go, cx);
    }

    /// They don't. The view has to be closed after this.
    pub fn discard(&mut self) {
        self.editing = None;
        self.body = Body::Nothing;
    }

    /// What happened to the file while it is open.
    pub fn tell_news(&mut self, news: News, cx: &mut Context<Self>) {
        self.change(|draft| draft.hear(news), cx);
    }

    pub(super) fn start_editing(&mut self, disk: Rc<dyn Disk>, cx: &mut Context<Self>) {
        self.editing = Some(Editing::new(disk));
        self.follow_draft(cx);
    }

    pub(super) fn finish_editing(&mut self, cx: &mut App) {
        if let Some(editing) = self.editing.take() {
            editing.finish(cx);
        }
    }

    /// Changes the draft, and does what it wants then.
    pub(super) fn change(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        change(&mut editing.draft);
        self.follow_draft(cx);
    }

    fn follow_draft(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        for wish in editing.draft.take_wishes() {
            match wish {
                Wish::Read(reading) => {
                    let answer = editing.disk.read(cx);
                    cx.spawn(async move |view, cx| {
                        let answer = answer.await;
                        // It may be closed by then.
                        let _ = view.update(cx, |view, cx| {
                            view.change(|draft| draft.read(reading, answer), cx);
                        });
                    })
                    .detach();
                }
                Wish::Write(write) => {
                    write_to(&editing.disk, &editing.rest, write, cx);
                }
                Wish::Wait => {
                    editing.waiting = Some(cx.spawn(async move |view, cx| {
                        cx.background_executor().timer(PAUSE).await;
                        let _ = view.update(cx, |view, cx| view.change(Draft::save, cx));
                    }));
                }
                Wish::StopWaiting => editing.waiting = None,
            }
        }
        if editing.draft.is_open() {
            let whole = editing.draft.text().clone();
            match &mut self.body {
                Body::Text(text) if text.whole == whole => {}
                Body::Text(text) => {
                    text.set(whole);
                    self.fill(cx);
                }
                _ => {
                    self.body = Body::Text(Text::new(whole));
                    self.fill(cx);
                }
            }
        }
        cx.notify();
    }

    /// The person changed the text in the editor.
    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        let Body::Text(Text {
            source: Some((source, _)),
            ..
        }) = &self.body
        else {
            return;
        };
        let source = source.clone();
        let source = source.read(cx).text().to_owned();
        if let Some(editing) = &mut self.editing {
            editing.draft.edit(&source);
            if let Body::Text(text) = &mut self.body {
                // The editor has it already, and the preview gets it when it is shown.
                text.set(editing.draft.text().clone());
            }
        }
        self.follow_draft(cx);
    }

    pub(super) fn retry(&mut self, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            self.change(Draft::reload, cx);
        } else {
            cx.emit(FileEvent::Retry);
        }
    }

    /// Takes what is on the disk, and asks before if something is lost by that.
    pub(super) fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_modified() {
            self.change(Draft::reload, cx);
            return;
        }
        let answers = [PromptButton::ok("Reload"), PromptButton::cancel("Cancel")];
        let answer = window.prompt(
            PromptLevel::Warning,
            "Reload from disk?",
            Some("Your local changes will be lost."),
            &answers,
            cx,
        );
        cx.spawn(async move |view, cx| {
            if answer.await == Ok(0) {
                let _ = view.update(cx, |view, cx| view.change(Draft::reload, cx));
            }
        })
        .detach();
    }

    pub(super) fn status(&self) -> Option<&Status> {
        self.draft().map(Draft::status)
    }
}

fn write_to(
    disk: &Rc<dyn Disk>,
    rest: &Rc<RefCell<Rest>>,
    write: Write,
    cx: &mut Context<FileView>,
) {
    rest.borrow_mut().is_writing = true;
    let (disk, rest) = (disk.clone(), rest.clone());
    let answer = disk.write(write, cx);
    cx.spawn(async move |view, cx| {
        let answer = answer.await;
        rest.borrow_mut().is_writing = false;
        let last = rest.borrow_mut().write.take();
        // There is only one if the view was closed meanwhile.
        let Some(mut last) = last else {
            let _ = view.update(cx, |view, cx| {
                view.change(|draft| draft.written(answer), cx);
            });
            return;
        };
        match answer {
            Ok(version) => last.over = Over::Version(version),
            Err(NotWritten::Failed(_)) => {}
            Err(NotWritten::Changed | NotWritten::Deleted) => return,
        }
        let _ = cx.update(|cx| disk.write(last, cx)).await;
    })
    .detach();
}
