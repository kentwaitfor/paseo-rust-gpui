//! A chat that a person can read.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, App, AvailableSpace, Bounds, Context, Div, Entity,
    EventEmitter, FocusHandle, Focusable, FollowMode, KeyDownEvent, ListAlignment, ListOffset,
    ListState, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role,
    ScrollEvent, SharedString, Stateful, Subscription, Task, Window, canvas, container_query, div,
    list, point, px,
};
use jiff::Zoned;
use paseo_attachments::Entry;
use paseo_attachments_view::{Album, Large};
use paseo_chat::find::Run;
use paseo_chat::{
    Approval, Around, Asks, Display, Footer, Item, LiveTurn, Older, Placed, Reach, Seen, Shown,
    Status, show,
};
use paseo_client::chat::{Content, Place, Prompt as Written, Row, Time};
use paseo_client::chats::{Activity, Load, OpenChat};
use paseo_client::directory::OpenTurn;
use paseo_client::time::Moment;
use paseo_content::links::{Address, FileTarget, Lead, Lines, Search as FileSearch};
use paseo_content::markdown::prepare::Growth;
use paseo_protocol::{AgentMessageSender, AgentPermissionResponse, AgentRewindMode};
use paseo_ui::content::{Followed, Press, selectable};
use paseo_ui::control::{self, Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::leaving;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::pill;
use paseo_ui::scrollbar::{Bar, track};
use paseo_ui::theme::{self, ActiveTheme, FontSizes, radius};
use paseo_ui::toast::{self, Toast};

use crate::approval::{Card, Move, Progress};
use crate::attached::{self, Attached};
use crate::call_sheet::CallSheets;
use crate::edits::edits;
use crate::find::Search;
use crate::footer::{self, Clock};
use crate::fork::{Fork, ForkWish, Forks, TurnEnd};
use crate::known::Known;
use crate::message::{self, Prompt};
use crate::opened::{Fold, Opened};
use crate::outline::Outline;
use crate::question_form::QuestionForm;
use crate::reveal::Reveal;
use crate::rewind::Rewind;
use crate::row::Sides;
use crate::sender::Line;
use crate::texts::{Shelf, Texts, TextsEvent};
use crate::when::when;
use crate::work::{Wish, Work};
use crate::{names, notes, row, tasks, text};

/// So close to the end, the button that goes there is not needed.
const NEAR_END: Pixels = px(64.);
/// The space above the first row, where older ones are announced.
const START_SLOT: Pixels = px(32.);
const PADDING: Pixels = px(16.);
/// How far beyond the view rows are measured.
const OVERDRAW: Pixels = px(400.);
const FADE: Duration = Duration::from_millis(200);
const TO_END_SIZE: Pixels = px(48.);

/// What the client knows about a chat.
#[derive(Debug, Clone)]
pub struct Feed {
    pub open: Arc<OpenChat>,
    /// Of the rows, see [`Activity::in_chat`].
    pub activity: Activity,
    pub waits_for_permission: bool,
    /// What the agent asks the user.
    pub approvals: Vec<Approval>,
    pub known: Arc<Known>,
    /// How the agent can go back to an earlier message, see [`rewinds`](crate::rewinds).
    pub rewinds: Rc<[AgentRewindMode]>,
    /// Whether there is an outline beside the chat. The daemon has to know all prompts for it.
    pub has_outline: bool,
    pub forks: Forks,
    pub shows: Shows,
}

/// What the user chose to see of the agent's work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shows {
    pub display: Display,
    /// Thoughts stand for themselves then, and are open.
    pub thoughts: bool,
}

/// What the user wants.
#[derive(Debug, Clone)]
pub enum ChatEvent {
    /// The rows before the first one are needed.
    LoadOlder,
    /// The newest rows are needed, and not all pages before them.
    LoadEnd,
    /// A file or a folder. Its path is as the agent wrote it.
    OpenFile(FileTarget),
    /// As above, but the daemon has to look for the file first.
    OpenFound(FileSearch),
    /// The user may open this soon. Tell where it is with [`ChatView::found_file`].
    LookUp(FileSearch),
    /// A page on the web, or something in Paseo.
    OpenPage(String),
    /// The user wants to choose what to do with a link.
    LinkMenu {
        lead: Lead,
        url: String,
        at: Point<Pixels>,
    },
    /// A command such as `/review` goes into the message box.
    WriteCommand(String),
    /// The agent that wrote a message to this one.
    OpenAgent(AgentMessageSender),
    /// A picture, larger than it is in the chat.
    Enlarge(Large),
    /// The user answered an approval. Tell the result with [`ChatView::answered`].
    Answer {
        request: String,
        response: AgentPermissionResponse,
    },
    /// The agent goes back to before a message. Tell that it is over with [`ChatView::rewound`].
    Rewind {
        message: String,
        mode: AgentRewindMode,
        /// What the user wrote there.
        prompt: Box<Written>,
    },
    /// The daemon has to look for a text in all of the chat. Tell the answer with [`ChatView::found`].
    Search {
        run: Run,
        query: String,
        /// Where the page starts, if it is not the first one.
        cursor: Option<i64>,
    },
    /// All prompts of the chat are needed, also those that are not loaded. Tell them with [`ChatView::listed`].
    ListPrompts(u64),
    /// The rows around this place are needed.
    Jump(Place),
    /// Another agent goes on from here. Tell that it is over with [`ChatView::forked`].
    Fork(ForkWish),
}

