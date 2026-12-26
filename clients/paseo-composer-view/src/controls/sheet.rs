//! All controls in one sheet, for a row that is too narrow for their buttons. Its pages take turns:
//! the first one has all that needs no list, and the others are for the models and for long lists.

mod home;
mod stack;

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Empty, Entity, EventEmitter, FocusHandle, Keystroke,
    Pixels, ScrollHandle, SharedString, Stateful, Subscription, Window, div,
};
use paseo_client::directory::Choice;
use paseo_composer::controls::{Controls, Escape, Page, Selection, Subject};
use paseo_composer::models::{Move, Offer, Outcome, Pane, Stack, StackState};
use paseo_ui::form;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};

use super::models::is_toggle;
use super::profiles::{Act, ProfileAct};
use super::rows::Rows;
use super::{Asked, Hear};
use crate::names;
use crate::sizes::is_compact;

pub(super) struct Sheet {
    controls: Controls,
    is_connected: bool,
    /// The daemon looks at a provider again.
    is_retrying: bool,
    hear: Hear,
    /// There is nothing but the page with the models.
    has_only_models: bool,
    page: Page,
    models: StackState,
    /// What `models` makes of the models that there are.
    stack: Rc<Stack>,
    /// Only on pages with a search.
    search: Option<Search>,
    /// Of the page, unless that is a list of models.
    scroll: ScrollHandle,
    /// Of the models.
    rows: Rows,
    /// Of the profiles on the first page.
    profiles: Rows,
    /// Whether they are to see there.
    shows_profiles: bool,
    /// Where the list was drawn that scrolls by itself on a page that also does.
    place: Rc<Cell<Bounds<Pixels>>>,
    /// Of the whole page, so that keys are heard while nothing in it has the focus.
    focus: FocusHandle,
    _owner: Subscription,
}

struct Search {
    field: Entity<TextField>,
    _heard: Subscription,
}

impl EventEmitter<Done> for Sheet {}

