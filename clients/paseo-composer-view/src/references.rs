//! The issues and pull requests that go with a message: a list to pick them from, and those whose
//! links are in the text.

use std::collections::BTreeSet;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{BackgroundExecutor, Context, Entity, EventEmitter, Subscription, Task, Window};
use paseo_client::references::{Found, Kind, Reference};
use paseo_git_actions::Forge;
use paseo_references::{Follow, REST, Searches, Seen, Timer, references};
use paseo_ui::icon::Icon;
use paseo_ui::picker::{Choice, Finds, Opens, Picker, PickerEvent, Searched};

use crate::names;

const SEARCHING: &str = "Searching...";
const NOTHING: &str = "No results found.";

/// The repository that the message is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Repository {
    /// Tells the daemon from others.
    pub host: String,
    pub folder: String,
    pub remote: Option<String>,
    /// Where it is hosted, such as "gitlab", if the daemon said that.
    pub forge: Option<String>,
    pub is_connected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ReferenceEvent {
    /// Search for this text, and tell [`References::answered`] what came of it.
    Search(String),
    /// These go with the message now, because the text has links to them.
    Attach(Vec<Found>),
    /// The text has a link to one more change request.
    Linked,
    /// The user picked it, so it goes with the message now.
    Add(Box<Found>),
    /// The user picked what went with the message already, so it does not any more.
    Remove(Reference),
}

/// Knows what was found in the repository of one message.
pub struct References {
    repository: Repository,
    linked: Vec<Reference>,
    attached: BTreeSet<Reference>,
    follow: Follow,
    /// Links that wait for the same search as others.
    asked: Vec<Reference>,
    searches: Searches,
    picker: Entity<Picker<Reference>>,
    /// What is in the search of the list.
    sought: String,
    rest: Option<Task<()>>,
    clock: Box<dyn Fn() -> Duration>,
    _heard: [Subscription; 2],
}

impl EventEmitter<ReferenceEvent> for References {}

/// Counts from now.
fn clock(executor: BackgroundExecutor) -> Box<dyn Fn() -> Duration> {
    let start = executor.now();
    Box::new(move || executor.now() - start)
}

/// "Search issues and PRs...", and what is above the list on a phone.
fn wording(forge: &Forge) -> (String, String) {
    let noun = forge.noun();
    (
        format!("Search issues and {noun}s..."),
        format!("Attach issue or {noun}"),
    )
}

fn choice(found: &Found, is_checked: bool) -> Choice<Reference> {
    let (sign, icon) = match found.kind {
        Kind::Issue => ('#', Icon::CircleDot),
        Kind::ChangeRequest => {
            let forge = Forge::new(found.forge.as_deref());
            (forge.sign(), Icon::GitPullRequest)
        }
    };
    let label = format!("{sign}{} {}", found.number, found.title);
    let choice = Choice::new(found.reference(), label);
    choice.quiet_icon(icon).checked(is_checked)
}