pub struct ChatView {
    pub(crate) feed: Feed,
    pub(crate) rewind: Rewind,
    pub(crate) search: Search,
    pub(crate) reveal: Option<Reveal>,
    pub(crate) outline: Outline,
    pub(crate) fork: Fork,
    pub(crate) sheets: CallSheets,
    pub(crate) opened: Opened,
    /// Long prompts that show all of their text.
    long: HashSet<String>,
    pub(crate) shown: Shown,
    /// The turn that ran at the last look.
    live: Option<LiveTurn>,
    pub(crate) window: paseo_chat::Window,
    /// The first of the shown items that is in the list.
    first: usize,
    pub(crate) list: ListState,
    older: Older,
    asked: Asked,
    _patience: Option<Task<()>>,
    /// Somebody scrolled up since the last look.
    scrolled_up: bool,
    held: Option<Held>,
    /// Rows came in above the first one, which has to stay where it is.
    kept_down: Option<KeptDown>,
    to_end: ToEnd,
    /// How many returns to the end were over when the user wanted this one.
    returns: Option<u64>,
    /// Whether the window was as narrow as a phone when it was last drawn.
    is_compact: bool,
    /// How wide the rows were when they were last drawn.
    width: Pixels,
    /// What was beside them.
    sides: Sides,
    /// What the heights of the rows depend on.
    look: (FontSizes, Pixels),
    /// By the approvals.
    progress: HashMap<String, Progress>,
    forms: HashMap<String, (Entity<QuestionForm>, [Subscription; 2])>,
    pub(crate) texts: Entity<Texts>,
    pub(crate) album: Entity<Album>,
    clock: Clock,
    steady: Box<dyn Fn(&App) -> Duration>,
    pub(crate) focus: FocusHandle,
    /// Something floats over its end.
    has_bar: bool,
}

/// Older rows that the client was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Nothing,
    /// The client did not say that it loads them yet.
    Just,
    Loading,
}

/// Somebody holds the scrollbar.
#[derive(Debug, Clone, Copy)]
struct Held {
    from: Pixels,
    offset: Pixels,
}

/// An item of the list, and how far below the top of the view it starts.
#[derive(Debug, Clone, Copy)]
struct KeptDown {
    item: usize,
    by: Pixels,
}

/// The button that goes to the end of the chat.
enum ToEnd {
    Hidden,
    Shown,
    Leaving { _hide: Task<()> },
}

impl KeptDown {
    /// What is at the top of the view then.
    fn top(self, mut height: impl FnMut(usize) -> Pixels) -> ListOffset {
        let Self { mut item, mut by } = self;
        while by > px(0.) && item > 0 {
            item -= 1;
            by -= height(item);
        }
        ListOffset {
            item_ix: item,
            offset_in_item: (-by).max(px(0.)),
        }
    }
}

impl EventEmitter<ChatEvent> for ChatView {}

impl Focusable for ChatView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ChatView {
    /// `album` has the pictures of the user, and `clock` tells the time where they are.
    pub fn new(
        feed: Feed,
        album: Entity<Album>,
        clock: impl Fn(&App) -> Zoned + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let list = ListState::new(2, ListAlignment::Top, OVERDRAW).measure_all();
        list.set_follow_mode(FollowMode::Tail);
        let opened = cx.background_executor().now();
        let texts = cx.new(|cx| Texts::new(album.clone(), cx));
        cx.subscribe(&texts, Self::hear_texts).detach();
        theme::on_change(cx, Self::follow_look).detach();
        let theme = cx.theme();
        let look = (theme.font_sizes, theme.content_width);
        let rows = &feed.open.chat.rows;
        let has_rows = !rows.settled.is_empty() || !rows.live.is_empty();
        let mut view = Self {
            older: Older::new(feed.open.is_synced || has_rows),
            feed,
            rewind: Rewind::new(cx),
            search: Search::new(),
            reveal: None,
            outline: Outline::new(cx),
            fork: Fork::new(cx),
            sheets: CallSheets::new(cx),
            opened: Opened::default(),
            long: HashSet::new(),
            shown: Shown::default(),
            live: None,
            window: paseo_chat::Window::default(),
            first: 0,
            list,
            asked: Asked::Nothing,
            _patience: None,
            scrolled_up: false,
            held: None,
            kept_down: None,
            to_end: ToEnd::Hidden,
            returns: None,
            is_compact: false,
            width: px(0.),
            sides: Sides::PLAIN,
            look,
            progress: HashMap::new(),
            forms: HashMap::new(),
            texts,
            album,
            clock: Rc::new(clock),
            steady: Box::new(move |cx| cx.background_executor().now() - opened),
            focus: cx.focus_handle(),
            has_bar: false,
        };
        view.look_again();
        view.live = view.shown.live_turn.clone();
        view
    }

    /// Rows that are out of view have other heights now, too.
    fn follow_look(&mut self, cx: &mut Context<Self>) {
        let theme = cx.theme();
        let look = (theme.font_sizes, theme.content_width);
        if self.look != look {
            self.look = look;
            self.list.remeasure();
        }
    }

    /// Leaves room for what floats over the end of the chat, as high as one [pill].
    pub fn below_a_bar(mut self) -> Self {
        self.has_bar = true;
        self
    }

    /// Says whether something floats over the end of the chat now. See [`Self::below_a_bar`].
    pub fn set_bar(&mut self, has_bar: bool, cx: &mut Context<Self>) {
        if self.has_bar != has_bar {
            self.has_bar = has_bar;
            self.end_changed(cx);
        }
    }

    /// Shows what is new.
    pub fn show(&mut self, feed: Feed, cx: &mut Context<Self>) {
        let had = self.reach().first;
        let shows = self.feed.shows;
        self.feed = feed;
        self.forget_approvals();
        self.look_again();
        self.keep_open();
        if self.feed.shows != shows {
            // A thought that stays can have another height.
            self.list.remeasure();
        }
        let came = match (&self.feed.open.older, self.asked) {
            (_, Asked::Nothing) => None,
            (Load::Loading, _) => {
                self.asked = Asked::Loading;
                None
            }
            (Load::Failed(_), Asked::Loading) => Some(false),
            (Load::Idle, Asked::Loading) => Some(true),
            (_, Asked::Just) => (self.reach().first != had).then_some(true),
        };
        if let Some(came) = came {
            self.asked = Asked::Nothing;
            let asks = self.older.loaded(came, self.seen().as_ref(), self.now(cx));
            self.follow_older(asks, cx);
        }
        self.find_in_new(cx);
        self.outline.is_stale = true;
        self.go_on_with_jump(cx);
        self.go_on_to_end(cx);
        cx.notify();
    }

    /// The daemon took an answer, or it did not get there.
    pub fn answered(&mut self, request: &str, is_ok: bool, cx: &mut Context<Self>) {
        if let Some(progress) = self.progress.get_mut(request) {
            progress.is_answering = false;
        }
        if let Some((form, _)) = self.forms.get(request) {
            form.update(cx, |form, cx| form.answered(is_ok, cx));
        }
        self.end_changed(cx);
    }