impl Sheet {
    /// It leaves together with its owner.
    pub(super) fn new<O: 'static>(
        controls: Controls,
        is_retrying: bool,
        owner: &Entity<O>,
        hear: Hear,
        cx: &mut Context<Self>,
    ) -> Self {
        let models = StackState::new(&controls.models);
        let stack = Rc::new(models.stack(&controls.models, types(cx)));
        Self {
            controls,
            is_connected: true,
            is_retrying,
            hear,
            has_only_models: false,
            page: Page::default(),
            models,
            stack,
            search: None,
            scroll: ScrollHandle::new(),
            rows: Rows::default(),
            profiles: Rows::default(),
            // They are open only for a new agent, which has no sheet yet.
            shows_profiles: false,
            place: Rc::default(),
            focus: cx.focus_handle(),
            _owner: cx.observe_release(owner, |_, _, cx| cx.emit(Done)),
        }
    }

    /// One in which nothing but a model can be chosen.
    pub(super) fn of_models<O: 'static>(
        offer: Offer,
        is_retrying: bool,
        owner: &Entity<O>,
        hear: Hear,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let controls = Controls {
            models: offer,
            ..Controls::default()
        };
        let mut sheet = Self::new(controls, is_retrying, owner, hear, cx);
        sheet.has_only_models = true;
        sheet.open_page(Page::Models, window, cx);
        // Until then the sheet itself takes the keyboard.
        cx.defer_in(window, |sheet, window, cx| sheet.take_keyboard(window, cx));
        sheet
    }

    pub(super) fn show(
        &mut self,
        controls: Controls,
        is_connected: bool,
        is_retrying: bool,
        cx: &mut Context<Self>,
    ) {
        self.controls = controls;
        self.is_connected = is_connected;
        self.is_retrying = is_retrying;
        self.changed(cx);
    }

    /// Only for one with nothing but models.
    pub(super) fn show_models(&mut self, offer: Offer, is_retrying: bool, cx: &mut Context<Self>) {
        self.controls.models = offer;
        self.is_retrying = is_retrying;
        self.changed(cx);
    }

    /// Draws what came of a change, and keeps what is active in view.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let stack = Rc::new(self.models.stack(&self.controls.models, types(cx)));
        let before = std::mem::replace(&mut self.stack, stack);
        let list = |stack: &Stack| {
            let found = stack.is_search();
            let open = stack.open.map(|open| stack.providers[open].id.clone());
            (found, open)
        };
        if list(&before) != list(&self.stack) {
            self.start_rows();
        } else if let (Some(pane), Some(active)) = (&self.stack.pane, self.stack.active)
            && before.active != self.stack.active
        {
            self.rows.follow(pane, active);
        }
        cx.notify();
    }

    /// Another list opens with the chosen model in view.
    fn start_rows(&mut self) {
        self.rows = match &self.stack.pane {
            Some(pane) => Rows::open(pane, self.stack.chosen, stack::OPEN),
            None => Rows::default(),
        };
    }

    fn go_to(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.open_page(page, window, cx);
        self.take_keyboard(window, cx);
    }

    fn open_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.scroll = ScrollHandle::new();
        self.models = StackState::new(&self.controls.models);
        self.search = self.search_of(&page).map(|(name, hint)| {
            let own = cx.weak_entity();
            let field = cx.new(|cx| {
                let field = TextField::new(name, hint, Kind::Line, window, cx);
                let mut field = field.clear_placeholder();
                field.set_placeholder(hint, cx);
                field.on_key(move |key, window, cx| {
                    let hear = own.update(cx, |own, cx| own.hear(key, window, cx));
                    hear.unwrap_or(false)
                })
            });
            let heard = cx.subscribe(&field, |own, field, event, cx| match event {
                TextFieldEvent::Changed => {
                    if own.page == Page::Models {
                        own.models.search(field.read(cx).text());
                    }
                    own.changed(cx);
                }
                // Its frame shows that.
                TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
                TextFieldEvent::Moved | TextFieldEvent::Return | TextFieldEvent::Pasted(_) => {}
            });
            Search {
                field,
                _heard: heard,
            }
        });
        self.page = page;
        self.changed(cx);
        self.start_rows();
    }

    fn take_keyboard(&self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.search {
            // The keyboard of a phone comes only when the user asks for it.
            Some(search) if types(cx) => {
                search.field.update(cx, |field, cx| field.focus(window, cx));
            }
            _ => window.focus(&self.focus, cx),
        }
    }

    fn go_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to(Page::Home, window, cx);
    }

    /// The name of the search on a page, and what it says.
    fn search_of(&self, page: &Page) -> Option<(Name, &'static str)> {
        match page {
            Page::Models if self.controls.models.has_profiles() => {
                Some((names::STACK_SEARCH, "Search models and profiles..."))
            }
            Page::Models if self.controls.models.can_switch && !self.has_only_models => {
                Some((names::STACK_SEARCH, "Search all models..."))
            }
            Page::Models if self.has_only_models && self.controls.models.has_rail() => {
                Some((names::STACK_SEARCH, "Search all models..."))
            }
            Page::Models => Some((names::STACK_SEARCH, "Search models...")),
            Page::Modes => Some((names::PICKS_SEARCH, "Search modes...")),
            Page::Home | Page::Picks(_) => None,
        }
    }

    fn searched<'a>(&self, cx: &'a App) -> &'a str {
        let search = self.search.as_ref();
        search.map_or("", |search| search.field.read(cx).text())
    }

    fn clear_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = &self.search else {
            return;
        };
        search.field.update(cx, |field, cx| {
            field.set_text("", window, cx);
            cx.emit(TextFieldEvent::Changed);
            field.focus(window, cx);
        });
    }

    fn selection(&self, subject: &Subject) -> Option<Selection> {
        let mut all = self.controls.selections();
        all.find(|selection| selection.subject == *subject)
    }

    /// True if the key was for the sheet.
    fn hear(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if is_toggle(key, cx) {
            cx.emit(Done);
            return true;
        }
        if self.page != Page::Models || key.modifiers.modified() {
            return false;
        }
        let to = match key.key.as_str() {
            "up" => Move::Up,
            "down" => Move::Down,
            // What has the focus is pressed by it.
            "enter" if self.has_focus(window, cx) => Move::Return,
            _ => return false,
        };
        let types = types(cx);
        match self.models.press(&self.controls.models, types, to) {
            Outcome::NotHeard => return false,
            Outcome::Moved => self.changed(cx),
            Outcome::Chosen { provider, model } => self.pick(&provider, &model, window, cx),
            Outcome::Applied(id) => self.act(ProfileAct::Apply(id), window, cx),
            Outcome::CreateProfile => self.act(ProfileAct::EditAll, window, cx),
        }
        true
    }

    /// Whether the keyboard is with the page or its search, and not with a button.
    fn has_focus(&self, window: &Window, cx: &App) -> bool {
        let searches = self.search.as_ref();
        self.focus.is_focused(window)
            || searches.is_some_and(|search| {
                let focus = gpui::Focusable::focus_handle(search.field.read(cx), cx);
                focus.is_focused(window)
            })
    }

    fn pick(&mut self, provider: &str, model: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (provider, model) = (provider.to_owned(), model.to_owned());
        (self.hear)(Asked::Pick { provider, model }, window, cx);
        if self.has_only_models {
            cx.emit(Done);
        } else {
            self.go_home(window, cx);
        }
    }

    /// Every one of them closes the sheet. Whoever makes a profile of a model wants the model too.
    fn act(&self, act: ProfileAct, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_connected {
            return;
        }
        if let ProfileAct::Create(seed) = &act {
            let (provider, model) = (seed.provider.clone(), seed.model.clone());
            (self.hear)(Asked::Pick { provider, model }, window, cx);
        }
        (self.hear)(Asked::Profile(act), window, cx);
        cx.emit(Done);
    }

    fn acts(cx: &Context<Self>) -> Act {
        let own = cx.weak_entity();
        Rc::new(move |act, window, cx| {
            // It is there for as long as somebody can press something in it.
            let _ = own.update(cx, |own, cx| own.act(act, window, cx));
        })
    }

    /// On a page of its own, a choice leads back to the first one.
    fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_connected {
            return;
        }
        (self.hear)(Asked::Choose(choice), window, cx);
        if self.page != Page::Home {
            self.go_home(window, cx);
        }
    }

    /// The models that fill the page, if there is only one list.
    fn is_one_list(&self) -> bool {
        self.stack.is_search() || self.stack.is_alone()
    }

    /// A page that scrolls as a whole.
    fn scrolling(&self, name: Name, content: Div) -> Stateful<Div> {
        div()
            .named(name)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(content)
    }
}