impl References {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let picker = cx.new(|cx| {
            let (search, title) = wording(&Forge::default());
            Picker::new(names::REFERENCES, title, Opens::Above, cx).search(search, Finds::Elsewhere)
        });
        Self {
            _heard: [
                cx.subscribe(&picker, Self::hear_picker),
                cx.subscribe(&picker, |own, _, Searched(text), cx| {
                    own.sought.clone_from(text);
                    own.seek(cx);
                }),
            ],
            repository: Repository::default(),
            linked: vec![],
            attached: BTreeSet::new(),
            follow: Follow::default(),
            asked: vec![],
            searches: Searches::default(),
            picker,
            sought: String::new(),
            rest: None,
            clock: clock(cx.background_executor().clone()),
        }
    }

    /// The list. It opens at whatever it is in.
    pub const fn picker(&self) -> &Entity<Picker<Reference>> {
        &self.picker
    }

    pub fn open(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker.update(cx, |picker, cx| picker.open(window, cx));
    }

    /// Whether something can still be attached because of a link.
    pub fn is_busy(&self) -> bool {
        self.follow.is_busy()
    }

    pub fn show(&mut self, repository: Repository, text: &str, cx: &mut Context<Self>) {
        if self.repository == repository {
            return;
        }
        if (&self.repository.host, &self.repository.folder)
            != (&repository.host, &repository.folder)
        {
            self.searches = Searches::default();
            self.asked.clear();
        }
        if self.repository.forge != repository.forge {
            let (search, title) = wording(&Forge::new(repository.forge.as_deref()));
            self.picker.update(cx, |picker, _| {
                picker.set_search(Some((search.into(), Finds::Elsewhere)));
                picker.set_title(title);
            });
        }
        self.repository = repository;
        self.read(text, cx);
        self.look(cx);
        self.seek(cx);
    }

    /// The user wrote something, or something else goes with the message.
    pub fn changed(
        &mut self,
        text: &str,
        attached: impl IntoIterator<Item = Reference>,
        cx: &mut Context<Self>,
    ) {
        self.read(text, cx);
        self.attached = attached.into_iter().collect();
        self.look(cx);
        self.fill(cx);
    }

    fn read(&mut self, text: &str, cx: &mut Context<Self>) {
        let linked = references(text, self.repository.remote.as_deref());
        let is_new =
            |one: &Reference| one.kind == Kind::ChangeRequest && !self.linked.contains(one);
        if linked.iter().any(is_new) {
            cx.emit(ReferenceEvent::Linked);
        }
        self.linked = linked;
    }

    /// The user took this away, so a link does not bring it back.
    pub fn refuse(&mut self, reference: Reference) {
        self.follow.refuse(reference);
    }

    /// `None` if the search failed.
    pub fn answered(&mut self, text: &str, found: Option<Vec<Found>>, cx: &mut Context<Self>) {
        self.searches.answered(text, found, (self.clock)());
        self.settle(cx);
        self.fill(cx);
        cx.notify();
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let Repository {
            host,
            folder,
            remote,
            is_connected,
            ..
        } = self.repository.clone();
        let step = self.follow.look(Seen {
            host,
            folder,
            remote,
            is_connected,
            linked: self.linked.clone(),
            attached: self.attached.clone(),
        });
        match step.timer {
            Timer::Same => {}
            Timer::Stop => self.rest = None,
            Timer::Start => {
                self.rest = Some(cx.spawn(async move |own, cx| {
                    cx.background_executor().timer(REST).await;
                    // The message may be gone by then.
                    let _ = own.update(cx, Self::look_up);
                }));
            }
        }
        Self::attach(step.attach, cx);
    }

    fn attach(found: Vec<Found>, cx: &mut Context<Self>) {
        if !found.is_empty() {
            cx.emit(ReferenceEvent::Attach(found));
        }
    }

    fn look_up(&mut self, cx: &mut Context<Self>) {
        for reference in self.follow.begin() {
            self.search(&reference.number.to_string(), cx);
            if !self.asked.contains(&reference) {
                self.asked.push(reference);
            }
        }
        // Some may be known already.
        self.settle(cx);
        self.fill(cx);
        cx.notify();
    }

    fn search(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.searches.want(text, (self.clock)()) {
            cx.emit(ReferenceEvent::Search(text.trim().to_owned()));
        }
    }

    /// Tells what came of the searches for links that are done.
    fn settle(&mut self, cx: &mut Context<Self>) {
        let mut attach = vec![];
        for reference in std::mem::take(&mut self.asked) {
            let look = self.searches.look(&reference.number.to_string());
            if look.is_running {
                self.asked.push(reference);
            } else {
                attach.extend(self.follow.answer(reference, look.found));
            }
        }
        Self::attach(attach, cx);
    }

    /// Searches for what the user typed into the list.
    fn seek(&mut self, cx: &mut Context<Self>) {
        let has_folder = !self.repository.folder.trim().is_empty();
        if self.picker.read(cx).is_open() && self.repository.is_connected && has_folder {
            let sought = self.sought.clone();
            self.search(&sought, cx);
        }
        self.fill(cx);
    }

    fn fill(&self, cx: &mut Context<Self>) {
        let look = self.searches.look(&self.sought);
        let choices = look.found.iter();
        let choices = choices.map(|one| choice(one, self.attached.contains(&one.reference())));
        let choices = choices.collect();
        let nothing = if look.is_running { SEARCHING } else { NOTHING };
        self.picker.update(cx, |picker, cx| {
            picker.set_nothing_found(nothing, cx);
            picker.show(choices, None, cx);
            picker.set_searching(look.is_running, cx);
        });
    }

    fn hear_picker(
        &mut self,
        _: Entity<Picker<Reference>>,
        event: &PickerEvent<Reference>,
        cx: &mut Context<Self>,
    ) {
        match event {
            PickerEvent::Opened => {
                self.sought.clear();
                self.seek(cx);
            }
            PickerEvent::Picked(reference) if self.attached.contains(reference) => {
                self.refuse(*reference);
                cx.emit(ReferenceEvent::Remove(*reference));
            }
            PickerEvent::Picked(reference) => {
                let found = self.searches.look(&self.sought).found.iter();
                if let Some(found) = found.clone().find(|one| one.reference() == *reference) {
                    cx.emit(ReferenceEvent::Add(Box::new(found.clone())));
                }
            }
            PickerEvent::Closed => {}
        }
        cx.notify();
    }
}