    /// Tells the texts which rows there are, each of them once.
    fn arrange_texts(&self, cx: &mut Context<Self>) {
        fn of(row: &Row) -> (&str, Option<Time>) {
            (&row.id, Some(row.time))
        }
        let rows = self.rows().iter().flat_map(|row| match &row.item {
            Item::Group(group) => group.calls.iter().map(|call| of(call)).collect(),
            Item::Row(row) => vec![of(row)],
            Item::Message(message) => vec![(message.id.as_str(), Some(message.time))],
            Item::Folded(_) => vec![],
        });
        let approvals = self
            .feed
            .approvals
            .iter()
            .map(|own| (own.id.as_str(), None));
        let mut seen = HashSet::new();
        let ids: Vec<_> = rows
            .chain(approvals)
            .filter(|(id, _)| seen.insert(*id))
            .collect();
        let known = &self.feed.known;
        self.texts.update(cx, |texts, _| {
            texts.set_folder(known.folder.as_deref());
            texts.set_commands(&known.commands);
            texts.arrange(&ids);
        });
    }

    fn hear_texts(&mut self, _: Entity<Texts>, event: &TextsEvent, cx: &mut Context<Self>) {
        match event {
            TextsEvent::Resized(id) => {
                let has = |row: &Placed| match &row.item {
                    Item::Group(group) => group.calls.iter().any(|call| *call.id == **id),
                    item => item.id() == id.as_str(),
                };
                if let Some(at) = self.rows().iter().position(has) {
                    self.list.remeasure_items(at + 1..at + 2);
                    cx.notify();
                }
            }
            TextsEvent::Followed(followed, Press::Click { .. }) => self.follow(followed, cx),
            TextsEvent::LookUp(search) => cx.emit(ChatEvent::LookUp(search.clone())),
            TextsEvent::Command(command) => cx.emit(ChatEvent::WriteCommand(command.clone())),
            TextsEvent::Followed(followed, Press::Menu(at)) => {
                let lead = self.texts.read(cx).lead(followed);
                let (url, at) = (followed.url.clone(), *at);
                cx.emit(ChatEvent::LinkMenu { lead, url, at });
            }
            TextsEvent::Enlarge(picture) => cx.emit(ChatEvent::Enlarge(picture.clone().into())),
        }
    }

    fn follow(&self, followed: &Followed, cx: &mut Context<Self>) {
        match self.texts.read(cx).lead(followed) {
            Lead::File(file) => cx.emit(ChatEvent::OpenFile(file)),
            Lead::LookFor(search) => cx.emit(ChatEvent::OpenFound(search)),
            Lead::Outside => match Address::of(&followed.url) {
                Address::Web(url) | Address::Internal { url, .. } => {
                    cx.emit(ChatEvent::OpenPage(url))
                }
                Address::Program { url, .. } => {
                    // It never leads to a place in Paseo.
                    let _ = leaving::open(&url, cx);
                }
                Address::Blocked | Address::None => {}
            },
            Lead::Nowhere => {}
        }
    }

    /// Where the agent works. The paths that it writes start there.
    pub fn folder(&self) -> Option<&str> {
        self.feed.known.folder.as_deref()
    }

    /// The daemon has found what a [`ChatEvent::LookUp`] asked for, at this path of the folder.
    pub fn found_file(&mut self, search: &FileSearch, path: String, cx: &mut Context<Self>) {
        self.texts
            .update(cx, |texts, _| texts.add_found(search, path));
        cx.notify();
    }

    fn forget_approvals(&mut self) {
        let approvals = &self.feed.approvals;
        let waits = |id: &String| approvals.iter().any(|own| own.id == *id);
        self.progress.retain(|id, _| waits(id));
        self.forms.retain(|id, _| waits(id));
    }

    /// What is below the last row has another height now.
    fn end_changed(&self, cx: &mut Context<Self>) {
        let end = self.rows().len() + 1;
        self.list.remeasure_items(end..end + 1);
        cx.notify();
    }

    fn make_forms(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for Approval { id, asks } in &self.feed.approvals {
            let Asks::Answers(questions) = asks else {
                continue;
            };
            let own = self.forms.get(id);
            if own.is_some_and(|(form, _)| form.read(cx).asks(questions)) {
                continue;
            }
            let shelf = self.shelf(id);
            let form =
                cx.new(|cx| QuestionForm::new(id.clone(), shelf, questions.clone(), window, cx));
            let request = id.clone();
            let heard = [
                cx.observe(&form, |view, _, cx| view.end_changed(cx)),
                cx.subscribe(&form, move |_, _, response, cx| {
                    cx.emit(ChatEvent::Answer {
                        request: request.clone(),
                        response: response.clone(),
                    });
                }),
            ];
            self.forms.insert(id.clone(), (form, heard));
        }
    }

    fn shelf(&self, id: &str) -> Shelf {
        Shelf {
            texts: self.texts.clone(),
            row: SharedString::from(id),
        }
    }

    fn answer(&mut self, request: &str, what: Move, cx: &mut Context<Self>) {
        let progress = self.progress.entry(request.to_owned()).or_default();
        match what {
            Move::Toggle => {
                progress.is_closed = !progress.is_closed;
                self.list.pause_following_tail();
            }
            Move::Choose(_) if progress.is_answering => return,
            Move::Choose(action) => {
                let response = action.response();
                progress.chosen = Some(action.id);
                progress.is_answering = true;
                cx.emit(ChatEvent::Answer {
                    request: request.to_owned(),
                    response,
                });
            }
        }
        self.end_changed(cx);
    }

