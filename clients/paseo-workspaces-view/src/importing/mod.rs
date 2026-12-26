//! The sheet for importing a session. `paseo_workspaces::importing` decides what is in it.

mod filter;
mod header;
mod rows;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, Keystroke, ListAlignment,
    ListOffset, ListState, Pixels, SharedString, Subscription, Task, TextInputAction, Window, div,
    list, px,
};
use jiff::Zoned;
use paseo_client::chat::Time;
use paseo_ui::control::Control;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::picker::Picker;
use paseo_ui::sheet::{Action, Done, Filling};
use paseo_ui::text_field::{Help, Kind, TextField, TextFieldEvent};
use paseo_workspaces::importing::{
    Attempt, Found, Importing, Page, Project, Provider, Question, Scope, SessionKey, Target, Wish,
};

use self::rows::Place;
use crate::ago::{ago, until};
use crate::names;

/// More rows than this need a dialog as high as it can be.
const FEW: usize = 8;
/// How far beyond the dialog rows are drawn, about five of them.
const OVERDRAW: Pixels = px(440.);
/// How far a row goes beyond the text of the sheet.
const BEYOND: Pixels = px(8.);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportSessionEvent {
    /// Tell from now on which providers there are for agents in this folder, or in none.
    FollowProviders(Option<String>),
    /// What nobody follows any more is said by this one.
    Closed,
    Ask(Question, Attempt),
    /// The sheet waits until it is told how that went.
    Import(Wish),
}

/// Open it as a sheet, as often as needed. It keeps what was listed.
pub struct ImportSession {
    importing: Importing,
    /// What there is to see of it.
    page: Page,
    field: Entity<TextField>,
    filter: Entity<Picker<Option<String>>>,
    /// For many rows. The first item is what is above them, and the last what is below.
    list: ListState,
    list_focus: FocusHandle,
    places: Vec<Place>,
    clock: Rc<dyn Fn(&App) -> Zoned>,
    pause: Task<()>,
    /// Until the first of the times changes.
    tick: Option<(Time, Task<()>)>,
    /// The folder whose providers somebody tells.
    followed: Option<Option<String>>,
    _heard: [Subscription; 3],
}

impl EventEmitter<ImportSessionEvent> for ImportSession {}
impl EventEmitter<Done> for ImportSession {}

impl ImportSession {
    /// `clock` tells the time where the user is.
    pub fn new(
        clock: impl Fn(&App) -> Zoned + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = "Search sessions...";
        let help = Help {
            knows_words: false,
            action: TextInputAction::Search,
        };
        let field = cx.new(|cx| {
            let field =
                TextField::new(names::IMPORTING_SEARCH, placeholder, Kind::Line, window, cx);
            let mut field = field.help(help).clear_placeholder();
            field.set_placeholder(placeholder, cx);
            field
        });
        let filter = Self::new_filter(cx);
        let importing = Importing::new();
        Self {
            page: importing.page(),
            importing,
            _heard: [
                cx.subscribe_in(&field, window, Self::hear_field),
                cx.subscribe_in(&filter, window, Self::hear_filter),
                cx.observe(&filter, |_, _, cx| cx.notify()),
            ],
            field,
            filter,
            list: ListState::new(2, ListAlignment::Top, OVERDRAW),
            list_focus: cx.focus_handle(),
            places: vec![],
            clock: Rc::new(clock),
            pause: Task::ready(()),
            tick: None,
            followed: None,
        }
    }

    /// Call this before it opens as a sheet. Without a scope, each session goes to the workspace of
    /// its own folder.
    pub fn open(&mut self, scope: Option<Scope>, window: &mut Window, cx: &mut Context<Self>) {
        self.importing.open(scope);
        self.list.scroll_to(ListOffset::default());
        self.changed(window, cx);
    }

    /// Takes over what is known of the daemon.
    pub fn follow(
        &mut self,
        target: Target,
        projects: Vec<Project>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.importing.follow(target, projects);
        self.changed(window, cx);
    }

    /// The providers for agents in this folder, or in none.
    pub fn show_providers(
        &mut self,
        folder: Option<String>,
        providers: Vec<Provider>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.importing.set_providers(folder, providers);
        self.changed(window, cx);
    }

    /// The error is for the user to read.
    pub fn answer(
        &mut self,
        question: &Question,
        attempt: Attempt,
        answer: Result<Found, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.importing.answer(question, attempt, answer);
        self.changed(window, cx);
    }