/// Whether there is a keyboard at hand, and not only one on the screen.
fn types(cx: &App) -> bool {
    !Pointer::of(cx).is_finger()
}

fn choice(subject: &Subject, id: String) -> Choice {
    match subject {
        Subject::Thinking => Choice::Thinking(id),
        Subject::Option(key) => Choice::Option(key.clone(), id.into()),
    }
}

impl Filling for Sheet {
    const COVERS: [f32; 2] = [0.8, 0.9];
    const HAS_PAGES: bool = true;
    const STAYS_BEHIND: bool = true;

    fn title(&self) -> SharedString {
        match &self.page {
            Page::Home => "Agent settings".into(),
            Page::Models if self.has_only_models => "Select model".into(),
            Page::Models => "Model".into(),
            Page::Modes => "Mode".into(),
            Page::Picks(subject) => {
                let title = self.selection(subject).map(|selection| selection.title);
                title.unwrap_or_default().into()
            }
        }
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let page = match self.page.clone() {
            Page::Home => self.draw_home(sizing, window, cx).into_any_element(),
            Page::Models => self.draw_models(window, cx),
            Page::Picks(subject) => self.draw_picks(&subject, window, cx).into_any_element(),
            Page::Modes => self.draw_modes_page(window, cx).into_any_element(),
        };
        div()
            .track_focus(&self.focus)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(page)
    }

    fn has_footer(&self) -> bool {
        self.search.is_some()
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(search) = &self.search else {
            return Empty.into_any_element();
        };
        let name = match self.page {
            Page::Models => names::STACK_SEARCH,
            _ => names::PICKS_SEARCH,
        };
        let parts = ["frame", "clear"].map(|part| Name::of(name.as_str(), part));
        let clear = cx.listener(|own, _, window, cx| own.clear_search(window, cx));
        form::search(
            parts.into(),
            &search.field,
            Box::new(clear),
            is_compact(window),
            sizing,
            window,
            cx,
        )
        .into_any_element()
    }

    fn scroll(&self) -> Option<ScrollHandle> {
        Some(if self.page == Page::Models && self.is_one_list() {
            self.rows.handle()
        } else {
            self.scroll.clone()
        })
    }

    fn apart(&self) -> Option<Bounds<Pixels>> {
        let has_list = matches!(self.stack.pane, Some(Pane::Models(..)));
        let is_apart = match self.page {
            Page::Home => self.shows_profiles && self.controls.models.profiles.is_some(),
            Page::Models => !self.is_one_list() && has_list,
            Page::Modes | Page::Picks(_) => false,
        };
        is_apart.then(|| self.place.get())
    }

    fn has_back(&self) -> bool {
        self.page != Page::Home && !self.has_only_models
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go_home(window, cx);
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_searching = !self.searched(cx).trim().is_empty();
        match self.page.escape(is_searching) {
            Escape::Close => return false,
            Escape::GoHome if self.has_only_models => return false,
            Escape::GoHome => self.go_home(window, cx),
            Escape::ClearSearch => self.clear_search(window, cx),
        }
        true
    }

    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.hear(key, window, cx)
    }

    /// It shows its first page while it leaves, as in the original.
    fn left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_only_models {
            self.page = Page::Home;
            self.search = None;
            self.scroll = ScrollHandle::new();
        }
        (self.hear)(Asked::SheetLeft, window, cx);
        cx.notify();
    }
}

type Drawn = Vec<AnyElement>;