    /// Goes to the end and stays there while more comes in.
    pub fn go_to_end(&mut self, cx: &mut Context<Self>) {
        self.list.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// The user wants to see the end. If newer pages follow, it has to be loaded first.
    fn return_to_end(&mut self, cx: &mut Context<Self>) {
        if !self.feed.open.has_newer {
            return self.go_to_end(cx);
        }
        self.returns = Some(self.feed.open.ended_returns);
        cx.emit(ChatEvent::LoadEnd);
    }

    fn go_on_to_end(&mut self, cx: &mut Context<Self>) {
        let ended = self.feed.open.ended_returns;
        if self.returns.take_if(|before| ended > *before).is_none() {
            return;
        }
        match self.feed.open.newest {
            Load::Failed(_) => tell_of_failure(cx),
            Load::Idle | Load::Loading => self.go_to_end(cx),
        }
    }

    /// Opens the row with this ID, if it is closed.
    pub fn open(&mut self, id: &str, cx: &mut Context<Self>) {
        let own = |fold: &Fold| self.rows().iter().any(|row| holds(&row.item, fold));
        let starts_open = self.starts_open(id);
        let id = || id.to_owned();
        let folds = [
            Fold::Group(id()),
            Fold::Turn(id()),
            Fold::Call {
                id: id(),
                is_alone: true,
                starts_open,
            },
            Fold::Row(id()),
        ];
        let fold = folds.into_iter().find(own);
        if let Some(fold) = fold.filter(|fold| !self.opened.has(fold)) {
            self.toggle(fold, cx);
        }
    }

    /// Whether this is a thought, and the user wants to see all of them.
    fn starts_open(&self, id: &str) -> bool {
        let is_it = |row: &Placed| matches!(&row.item, Item::Row(row) if row.id == id && matches!(row.content, Content::Thought(_)));
        self.feed.shows.thoughts && self.rows().iter().any(is_it)
    }

    pub(crate) fn rows(&self) -> &[Placed] {
        &self.shown.placed[self.first..]
    }

    /// Decides anew what there is to see. What stays keeps its place on the screen.
    pub(crate) fn look_again(&mut self) {
        let activity = &self.feed.activity;
        let turn = activity
            .is_working
            .then(|| activity.turn.clone().unwrap_or_default());
        let shown = show(&self.feed.open.chat.rows, &self.around(turn.as_ref()));
        let start = self.window.start(&shown.placed[..shown.settled]);
        let new = &shown.placed[start..];

        let old = self.rows();
        let ids = |rows: &[Placed]| -> Vec<String> {
            rows.iter().map(|row| row.item.id().to_owned()).collect()
        };
        let (old_ids, new_ids) = (ids(old), ids(new));
        let changes = edits(&strs(&old_ids), &strs(&new_ids));
        // The row at the top can be one that another one stands for now.
        let at_top = self.list.logical_scroll_top();
        let top = at_top.item_ix.checked_sub(1);
        let top = top.and_then(|top| old_ids.get(top));
        let gone = top.filter(|top| !new_ids.contains(top));
        let host = gone.and_then(|gone| shown.stand_in(gone));
        let host = host.and_then(|host| new_ids.iter().position(|id| *id == host));

        let changed: Vec<_> = {
            let old: std::collections::HashMap<_, _> =
                old.iter().map(|row| (row.item.id(), row)).collect();
            let is_same = |row: &Placed| old.get(row.item.id()).is_some_and(|old| *old == row);
            let changed = new.iter().enumerate().filter(|(_, row)| !is_same(row));
            changed.map(|(at, _)| at + 1).collect()
        };
        // The first row that stays. The ones before it can have become one with older rows.
        let new_place = |id: &String| new_ids.iter().position(|new| new == id);
        let mut old_places = old_ids.iter().enumerate();
        let pushed = old_places
            .find_map(|(at, id)| Some((at, new_place(id)?)))
            .filter(|(_, new)| at_top.item_ix == 0 && *new > 0)
            .map(|(old, new)| (new, self.below_top(old + 1, at_top.offset_in_item)));
        for edit in changes {
            self.list
                .splice(edit.old.start + 1..edit.old.end + 1, edit.new.len());
        }
        for at in changed {
            self.list.remeasure_items(at..at + 1);
        }
        let end = new_ids.len() + 1;
        self.list.remeasure_items(end..end + 1);
        if let Some(host) = host.filter(|_| !self.list.is_following_tail()) {
            self.list.scroll_to(ListOffset {
                item_ix: host + 1,
                offset_in_item: px(0.),
            });
        }
        // The list itself would keep the space above the rows in view, and not the rows.
        if let Some((at, by)) = pushed.filter(|_| !self.list.is_following_tail()) {
            self.kept_down = Some(KeptDown { item: at + 1, by });
        }
        (self.shown, self.first) = (shown, start);
    }

    /// How far an item is below the top of the list, which shows the space above the rows from
    /// `offset` on.
    fn below_top(&self, item: usize, offset: Pixels) -> Pixels {
        let top = self.list.viewport_bounds().top();
        let bounds = self.list.bounds_for_item(item);
        bounds.map_or(PADDING + START_SLOT - offset, |bounds| bounds.top() - top)
    }

    /// A turn that ends while somebody looks into one of its calls stays as it is.
    fn keep_open(&mut self) {
        let live = self.shown.live_turn.as_ref();
        let ended = self
            .live
            .take_if(|own| live.is_none_or(|live| live.host != own.host));
        self.live = live.cloned();
        let Some(ended) = ended else { return };
        let calls = ended.calls.iter().map(|call| call.id.as_str());
        if self.opened.looks_into(calls) && self.opened.kept.insert(ended.host) {
            self.look_again();
        }
    }

    fn around<'a>(&'a self, turn: Option<&'a OpenTurn>) -> Around<'a> {
        Around {
            display: self.feed.shows.display,
            shows_thoughts: self.feed.shows.thoughts,
            turn,
            waits_for_permission: self.feed.waits_for_permission,
            opened: &self.opened.turns,
            kept: &self.opened.kept,
        }
    }

    fn reach(&self) -> Reach {
        let coverage = self.feed.open.chat.coverage.as_ref();
        Reach {
            first: coverage.map(|coverage| Place {
                epoch: coverage.epoch.clone(),
                seq: coverage.start,
            }),
            hidden: self.first,
        }
    }

    pub(crate) fn now(&self, cx: &App) -> Moment {
        let steady = (self.steady)(cx);
        Moment {
            steady,
            wall: steady,
        }
    }

    /// How far the list is from its start, and how far it can go.
    pub(crate) fn offset(&self) -> (Pixels, Pixels) {
        let most = self.list.max_offset_for_scrollbar().y;
        let offset = -self.list.scroll_px_offset_for_scrollbar().y;
        (offset.clamp(px(0.), most), most)
    }

    fn is_near_end(&self) -> bool {
        let (offset, most) = self.offset();
        most - offset <= NEAR_END
    }

    fn seen(&self) -> Option<Seen> {
        if self.list.viewport_bounds().size.height <= px(0.) {
            return None;
        }
        let (offset, most) = self.offset();
        let open = &self.feed.open;
        Some(Seen {
            from_start: offset.into(),
            // The space around the rows does not count.
            is_underfilled: most < START_SLOT + PADDING * 2.,
            has_older: self.first > 0 || open.has_older,
            is_loading: open.older == Load::Loading,
            is_ready: open.is_synced && (!self.list.is_following_tail() || self.is_near_end()),
            reach: self.reach(),
        })
    }

    /// Runs after each drawing, when all sizes are known.
    fn drawn(&mut self, cx: &mut Context<Self>) {
        let (seen, now) = (self.seen(), self.now(cx));
        let before = (self.older.status(), self.older.is_visible());
        let asks = if std::mem::take(&mut self.scrolled_up) {
            self.older.scrolled_up(seen.as_ref(), now)
        } else if self.older.status() == Status::Settling {
            self.older.drawn(seen.as_ref(), now)
        } else {
            self.older.update(seen.as_ref(), now)
        };
        self.follow_older(asks, cx);
        if before != (self.older.status(), self.older.is_visible()) {
            cx.notify();
        }
        self.look_for_end(cx);
        self.follow_reveal(cx);
        self.follow_outline(cx);
    }

    fn look_for_end(&mut self, cx: &mut Context<Self>) {
        let is_wanted = !self.is_near_end() || self.feed.open.has_newer;
        self.to_end = match (&self.to_end, is_wanted) {
            (ToEnd::Shown, false) => {
                let wait = cx.background_executor().timer(FADE);
                ToEnd::Leaving {
                    _hide: cx.spawn(async move |view, cx| {
                        wait.await;
                        let _ = view.update(cx, |view, cx| {
                            view.to_end = ToEnd::Hidden;
                            cx.notify();
                        });
                    }),
                }
            }
            (ToEnd::Hidden | ToEnd::Leaving { .. }, true) => ToEnd::Shown,
            _ => return,
        };
        cx.notify();
    }

    /// Gets older rows, from what is there already or from the daemon.
    fn follow_older(&mut self, asks: bool, cx: &mut Context<Self>) {
        if asks {
            let settled = &self.shown.placed[..self.shown.settled];
            if self.window.widen(settled) {
                self.look_again();
                let more = self.older.loaded(true, self.seen().as_ref(), self.now(cx));
                debug_assert!(!more, "the rows have to be drawn first");
            } else {
                self.asked = Asked::Just;
                cx.emit(ChatEvent::LoadOlder);
            }
            cx.notify();
        }
        self._patience = self.older.wake_at().map(|at| {
            let rest = at.saturating_sub(self.now(cx).steady);
            let wait = cx.background_executor().timer(rest);
            cx.spawn(async move |view, cx| {
                wait.await;
                let _ = view.update(cx, |view, cx| {
                    let (seen, now) = (view.seen(), view.now(cx));
                    view.older.tick(seen.as_ref(), now);
                    cx.notify();
                });
            })
        });
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.stop_settling();
        if event.delta.pixel_delta(px(20.)).y > px(0.) {
            self.scrolled_up = true;
            cx.notify();
        }
    }

    /// The keys belong to a field in one of the cards.
    fn is_writing(&self, window: &Window, cx: &App) -> bool {
        let mut forms = self.forms.values();
        forms.any(|(form, _)| form.read(cx).is_writing(window, cx))
    }

    /// As far as a browser goes with these keys.
    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        const LINE: Pixels = px(40.);
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let is_for_pages = matches!(&*event.keystroke.key, "pageup" | "pagedown");
        if !is_for_pages && self.is_writing(window, cx) {
            return;
        }
        let page = self.list.viewport_bounds().size.height * 0.875;
        let (offset, most) = self.offset();
        let by = match &*event.keystroke.key {
            "up" => -LINE,
            "down" => LINE,
            "pageup" => -page,
            "pagedown" => page,
            "space" if modifiers.shift => -page,
            "space" => page,
            "home" => -offset,
            "end" => most - offset,
            _ => return,
        };
        self.stop_settling();
        self.scrolled_up |= by < px(0.) || &*event.keystroke.key == "up";
        self.list
            .scroll_by(by.clamp(-offset, (most - offset).max(px(0.))));
        cx.stop_propagation();
        cx.notify();
    }

