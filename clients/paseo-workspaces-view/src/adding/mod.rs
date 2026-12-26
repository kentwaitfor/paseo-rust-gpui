//! The sheet for adding a project. `paseo_workspaces::adding` decides what is in it.

mod host;
mod location;
mod results;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FocusHandle, Keystroke, Pixels, SharedString,
    Subscription, Task, TextInputAction, Window, div, px,
};
use paseo_ui::control::{Control, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::lines;
use paseo_ui::form::{self, State};
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::segments::{Segment, segments};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::shortcut::{Keyboard, Shortcut};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Help, Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::HostId;
use paseo_workspaces::adding::{
    Adding, Answer, Attempt, Known, Page, Question, Repository, Search, Step, Wanted, Way, Wish,
};

pub use self::host::Home;
use self::host::{Hosts, known, targets};
use self::location::Location;
use self::results::Results;
use crate::names;

/// What a search is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asks {
    Project,
    /// Where a new one goes.
    Location,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddProjectEvent {
    FindFolders(Asks, Question),
    FindRepositories(Question),
    /// For this daemon. The sheet waits until it is told how that went.
    Submit(HostId, Attempt, Wish),
    /// To choose a folder in the system's own window.
    Browse,
    AddHost,
}

/// Open it as a sheet.
pub struct AddProject {
    adding: Adding,
    homes: Vec<Home>,
    hosts: Hosts,
    /// Each way has a new one.
    field: Entity<TextField>,
    results: Results,
    location: Location,
    /// Of all that is around the controls.
    focus: FocusHandle,
    pause: Task<()>,
    _heard: Subscription,
}

impl EventEmitter<AddProjectEvent> for AddProject {}
impl EventEmitter<Done> for AddProject {}

impl AddProject {
    /// For the `preferred` daemon if that is there, or else for the first one that is.
    pub fn new(
        homes: Vec<Home>,
        preferred: Option<&HostId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let adding = Adding::new(targets(&homes), preferred);
        let field = Self::new_field(&adding, window, cx);
        let mut sheet = Self {
            _heard: cx.subscribe_in(&field, window, Self::hear_field),
            field,
            adding,
            homes,
            hosts: Hosts::new(window, cx),
            results: Results::default(),
            location: Location::new(cx),
            focus: cx.focus_handle(),
            pause: Task::ready(()),
        };
        sheet.changed(window, cx);
        // The sheet takes the focus when it opens.
        cx.defer_in(window, |sheet, window, cx| sheet.start_typing(window, cx));
        sheet
    }

    /// Takes over what is known of the daemons.
    pub fn follow(&mut self, homes: Vec<Home>, window: &mut Window, cx: &mut Context<Self>) {
        self.adding.set_targets(targets(&homes));
        self.homes = homes;
        self.changed(window, cx);
    }

    pub fn show_folders(
        &mut self,
        asks: Asks,
        question: Question,
        answer: Answer<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match asks {
            Asks::Project => self.adding.folders.answer(question, answer),
            Asks::Location => self.location.search.answer(question, answer),
        }
        self.changed(window, cx);
    }

    pub fn show_repositories(
        &mut self,
        question: Question,
        answer: Answer<Repository>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adding.repositories.answer(question, answer);
        self.changed(window, cx);
    }

    /// The project is there. True if anybody still waited for it. Then the sheet goes away.
    pub fn succeed(&mut self, attempt: Attempt, cx: &mut Context<Self>) -> bool {
        let is_current = self.adding.is_current(attempt);
        if is_current {
            cx.emit(Done);
        }
        is_current
    }

    pub fn fail(
        &mut self,
        attempt: Attempt,
        why: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.adding.fail(attempt, why);
        self.changed(window, cx);
    }

    /// What came of [`AddProjectEvent::Browse`]. Nothing happens if no folder was chosen.
    pub fn browsed(
        &mut self,
        folder: Result<Option<String>, ()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match folder {
            Ok(Some(path)) => {
                let begun = self.adding.open(path);
                self.begin(begun, cx);
            }
            Ok(None) => {}
            Err(()) => self.adding.refuse("Unable to browse for a folder"),
        }
        self.changed(window, cx);
    }

    fn known(&self) -> Known<'_> {
        known(&self.homes, self.adding.target())
    }

    fn page(&self) -> Page {
        self.adding.page(self.known())
    }

    fn new_field(
        adding: &Adding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextField> {
        let (label, placeholder) = match adding.way() {
            Way::Existing => ("Search folders", "Search folders or enter a path"),
            Way::Clone => ("Search GitHub", "Search GitHub or paste a Git URL"),
            Way::NewFolder => ("Folder name", "my-project"),
        };
        let own = cx.weak_entity();
        let help = Help {
            knows_words: false,
            action: TextInputAction::Go,
        };
        cx.new(|cx| {
            let field = TextField::new(names::ADDING_FIELD, label, Kind::Line, window, cx);
            let mut field = field.help(help).clear_placeholder();
            field.set_placeholder(placeholder, cx);
            field.set_text(adding.text(), window, cx);
            field.on_key(move |key, window, cx| {
                // Without the sheet there is nothing to move in.
                let heard = own.update(cx, |own, cx| own.hear_moves(key, window, cx));
                heard.unwrap_or(false)
            })
        })
    }

    /// The keyboard of a phone would hide the list.
    fn start_typing(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !Pointer::of(cx).is_finger() {
            self.field.update(cx, |field, cx| field.focus(window, cx));
        }
    }

    fn choose_way(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.adding.way();
        self.adding.choose_way(way);
        if self.adding.way() != before {
            self.field = Self::new_field(&self.adding, window, cx);
            self._heard = cx.subscribe_in(&self.field, window, Self::hear_field);
            self.results = Results::default();
            self.start_typing(window, cx);
        }
        self.changed(window, cx);
    }

    fn hear_field(
        &mut self,
        field: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                self.adding.set_text(&text);
                let wait = cx.background_executor().timer(Search::<String>::PAUSE);
                self.pause = cx.spawn_in(window, async move |sheet, cx| {
                    wait.await;
                    // The sheet may be gone by then.
                    let _ = sheet.update_in(cx, |sheet, window, cx| {
                        sheet.adding.pause();
                        sheet.changed(window, cx);
                    });
                });
                self.changed(window, cx);
            }
            TextFieldEvent::Return => self.submit(window, cx),
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        }
    }

    /// Something may have to be asked or drawn now.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(wanted) = self.adding.search() {
            cx.emit(match wanted {
                Wanted::Folders(question) => AddProjectEvent::FindFolders(Asks::Project, question),
                Wanted::Repositories(question) => AddProjectEvent::FindRepositories(question),
            });
        }
        let page = self.page();
        let is_disabled = self.adding.is_running() || page.unavailable.is_some();
        self.field.update(cx, |field, cx| {
            field.set_disabled(is_disabled, cx);
        });
        self.follow_hosts(window, cx);
        self.follow_rows(&page, window, cx);
        self.follow_location(&page, window, cx);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let known = known(&self.homes, self.adding.target());
        let begun = self.adding.submit(known);
        self.begin(begun, cx);
        self.changed(window, cx);
    }

    fn begin(&self, begun: Option<(Attempt, Wish)>, cx: &mut Context<Self>) {
        if let Some(((attempt, wish), target)) = begun.zip(self.adding.target()) {
            let host = target.id.clone();
            cx.emit(AddProjectEvent::Submit(host, attempt, wish));
        }
    }

    /// The keys that work wherever the keyboard is, also in the field. True if it was one.
    fn hear_moves(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // With no daemon there is nothing to go to.
        let has_list = self.location.is_open(cx) || self.hosts.is_open(cx);
        if self.adding.target().is_none() || has_list {
            return false;
        }
        let held = key.modifiers;
        let other = held.alt || held.shift || held.function;
        let is_command = match Keyboard::of(cx) {
            Keyboard::Mac => held.platform && !held.control,
            Keyboard::Other => held.control && !held.platform,
        };
        if is_command && !other {
            let way = match key.key.as_str() {
                "1" => Way::Existing,
                "2" => Way::Clone,
                "3" => Way::NewFolder,
                _ => return false,
            };
            self.choose_way(way, window, cx);
            return true;
        }
        if other || held.platform || held.control {
            return false;
        }
        let step = match key.key.as_str() {
            "down" => Step::Next,
            "up" => Step::Previous,
            _ => return false,
        };
        let known = known(&self.homes, self.adding.target());
        let has_rows = self.adding.step(step, known);
        self.changed(window, cx);
        has_rows
    }

    fn draw_ways(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let is_narrow = is_compact(window);
        let choices = Way::ALL.map(|way| {
            let (name, label, icon, key) = match way {
                Way::Existing => (names::ADDING_EXISTING, "Existing", Icon::Folder, "1"),
                Way::Clone => (names::ADDING_CLONE, "Clone", Icon::GitHub, "2"),
                Way::NewFolder => (
                    names::ADDING_NEW_FOLDER,
                    "New folder",
                    Icon::FolderPlus,
                    "3",
                ),
            };
            let is_selected = way == self.adding.way();
            let key = Shortcut::same(key).written(Keyboard::of(cx));
            Segment {
                name,
                label: label.into(),
                // Without them all three fit on a phone.
                icon: (!is_narrow).then_some(icon),
                is_selected,
                why_not: None,
                tooltip: Some(Tooltip::new(key, Side::Bottom)),
                is_disabled: self.adding.is_running() && !is_selected,
                on_choose: Box::new(cx.listener(move |sheet, _, window, cx| {
                    sheet.choose_way(way, window, cx);
                })),
            }
        });
        segments(names::ADDING_WAYS, choices, sizing, window, cx)
    }

    fn field_state(&self, page: &Page) -> State {
        if page.wrong_name.is_some() {
            return State::Wrong;
        }
        State::disabled(self.adding.is_running() || page.unavailable.is_some())
    }

    fn draw_search(&self, page: &Page, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let state = self.field_state(page);
        let is_clone = self.adding.way() == Way::Clone;
        let icon = if is_clone { Icon::GitHub } else { Icon::Search };
        let name = names::adding_field_frame();
        let field = form::field_with_icon(name, icon, &self.field, state, sizing, window, cx);
        let target = self.adding.target();
        let browses = target.is_some_and(|target| target.is_online && target.can.browses);
        let browse = (browses && !is_clone).then(|| {
            TextButton::new(names::ADDING_BROWSE, "Browse", Look::Second)
                .icon(Icon::FolderOpen)
                .disabled(state == State::Disabled)
                .draw(sizing, window, cx)
                .on_click(Box::new(
                    cx.listener(|_, _, _, cx| cx.emit(AddProjectEvent::Browse)),
                ))
                .flex_none()
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(field.flex_1().min_w_0())
            .children(browse)
    }

    fn draw_name(&self, page: &Page, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let small = theme.font_sizes.sm;
        let state = self.field_state(page);
        let name = names::adding_field_frame();
        let below = match (page.wrong_name, page.unavailable) {
            (Some(why), _) => Some((why, form::WRONG)),
            (None, Some(why)) => Some((why, theme.colors.foreground_muted)),
            (None, None) => None,
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(theme.font_sizes.base)
                    .line_height(lines(window).0)
                    .text_color(theme.colors.foreground_muted)
                    .child("Name"),
            )
            .child(form::field(name, &self.field, state, sizing, window, cx))
            .children(below.map(|(text, color)| {
                div()
                    .text_size(small)
                    .line_height((small * 1.4).round())
                    .text_color(color)
                    .child(text)
            }))
    }

    fn draw_page(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let page = self.page();
        let all = div().flex_1().min_h_0().flex().flex_col();
        let location = self.draw_location(&page, sizing, window, cx);
        if self.adding.way() == Way::NewFolder {
            let name = self.draw_name(&page, sizing, window, cx);
            let name = name.named(names::ADDING_NAME);
            return all.gap_4().child(name).children(location);
        }
        all.gap_3()
            .child(self.draw_search(&page, sizing, window, cx))
            .child(self.draw_results(&page, sizing, window, cx))
            .children(location)
    }

    fn draw_no_host(sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let add = TextButton::new(names::ADDING_ADD_HOST, "Add host", Look::Second)
            .icon(Icon::Plus)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| {
                // Two sheets can't be open at once.
                cx.emit(Done);
                cx.emit(AddProjectEvent::AddHost);
            })));
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .text_size(theme.font_sizes.base)
                    .line_height(lines(window).0)
                    .text_color(theme.colors.foreground_muted)
                    .child("No connected hosts"),
            )
            .child(add)
    }

    /// The keys that no button shows.
    fn draw_hints(has_rows: bool, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let (_, line) = lines(window);
        let hint = |keys: Shortcut, text: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(keys.badge(Keyboard::of(cx), line, theme))
                .child(
                    div()
                        .text_size(theme.font_sizes.sm)
                        .line_height(line)
                        .text_color(theme.colors.foreground_muted)
                        .child(text),
                )
        };
        div()
            .flex()
            .items_center()
            .gap_4()
            .children(has_rows.then(|| hint(Shortcut::alone("↑↓"), "Move")))
            .child(hint(Shortcut::same("1–3"), "Switch"))
    }
}