    /// The session is an agent now, and the sheet goes away.
    pub fn succeed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.importing.imported();
        self.changed(window, cx);
        cx.emit(Done);
    }

    pub fn fail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.importing.fail();
        self.changed(window, cx);
    }

    fn hear_field(
        &mut self,
        field: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *event != TextFieldEvent::Changed {
            return;
        }
        let text = field.read(cx).text().to_owned();
        self.importing.set_text(&text);
        let wait = cx.background_executor().timer(Importing::PAUSE);
        self.pause = cx.spawn_in(window, async move |sheet, cx| {
            wait.await;
            // There may be no window any more.
            let _ = sheet.update_in(cx, |sheet, window, cx| {
                sheet.importing.pause();
                sheet.changed(window, cx);
            });
        });
    }

    fn ask(asked: impl IntoIterator<Item = (Question, Attempt)>, cx: &mut Context<Self>) {
        for (question, attempt) in asked {
            cx.emit(ImportSessionEvent::Ask(question, attempt));
        }
    }

    /// Something may have to be asked or drawn now.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self.importing.wants_providers();
        let wanted = wanted.map(|folder| folder.map(str::to_owned));
        if let Some(folder) = wanted
            && self.followed.as_ref() != Some(&folder)
        {
            self.followed = Some(folder.clone());
            cx.emit(ImportSessionEvent::FollowProviders(folder));
        }
        Self::ask(self.importing.ask(), cx);
        let page = self.importing.page();
        self.follow_rows(&page, window, cx);
        self.show_filter(&page, cx);
        self.page = page;
        cx.notify();
    }

    fn import(&mut self, key: &SessionKey, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(wish) = self.importing.import(key) {
            cx.emit(ImportSessionEvent::Import(wish));
        }
        self.changed(window, cx);
    }

    /// Draws the rows again when the first of their times changes.
    fn follow_time(&mut self, now: &Zoned, cx: &Context<Self>) {
        let changes = self.page.rows.iter();
        let first = changes
            .filter_map(|row| ago(row.last_activity, now).1)
            .min_by_key(|Time(time)| *time);
        if self.tick.as_ref().map(|(due, _)| *due) == first {
            return;
        }
        self.tick = first.map(|due| {
            let wait = cx.background_executor().timer(until(due, now));
            let task = cx.spawn(async move |sheet, cx| {
                wait.await;
                let _ = sheet.update(cx, |sheet: &mut Self, cx| {
                    sheet.tick = None;
                    cx.notify();
                });
            });
            (due, task)
        });
    }

    fn draw_list(
        &self,
        now: Zoned,
        sizing: Sizing,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let last = self.page.rows.len() + 1;
        let items = cx.processor(move |sheet: &mut Self, at: usize, window, cx| {
            let own = div().mx(BEYOND);
            match at {
                0 => {
                    let above = sheet.draw_above(sizing, window, cx);
                    own.children(above.map(|above| above.pb_4()))
                        .into_any_element()
                }
                _ if at == last => {
                    let below = sheet.draw_below(sizing, window, cx);
                    own.children(below).into_any_element()
                }
                _ => match sheet.page.rows.get(at - 1) {
                    Some(row) => {
                        let row = sheet.draw_row(row, &now, sizing, window, cx);
                        div().pb_1().child(row).into_any_element()
                    }
                    None => own.into_any_element(),
                },
            }
        });
        div()
            .named(names::IMPORTING_LIST)
            .track_focus(&self.list_focus)
            .flex_1()
            .min_h_0()
            .mx(-BEYOND)
            .child(list(self.list.clone(), items).size_full())
    }

    fn draw_few(&self, now: &Zoned, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let rows = self.page.rows.iter();
        let rows: Vec<_> = rows
            .map(|row| self.draw_row(row, now, sizing, window, cx))
            .collect();
        let rows = (!rows.is_empty()).then(|| {
            let all = div().mx(-BEYOND).flex().flex_col().gap_1();
            all.children(rows)
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .children(self.draw_above(sizing, window, cx))
            .children(rows)
            .children(self.draw_below(sizing, window, cx))
    }
}

impl Filling for ImportSession {
    const COVERS: [f32; 2] = [0.7, 0.92];
    const WIDTH: Pixels = px(560.);

    fn title(&self) -> SharedString {
        "Import session".into()
    }

    fn subtitle(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        Some(self.draw_scope(sizing, window, cx).into_any_element())
    }

    fn header_actions(
        &mut self,
        sizing: Sizing,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Control> {
        let refresh = Action {
            name: names::IMPORTING_REFRESH,
            icon: Icon::RotateCw,
            label: "Refresh sessions",
            is_running: self.page.is_refreshing,
            press: Box::new(cx.listener(|sheet, _, window, cx| {
                Self::ask(sheet.importing.refresh(), cx);
                sheet.changed(window, cx);
            })),
        };
        vec![refresh.draw(sizing, cx)]
    }

    fn search(&self) -> Option<Entity<TextField>> {
        let searches = self.importing.target().can.searches;
        searches.then(|| self.field.clone())
    }

    fn is_long(&self) -> bool {
        self.page.rows.len() > FEW
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let now = (self.clock)(cx);
        self.follow_time(&now, cx);
        if self.is_long() && !crate::adding::is_compact(window) {
            self.draw_list(now, sizing, cx).into_any_element()
        } else {
            self.draw_few(&now, sizing, window, cx).into_any_element()
        }
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.importing.close();
        self.pause = Task::ready(());
        self.followed = None;
        self.field
            .update(cx, |field, cx| field.set_text("", window, cx));
        self.filter
            .update(cx, |filter, cx| filter.close(window, cx));
        cx.emit(ImportSessionEvent::Closed);
        self.changed(window, cx);
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_open = self.filter.read(cx).is_open();
        if is_open {
            self.filter
                .update(cx, |filter, cx| filter.close(window, cx));
        }
        is_open
    }

    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_in_list = self.is_long() && self.list_focus.contains_focused(window, cx);
        if !is_in_list || key.modifiers.modified() {
            return false;
        }
        let height = self.list.viewport_bounds().size.height;
        match key.key.as_str() {
            "home" => self.list.scroll_to(ListOffset::default()),
            "end" => self.list.scroll_to_end(),
            "pagedown" => self.list.scroll_by(height),
            "pageup" => self.list.scroll_by(-height),
            _ => return false,
        }
        cx.notify();
        true
    }
}