    fn hold(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (offset, _) = self.offset();
        self.stop_settling();
        self.held = Some(Held {
            from: event.position.y,
            offset,
        });
        self.list.scrollbar_drag_started();
        cx.stop_propagation();
        cx.notify();
    }

    fn drag(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(held) = self.held else { return };
        let (offset, most) = self.offset();
        let view = self.list.viewport_bounds().size.height;
        let Some(bar) = Bar::new(view, most, offset) else {
            return;
        };
        let wanted = bar.offset_after(held.offset, y - held.from);
        self.scrolled_up |= wanted < offset;
        self.list.set_offset_from_scrollbar(point(px(0.), -wanted));
        cx.notify();
    }

    fn release(&mut self, cx: &mut Context<Self>) {
        self.held = None;
        self.list.scrollbar_drag_ended();
        cx.notify();
    }

    /// Shows all of a long prompt, or less of it again. The button below it stays where it is.
    fn toggle_prompt(&mut self, id: &str, window: &Window, cx: &mut Context<Self>) {
        let Some(at) = self.rows().iter().position(|row| row.item.id() == id) else {
            return;
        };
        let Some(text) = prompt_text(&self.rows()[at].item) else {
            return;
        };
        let above = attached::height(
            attached_to(&self.rows()[at].item).is_some(),
            !text.trim().is_empty(),
        );
        let letters = self.shelf(id).letters(0, text, text::of_message(cx));
        let grows = message::hidden_height(&letters, above, self.width, window, cx);
        let grows = if self.long.remove(id) {
            -grows
        } else {
            self.long.insert(id.to_owned());
            grows
        };
        self.list.pause_following_tail();
        let at = at + 1;
        let top = self.list.logical_scroll_top();
        let view = self.list.viewport_bounds();
        if top.item_ix < at {
            let below = self
                .list
                .bounds_for_item(at)
                .map_or(px(0.), |row| row.top() - view.top());
            if below < grows {
                self.list.scroll_to(ListOffset {
                    item_ix: at,
                    offset_in_item: grows - below,
                });
            } else {
                self.list.scroll_by(grows);
            }
        } else if top.item_ix == at {
            let offset = top.offset_in_item + grows;
            self.list.scroll_to(ListOffset {
                item_ix: at,
                offset_in_item: offset.max(px(0.)),
            });
            if offset < px(0.) {
                self.list.scroll_by(offset);
            }
        }
        self.list.remeasure_items(at..at + 1);
        cx.notify();
    }