impl Filling for AddProject {
    /// It has one height only.
    const COVERS: [f32; 2] = [0.9, 0.9];
    /// Enough for the field, six rows and the location, so that it stays the same on every page.
    const HEIGHT: Option<Pixels> = Some(px(560.));

    fn title(&self) -> SharedString {
        "Add project".into()
    }

    fn header_actions(
        &mut self,
        _: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Control> {
        self.draw_host(window, cx).into_iter().collect()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let all = div()
            .track_focus(&self.focus)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_4();
        if self.adding.target().is_none() {
            return all.child(Self::draw_no_host(sizing, window, cx));
        }
        let ways = self.draw_ways(sizing, window, cx);
        all.child(div().flex_none().child(ways))
            .child(self.draw_page(sizing, window, cx))
    }

    fn has_footer(&self) -> bool {
        self.adding.target().is_some()
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_narrow = is_compact(window);
        let page = self.page();
        let theme = cx.theme();
        let problem = self.adding.problem().map(|problem| {
            div()
                .named(names::ADDING_PROBLEM)
                .min_w_0()
                .line_clamp(2)
                .text_size(theme.font_sizes.sm)
                .line_height(lines(window).1)
                .text_color(theme.colors.signals.status_danger)
                .child(problem)
                .into_any_element()
        });
        let has_keyboard = !Pointer::of(cx).is_finger();
        let left: Option<AnyElement> = problem.or_else(|| {
            let hints = has_keyboard.then(|| Self::draw_hints(!page.rows.is_empty(), window, cx));
            (!is_narrow).then(|| hints.unwrap_or_else(div).into_any_element())
        });
        let submit = TextButton::new(names::ADDING_SUBMIT, page.button, Look::Main)
            .disabled(page.wish.is_none())
            .running(self.adding.is_running())
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|sheet, _, window, cx| {
                sheet.submit(window, cx);
            })));
        div()
            .flex()
            .gap_2()
            .map(|row| match is_narrow {
                true => row.flex_col(),
                false => row.items_center().justify_between(),
            })
            .children(left)
            .child(submit.flex_none())
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.location.close(window, cx) || self.hosts.close(window, cx)
    }

    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Where a button has the keyboard, this key presses it.
        let is_free = self.focus.is_focused(window) || self.results.has_focus(window);
        let is_enter = key.key == "enter" && !key.modifiers.modified();
        if is_enter && is_free && self.page().wish.is_some() {
            self.submit(window, cx);
            return true;
        }
        self.hear_moves(key, window, cx)
    }
}

pub(crate) fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

/// The names of the rows of each list.
fn row_name(way: Way, id: &str) -> Name {
    match way {
        Way::Clone => names::adding_repository(id),
        Way::Existing | Way::NewFolder => names::adding_folder(id),
    }
}