    fn grant(&mut self, wish: Wish, cx: &mut Context<Self>) {
        match wish {
            Wish::Toggle(fold) => self.toggle(fold, cx),
            Wish::Look { id, told } => {
                self.sheets.press(id, *told);
                cx.notify();
            }
            Wish::OpenFile(path) => cx.emit(ChatEvent::OpenFile(FileTarget {
                raw: path.clone(),
                path,
                lines: Lines::default(),
            })),
        }
    }

    /// Opens or closes something. Its own line stays where it is.
    fn toggle(&mut self, fold: Fold, cx: &mut Context<Self>) {
        // Nothing in the chat gets higher then.
        if !(self.is_compact && matches!(fold, Fold::Group(_))) {
            self.list.pause_following_tail();
        }
        let is_turn = matches!(fold, Fold::Turn(_));
        let rows = self.rows().iter();
        let at = rows
            .map(|row| &row.item)
            .position(|item| holds(item, &fold));
        self.opened.toggle(fold);
        if is_turn {
            self.look_again();
        }
        if let Some(at) = at {
            self.list.remeasure_items(at + 1..at + 2);
        }
        cx.notify();
    }

    /// The item of the list: the space at its start, a row, or what is at its end.
    fn draw(
        &self,
        at: usize,
        view: &Entity<Self>,
        is_compact: bool,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let Some(at) = at.checked_sub(1) else {
            return self.draw_start(view, cx);
        };
        let Some(placed) = self.rows().get(at) else {
            return self.draw_end(view, is_compact, window, cx);
        };
        let is_live = self.first + at >= self.shown.settled && self.feed.activity.is_working;
        let growth = if is_live {
            Growth::Growing
        } else {
            Growth::Complete
        };
        let content = self.draw_item(placed, growth, view, window, cx);
        let footer = placed.footer.as_ref();
        let footer = footer.map(|footer| self.draw_footer(footer, view, cx).into_any_element());
        row::place(content, placed, footer, self.sides, cx)
    }

    fn draw_item(
        &self,
        placed: &Placed,
        growth: Growth,
        view: &Entity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let id = placed.item.id();
        if let Some(text) = prompt_text(&placed.item) {
            let width = row::width_in(self.width, placed.indent);
            let attached = attached_to(&placed.item).map(|entries| Attached {
                message: id.to_owned(),
                entries,
                has_text: !text.trim().is_empty(),
                room: message::room(width),
                album: self.album.clone(),
                view: view.clone(),
            });
            let rewind = self.rewind_button(&placed.item, view, cx);
            let sender = self.draw_sender(&placed.item, view, window, cx);
            let (view, own) = (view.clone(), id.to_owned());
            let prompt = Prompt {
                id,
                text,
                letters: self.shelf(id).letters(0, text, text::of_message(cx)),
                attached,
                sender,
                when: when(time_of(&placed.item), &(self.clock)(cx)),
                is_sending: self.feed.open.sending.iter().any(|sent| sent == id),
                rewind,
                is_rewinding: self.offers_rewind(id, cx),
                is_open: self.long.contains(id),
                toggle: Box::new(move |_, window, cx| {
                    view.update(cx, |view, cx| view.toggle_prompt(&own, window, cx));
                }),
            };
            return prompt.draw(width, window, cx).into_any_element();
        }
        let work = self.work(view, row::is_compact(window));
        let row = match &placed.item {
            Item::Row(row) => row,
            Item::Group(group) => return work.group(group, window, cx),
            Item::Folded(turn) => return work.turn(turn),
            Item::Message(_) => return div().into_any_element(),
        };
        let fold = Fold::Row(id.to_owned());
        let is_open = self.opened.has(&fold);
        match &row.content {
            Content::Reply(reply) => {
                let shelf = self.shelf(id);
                let is_whole = self.search.has_selected(id);
                message::reply(&reply.text, is_whole, growth, placed, &shelf, window, cx)
                    .into_any_element()
            }
            Content::ToolCall(_) | Content::Thought(_) => work
                .call(row, true, window, cx)
                .unwrap_or_else(|| div().into_any_element()),
            Content::Tasks(list) => tasks::tasks(id, list, is_open, work.toggle(fold), window, cx),
            Content::Notice(notice) => notes::notice(id, notice, &self.shelf(id), cx),
            Content::Compaction(compaction) => notes::compaction(id, compaction, window, cx),
            Content::ProviderSwitch(switch) => {
                let toggle = work.toggle(fold);
                notes::switch(id, switch, is_open, toggle, &self.feed.known, window, cx)
            }
            // Plugins draw their own rows.
            Content::Prompt(_) | Content::Plugin(_) => div().into_any_element(),
        }
    }

    fn draw_sender(
        &self,
        item: &Item,
        view: &Entity<Self>,
        window: &Window,
        cx: &App,
    ) -> Option<Control> {
        let Item::Message(message) = item else {
            return None;
        };
        let sizing = match row::is_compact(window) {
            true => Sizing::Touch,
            false => Sizing::Pointer,
        };
        let (view, from) = (view.clone(), message.sender.clone());
        let open: control::Press = Box::new(move |_, _, cx| {
            view.update(cx, |_, cx| cx.emit(ChatEvent::OpenAgent(from.clone())));
        });
        let known = &self.feed.known;
        let line = Line {
            id: &message.id,
            sender: &message.sender,
            known,
        };
        Some(line.draw(open, sizing, window, cx.theme()))
    }

    /// Draws what the agent did.
    pub(crate) fn work(&self, view: &Entity<Self>, is_compact: bool) -> Work<'_> {
        let view = view.clone();
        Work {
            opened: &self.opened,
            known: &self.feed.known,
            shows_thoughts: self.feed.shows.thoughts,
            wish: Rc::new(move |wish, cx| view.update(cx, |view, cx| view.grant(wish, cx))),
            texts: self.texts.clone(),
            is_compact,
        }
    }

    fn draw_footer(&self, footer: &Footer, view: &Entity<Self>, cx: &App) -> Stateful<Div> {
        let fork = self.fork_button(TurnEnd::Row(footer.id.clone()), view, cx);
        footer::completed(footer, fork, &(self.clock)(cx), cx)
    }

    fn draw_start(&self, view: &Entity<Self>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let has_older = self.first > 0 || self.feed.open.has_older;
        let content = if self.older.is_loading() {
            let color = theme.colors.foreground_muted;
            Some(spinner(names::OLDER_SPINNER, SpinnerSize::Small, color).into_any_element())
        } else if self.older.status() == Status::Failed && has_older {
            let view = view.clone();
            let button = div()
                .named(names::OLDER_RETRY)
                .role(Role::Button)
                .aria_label("Retry")
                .cursor_pointer()
                .text_size(theme.font_sizes.base)
                .text_color(theme.colors.foreground)
                .child("Retry");
            let button = Control::new(names::OLDER_RETRY, button, Ring::Around(radius::SM));
            let button = button.on_click(Box::new(move |_, _, cx| {
                view.update(cx, |view, cx| {
                    view.scrolled_up = true;
                    cx.notify();
                });
            }));
            Some(button.into_any_element())
        } else {
            None
        };
        div()
            .pt(PADDING)
            .child(
                div()
                    .h(START_SLOT)
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(content)
                    .named(names::OLDER),
            )
            .into_any_element()
    }

    /// What waits for the user.
    fn draw_approvals(
        &self,
        view: &Entity<Self>,
        is_compact: bool,
        window: &Window,
        cx: &App,
    ) -> Option<impl IntoElement> {
        let none = Progress::default();
        let cards = self.feed.approvals.iter().filter_map(|own| {
            let leave = match &own.asks {
                Asks::Leave(leave) => leave,
                Asks::Answers(_) => {
                    let (form, _) = self.forms.get(&own.id)?;
                    return Some(form.clone().into_any_element());
                }
            };
            let (view, request) = (view.clone(), own.id.clone());
            let card = Card {
                id: &own.id,
                leave,
                progress: self.progress.get(&own.id).unwrap_or(&none),
                act: Rc::new(move |what, cx| {
                    view.update(cx, |view, cx| view.answer(&request, what, cx));
                }),
                shelf: self.shelf(&own.id),
                is_compact,
            };
            Some(card.draw(window, cx))
        });
        let cards: Vec<_> = cards.collect();
        let has_any = !cards.is_empty();
        has_any.then(|| div().flex().flex_col().gap_2().children(cards))
    }

    fn draw_end(
        &self,
        view: &Entity<Self>,
        is_compact: bool,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let footer = if self.feed.activity.is_working {
            Some(footer::working(
                self.fork_button(TurnEnd::Running, view, cx),
                self.shown.running_since,
                self.clock.clone(),
                cx,
            ))
        } else {
            let footer = self.shown.footer.as_ref();
            footer.map(|footer| self.draw_footer(footer, view, cx))
        };
        let footer =
            footer.map(|footer| row::place_plain(footer.into_any_element(), self.sides, cx));
        // The footer has some of the space below it already.
        let below = if footer.is_some() && self.feed.approvals.is_empty() {
            footer::SPACE_BELOW
        } else {
            px(0.)
        };
        let approvals = self.draw_approvals(view, is_compact, window, cx);
        let approvals =
            approvals.map(|cards| row::place_plain(cards.into_any_element(), self.sides, cx));
        let above = if is_compact { px(24.) } else { px(20.) };
        let bar = above + pill::HEIGHT + pill::below(is_compact) - below;
        div()
            .w_full()
            .pb(PADDING + if self.has_bar { bar } else { px(0.) })
            .flex()
            .flex_col()
            .children(footer)
            .children(approvals)
            .into_any_element()
    }

    fn draw_list(view: Entity<Self>, is_compact: bool, state: ListState) -> impl IntoElement {
        container_query(move |size, window, cx| {
            let widest = cx.theme().content_width;
            let kept_down = view.update(cx, |view, _| {
                view.sides = Sides::of(size.width, view.feed.has_outline, is_compact, widest);
                view.width = view.sides.content_width(size.width, widest);
                view.kept_down.take()
            });
            if let Some(kept_down) = kept_down {
                let height = |at, window: &mut Window, cx: &mut App| {
                    let space = gpui::size(
                        AvailableSpace::Definite(size.width),
                        AvailableSpace::MinContent,
                    );
                    let mut item = view.read(cx).draw(at, &view, is_compact, window, cx);
                    item.layout_as_root(space, window, cx).height
                };
                state.scroll_to(kept_down.top(|at| height(at, window, cx)));
            }
            list(state, move |at, window, cx| {
                view.read(cx).draw(at, &view, is_compact, window, cx)
            })
            .size_full()
        })
    }

    /// What lies over the list. It is drawn after it, when the places of the rows are known.
    fn draw_over(view: Entity<Self>, is_compact: bool) -> impl IntoElement {
        container_query(move |size, window, cx| {
            let after = view.downgrade();
            window.defer(cx, move |_, cx| {
                let _ = after.update(cx, Self::drawn);
            });
            let own = view.read(cx);
            let (offset, most) = own.offset();
            let bar = Bar::new(size.height, most, offset).filter(|_| !is_compact);
            let is_held = own.held.is_some();
            let bar = bar.map(|bar| {
                let hold = view.clone();
                let thumb = bar.draw(is_held, cx.theme()).on_mouse_down(
                    MouseButton::Left,
                    move |event, window, cx| {
                        hold.update(cx, |view, cx| view.hold(event, window, cx));
                    },
                );
                track().child(thumb)
            });
            div()
                .relative()
                .size_full()
                .children(bar)
                .children(own.draw_to_end(&view, is_compact, cx))
                .when(is_held, |over| over.child(Self::follow_mouse(view.clone())))
        })
        .absolute()
        .inset_0()
    }

    fn follow_mouse(view: Entity<Self>) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |_: Bounds<Pixels>, (), window, _| {
                let moving = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        moving.update(cx, |view, cx| view.drag(event.position.y, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        view.update(cx, |view, cx| view.release(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn draw_to_end(&self, view: &Entity<Self>, is_compact: bool, cx: &App) -> Option<AnyElement> {
        let leaving = match self.to_end {
            ToEnd::Hidden => return None,
            ToEnd::Shown => false,
            ToEnd::Leaving { .. } => true,
        };
        let theme = cx.theme();
        let shadow = theme.shadows.sm;
        let button = div()
            .named(names::TO_END)
            .role(Role::Button)
            .aria_label("Scroll to bottom")
            .cursor_pointer()
            .size(TO_END_SIZE)
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.colors.surface2)
            .shadow(vec![shadow.cast()])
            .child(
                Icon::ChevronDown
                    .draw(px(24.), Sizing::Pointer)
                    .text_color(theme.colors.foreground),
            );
        let view = view.clone();
        let button = Control::new(names::TO_END, button, Ring::Around(TO_END_SIZE / 2.)).on_click(
            Box::new(move |_, _, cx| {
                view.update(cx, Self::return_to_end);
            }),
        );
        let fade = if leaving { "leaving" } else { "coming" };
        let button =
            div()
                .child(button)
                .with_animation(fade, Animation::new(FADE), move |button, part| {
                    button.opacity(if leaving { 1. - part } else { part })
                });
        let above_bar = pill::HEIGHT + pill::below(is_compact) * 2.;
        let place = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(if self.has_bar { above_bar } else { PADDING })
            .flex()
            .justify_center()
            .child(button);
        Some(place.into_any_element())
    }

    fn draw_empty(&self, cx: &App) -> Option<AnyElement> {
        let is_empty = self.rows().is_empty()
            && self.feed.approvals.is_empty()
            && !self.feed.activity.is_working
            && self.shown.footer.is_none();
        let theme = cx.theme();
        is_empty.then(|| {
            div()
                .absolute()
                .top(PADDING + START_SLOT)
                .bottom(PADDING)
                .left_0()
                .right_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(theme.font_sizes.base)
                .text_color(theme.colors.foreground_muted)
                .child("Start chatting with this agent...")
                .named(names::EMPTY)
                .into_any_element()
        })
    }
}

/// Whether this is the row where it opens.
fn holds(item: &Item, fold: &Fold) -> bool {
    match (item, fold) {
        (Item::Folded(turn), Fold::Turn(host)) => turn.host == *host,
        (Item::Group(group), Fold::Group(id)) => group.id == *id,
        (Item::Group(group), Fold::Call { id, .. }) => group.calls.iter().any(|row| row.id == *id),
        (Item::Row(row), Fold::Plan { id, .. }) => row.id == *id,
        (Item::Row(row), Fold::Call { id, .. } | Fold::Row(id)) => {
            let is_call = matches!(row.content, Content::ToolCall(_) | Content::Thought(_));
            row.id == *id && is_call == matches!(fold, Fold::Call { .. })
        }
        _ => false,
    }
}

/// What went with a prompt, if there is anything.
fn attached_to(item: &Item) -> Option<Vec<Entry>> {
    let Item::Row(row) = item else { return None };
    let Content::Prompt(prompt) = &row.content else {
        return None;
    };
    Some(attached::entries(prompt)).filter(|entries| !entries.is_empty())
}

/// The text of a prompt, or of what looks like one.
fn prompt_text(item: &Item) -> Option<&str> {
    match item {
        Item::Message(message) => Some(&message.text),
        Item::Row(row) => match &row.content {
            Content::Prompt(prompt) => Some(&prompt.text),
            _ => None,
        },
        Item::Group(_) | Item::Folded(_) => None,
    }
}

fn time_of(item: &Item) -> Time {
    match item {
        Item::Message(message) => message.time,
        Item::Row(row) => row.time,
        Item::Group(_) | Item::Folded(_) => Time::default(),
    }
}

fn strs(ids: &[String]) -> Vec<&str> {
    ids.iter().map(String::as_str).collect()
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.make_forms(window, cx);
        self.arrange_texts(cx);
        self.follow_fork(window, cx);
        let size = window.viewport_size();
        let is_compact = Viewport::new(size.width.into(), size.height.into()).is_compact();
        self.is_compact = is_compact;
        self.follow_sheets(is_compact, window, cx);
        let theme = cx.theme();
        let is_visible = self.older.is_visible();
        let waiting = (!is_visible).then(|| {
            let color = theme.colors.foreground_muted;
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(spinner(names::FIRST_FILL, SpinnerSize::Small, color))
        });
        let rows = Self::draw_list(cx.entity(), is_compact, self.list.clone());
        let list = div()
            .size_full()
            .when(!is_visible, |list| list.opacity(0.))
            .child(selectable(self.texts.read(cx).selection(), rows, cx));
        let chat = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(theme.colors.surface0)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::press_key))
            .on_scroll(cx.listener(Self::scroll))
            .child(list)
            .children(self.draw_empty(cx).filter(|_| is_visible))
            .child(Self::draw_over(cx.entity(), is_compact))
            .children(waiting)
            .named(names::CHAT);
        // The keys for the bar are not for the chat.
        div()
            .relative()
            .size_full()
            .child(chat)
            .children(is_visible.then(|| self.outline.rail.clone()))
            .children(self.draw_find_bar(window, cx))
            .children(self.sheets.draw())
    }
}

/// Rows that the user asked for did not come.
pub(crate) fn tell_of_failure(cx: &mut App) {
    toast::show(Toast::error("Couldn't load agent history"), cx);
}
