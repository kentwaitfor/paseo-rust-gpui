//! The page with all profiles, and which one the form beside it or over it is for.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight,
    KeyDownEvent, Pixels, ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window,
    canvas, div, px,
};
use paseo_client::providers::Catalog;
use paseo_composer::profiles::roster::{Change, Move, listed};
use paseo_protocol::AgentProfile;
use paseo_ui::card::line;
use paseo_ui::form::filter;
use paseo_ui::grab::moves_window;
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Menu, MenuEvent};
use paseo_ui::names::{Name, Named};
use paseo_ui::popover::Opens;
use paseo_ui::question::{Question, ask};
use paseo_ui::reorder::{Reorder, Reordered};
use paseo_ui::scrolled::scrolled;
use paseo_ui::shell::{Room, Shell};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField};
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};

use crate::form::{ProfileForm, Saved};
use crate::names;
use crate::sheet::{ProfileSheet, SheetWish};
use crate::store::ProfileStore;

const MOST: Pixels = px(1080.);
/// As high as the line at the top of the window's other parts.
const TOP_LINE: Pixels = px(36.);
pub(crate) const DRAWER_WIDTH: f32 = 440.;
/// From this width on there is a drawer, and from the next one it stands beside the list.
const LEAST_WITH_DRAWER: f32 = 940.;
const LEAST_WITH_DRAWER_BESIDE: f32 = 1320.;
const LEAST_WITH_COLUMNS: f32 = 720.;

/// Whether the profiles of the daemon can be had.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reach {
    #[default]
    Offline,
    /// It is too old to keep any.
    Unsupported,
    Ready,
}

/// What the form is for.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    New,
    Edit(String),
}

/// What the page has room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    has_drawer: bool,
    /// It stands beside the list, and not over it.
    is_docked: bool,
    is_stacked: bool,
}

impl Frame {
    fn new(is_compact: bool, width: f32, is_open: bool) -> Self {
        let has_drawer = !is_compact && width >= LEAST_WITH_DRAWER;
        let is_docked = has_drawer && width >= LEAST_WITH_DRAWER_BESIDE;
        let list = if is_docked && is_open {
            width - DRAWER_WIDTH
        } else {
            width
        };
        Self {
            has_drawer,
            is_docked,
            // Without a width, nothing has been drawn yet.
            is_stacked: is_compact || (list > 0. && list < LEAST_WITH_COLUMNS),
        }
    }
}

pub(crate) struct Editor {
    pub(crate) form: Entity<ProfileForm>,
    /// Unless it is in the drawer.
    sheet: Option<Entity<ProfileSheet>>,
    _heard: [Subscription; 2],
    _sheet: Option<Subscription>,
}

/// The user agreed to lose what was written until then.
#[derive(Debug, Clone, Copy)]
struct Ticket {
    token: u32,
    revision: u32,
}

/// What the menu of a row offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowAct {
    Edit,
    Duplicate,
    Shift(Move),
    Remove,
}

pub struct ProfilesPage {
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn ProfileStore>>,
    reach: Reach,
    /// `None` until the daemon told them.
    profiles: Option<Vec<AgentProfile>>,
    pub(crate) providers: Option<Catalog>,
    pub(crate) room: Option<Room>,
    width: f32,
    pub(crate) search: Entity<TextField>,
    scroll: ScrollHandle,
    pub(crate) drawer_scroll: ScrollHandle,
    target: Option<Target>,
    /// Another one with each change of the target.
    token: u32,
    /// Something changed while there was no window at hand. The next drawing sees to it.
    is_unsettled: bool,
    is_fresh: bool,
    /// `None` while the profile is not known.
    pub(crate) editor: Option<Editor>,
    pub(crate) menu: Entity<Menu<RowAct>>,
    /// Whose menu it is.
    pub(crate) menu_row: Option<String>,
    pub(crate) more: Entity<Menu<RowAct>>,
    pub(crate) order: Entity<Reorder>,
    focus: FocusHandle,
    pub(crate) drawer_focus: FocusHandle,
}

/// What the form is for has changed, or whether something would be lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorMoved;

impl EventEmitter<EditorMoved> for ProfilesPage {}

impl ProfilesPage {
    pub fn new(shell: &Entity<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let label = "Search profiles";
            let field = TextField::new(names::SEARCH, label, Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(label, cx);
            field
        });
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        let mut menu = |name| {
            let menu = cx.new(|cx| {
                let menu = Menu::new(name, Opens::BelowAtEnd, cx);
                menu.width(px(180.)).sheet_on_phones(None)
            });
            cx.subscribe_in(&menu, window, Self::hear_menu).detach();
            menu
        };
        let (own, more) = (menu(names::ROW_MENU), menu(names::DRAWER_MENU));
        let order = cx.new(|_| Reorder::default());
        cx.observe(&order, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&order, |page, _, Reordered(ids), cx| {
            page.change(Change::Arrange(ids.clone()), cx).detach();
        })
        .detach();
        Self {
            shell: shell.downgrade(),
            store: None,
            reach: Reach::Offline,
            profiles: None,
            providers: None,
            room: None,
            width: 0.,
            search,
            scroll: ScrollHandle::new(),
            drawer_scroll: ScrollHandle::new(),
            target: None,
            token: 0,
            is_unsettled: false,
            is_fresh: false,
            editor: None,
            menu: own,
            menu_row: None,
            more,
            order,
            focus: cx.focus_handle(),
            drawer_focus: cx.focus_handle(),
        }
    }

    /// For another host.
    pub fn set_store(&mut self, store: Option<Rc<dyn ProfileStore>>, cx: &mut Context<Self>) {
        self.store = store;
        self.profiles = None;
        self.providers = None;
        self.start_over(cx);
    }

    /// As the page opens, or when the user left it.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        self.close_editor(cx);
        self.token = self.token.wrapping_add(1);
        self.target = None;
        self.scroll = ScrollHandle::new();
        self.is_fresh = true;
        self.is_unsettled = true;
        cx.notify();
    }

    pub fn set_reach(&mut self, reach: Reach, cx: &mut Context<Self>) {
        if self.reach != reach {
            self.reach = reach;
            if let (Reach::Offline, Some(editor)) = (reach, &self.editor) {
                editor.form.update(cx, |form, _| form.disconnected());
            }
            cx.notify();
        }
    }

    pub fn set_profiles(&mut self, profiles: Option<Vec<AgentProfile>>, cx: &mut Context<Self>) {
        if self.profiles != profiles {
            self.profiles = profiles;
            self.is_unsettled = true;
            cx.notify();
        }
    }

    pub fn set_providers(&mut self, providers: Option<Catalog>, cx: &mut Context<Self>) {
        if let Some(editor) = &self.editor {
            let providers = providers.clone();
            editor
                .form
                .update(cx, |form, cx| form.follow(providers, cx));
        }
        self.providers = providers;
        cx.notify();
    }

    pub fn fit(&mut self, room: Room) {
        self.room = Some(room);
    }

    fn is_compact(&self) -> bool {
        self.room.as_ref().is_some_and(|room| room.is_compact)
    }

    fn frame(&self) -> Frame {
        Frame::new(self.is_compact(), self.width, self.target.is_some())
    }

    pub(crate) fn is_docked(&self) -> bool {
        self.frame().is_docked
    }

    pub(crate) fn is_stacked(&self) -> bool {
        self.frame().is_stacked
    }

    pub(crate) fn kept(&self) -> &[AgentProfile] {
        self.profiles.as_deref().unwrap_or_default()
    }

    /// The profile that the form changes, if it is still there.
    pub(crate) fn edited(&self) -> Option<&AgentProfile> {
        let Some(Target::Edit(id)) = &self.target else {
            return None;
        };
        self.kept().iter().find(|profile| profile.id == *id)
    }

    /// Whether leaving this page would lose something.
    pub fn is_changed(&self, cx: &App) -> bool {
        let editor = self.editor.as_ref();
        editor.is_some_and(|editor| editor.form.read(cx).is_changed())
    }

    /// Asks before something is lost. Ends with true if the page can be left.
    pub fn may_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let agreed = self.agree(window, cx);
        cx.spawn_in(window, async move |page, cx| {
            let Some(ticket) = agreed.await else {
                return false;
            };
            let left = page.update_in(cx, |page, window, cx| page.apply(ticket, None, window, cx));
            left.unwrap_or(true)
        })
    }

    fn agree(&self, window: &mut Window, cx: &mut Context<Self>) -> Task<Option<Ticket>> {
        let now = |page: &Self, cx: &App| {
            let editor = page.editor.as_ref();
            Ticket {
                token: page.token,
                revision: editor.map_or(0, |editor| editor.form.read(cx).revision()),
            }
        };
        let ticket = now(self, cx);
        if !self.is_changed(cx) {
            return Task::ready(Some(ticket));
        }
        let text = "You have unsaved changes to this profile.";
        let question = Question::new("Discard changes?", text, "Discard");
        let answer = ask(question, window, cx);
        cx.spawn(async move |page, cx| {
            if !answer.await {
                return None;
            }
            let after = page.read_with(cx, |page, cx| now(page, cx)).ok()?;
            let is_same = after.token == ticket.token && after.revision == ticket.revision;
            is_same.then_some(ticket)
        })
    }

    /// False if the user went on writing, or to another profile.
    fn apply(
        &mut self,
        ticket: Ticket,
        next: Option<Target>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.token != ticket.token {
            return false;
        }
        if let Some(editor) = &self.editor {
            let form = editor.form.read(cx);
            if form.is_changed() && form.revision() != ticket.revision {
                return false;
            }
        }
        self.commit(next, window, cx);
        true
    }

    fn commit(&mut self, next: Option<Target>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_editor(cx);
        self.token = self.token.wrapping_add(1);
        self.target = next;
        self.drawer_scroll = ScrollHandle::new();
        self.settle(window, cx);
        cx.emit(EditorMoved);
    }

    fn close_editor(&mut self, cx: &mut Context<Self>) {
        // First, because the sheet tells when it leaves.
        let editor = self.editor.take();
        if let Some(sheet) = editor.and_then(|editor| editor.sheet) {
            sheet.update(cx, ProfileSheet::leave);
        }
    }

    /// Goes there, but asks first if something would be lost.
    fn go(&mut self, next: Option<Target>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_changed(cx) {
            self.commit(next, window, cx);
            return;
        }
        let agreed = self.agree(window, cx);
        cx.spawn_in(window, async move |page, cx| {
            if let Some(ticket) = agreed.await {
                // There may be no page any more.
                let _ = page.update_in(cx, |page, window, cx| {
                    page.apply(ticket, next, window, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Some(Target::New), window, cx);
    }

    /// Opens the form for a profile, as the daemon's profiles are known.
    pub fn edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let target = Some(Target::Edit(id.to_owned()));
        if self.target != target {
            self.go(target, window, cx);
        }
    }

    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(None, window, cx);
    }

    /// The profile before the edited one or after it.
    pub(crate) fn beside(&self, is_after: bool) -> Option<&AgentProfile> {
        let edited = self.edited()?;
        let kept = self.kept();
        let at = kept.iter().position(|profile| profile.id == edited.id)?;
        let to = if is_after { at + 1 } else { at.checked_sub(1)? };
        kept.get(to)
    }

    pub(crate) fn step(&mut self, is_after: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.beside(is_after).map(|profile| profile.id.clone()) {
            self.go(Some(Target::Edit(id)), window, cx);
        }
    }

    /// Brings the form in line with what it is for and with the room for it.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_unsettled = false;
        if std::mem::take(&mut self.is_fresh) {
            self.search
                .update(cx, |search, cx| search.set_text("", window, cx));
        }
        let is_known = match &self.target {
            Some(Target::New) => true,
            Some(Target::Edit(_)) => self.edited().is_some(),
            None => false,
        };
        if !is_known {
            self.close_editor(cx);
        } else if self.editor.is_none()
            && let Some(store) = self.store.clone()
        {
            let profile = self.edited().cloned();
            let providers = self.providers.clone();
            let form =
                cx.new(|cx| ProfileForm::new(profile.as_ref(), providers, store, window, cx));
            let around = vec![self.drawer_focus.clone(), self.focus.clone()];
            form.update(cx, |form, _| form.around = around);
            let moved = cx.observe(&form, |_, _, cx| {
                cx.emit(EditorMoved);
                cx.notify();
            });
            let saved = cx.subscribe_in(&form, window, |page, form, Saved, window, cx| {
                let editor = page.editor.as_ref();
                if editor.is_some_and(|editor| editor.form == *form) {
                    page.commit(None, window, cx);
                }
            });
            self.editor = Some(Editor {
                form,
                sheet: None,
                _heard: [moved, saved],
                _sheet: None,
            });
            if self.frame().has_drawer && !self.is_docked() {
                self.drawer_focus.focus(window, cx);
            }
        }
        self.settle_sheet(window, cx);
        cx.notify();
    }

    fn settle_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let has_drawer = self.frame().has_drawer;
        let Some(editor) = &mut self.editor else {
            return;
        };
        if has_drawer {
            editor._sheet = None;
            if let Some(sheet) = editor.sheet.take() {
                sheet.update(cx, ProfileSheet::give_up);
            }
        } else if editor.sheet.is_none() {
            let form = editor.form.clone();
            let sheet = cx.new(|cx| ProfileSheet::new(form, cx));
            editor._sheet = Some(cx.subscribe_in(&sheet, window, Self::hear_sheet));
            editor.sheet = Some(sheet.clone());
            let _ = self.shell.update(cx, |shell, cx| {
                shell.open_sheet(names::SHEET, sheet, window, cx);
            });
        }
    }

    fn hear_sheet(
        &mut self,
        sheet: &Entity<ProfileSheet>,
        wish: &SheetWish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = self.editor.as_ref().and_then(|own| own.sheet.as_ref());
        if own != Some(sheet) {
            return;
        }
        match wish {
            SheetWish::Close => self.close(window, cx),
            SheetWish::Remove => self.act_on_edited(RowAct::Remove, window, cx),
            SheetWish::Left => self.commit(None, window, cx),
        }
    }

    fn hear_menu(
        &mut self,
        menu: &Entity<Menu<RowAct>>,
        event: &MenuEvent<RowAct>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let MenuEvent::Chosen(act) = event {
            if *menu == self.more {
                self.act_on_edited(*act, window, cx);
            } else if let Some(id) = self.menu_row.clone() {
                self.act(&id, *act, window, cx);
            }
        }
        cx.notify();
    }

    fn act_on_edited(&mut self, act: RowAct, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.edited().map(|profile| profile.id.clone()) {
            self.act(&id, act, window, cx);
        }
    }

    fn act(&mut self, id: &str, act: RowAct, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            RowAct::Edit => self.edit(id, window, cx),
            RowAct::Duplicate => self.duplicate(id.to_owned(), window, cx),
            RowAct::Shift(to) => {
                self.change(Change::Shift(id.to_owned(), to), cx).detach();
            }
            RowAct::Remove => self.remove(id.to_owned(), window, cx),
        }
    }

    /// Ends with whether the daemon changed something. A failure is told in a toast.
    fn change(&self, change: Change, cx: &mut Context<Self>) -> Task<bool> {
        let Some(store) = &self.store else {
            return Task::ready(false);
        };
        let changed = store.change(change, cx);
        cx.spawn(async move |_, cx| match changed.await {
            Ok(is_changed) => is_changed,
            Err(why) => {
                cx.update(|cx| unable_to_save(&why, cx));
                false
            }
        })
    }

    fn duplicate(&self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = &self.store else {
            return;
        };
        let copy = store.new_id();
        let agreed = self.agree(window, cx);
        cx.spawn_in(window, async move |page, cx| {
            let Some(ticket) = agreed.await else {
                return;
            };
            let change = Change::Duplicate {
                id,
                copy: copy.clone(),
            };
            let Ok(changed) = page.update(cx, |page, cx| page.change(change, cx)) else {
                return;
            };
            if changed.await {
                let _ = page.update_in(cx, |page, window, cx| {
                    page.apply(ticket, Some(Target::Edit(copy)), window, cx);
                });
            }
        })
        .detach();
    }

    fn remove(&self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.kept().iter().find(|profile| profile.id == id) else {
            return;
        };
        let answer = ask(remove_question(&profile.name), window, cx);
        cx.spawn_in(window, async move |page, cx| {
            if !answer.await {
                return;
            }
            let change = Change::Remove(id.clone());
            let Ok(changed) = page.update(cx, |page, cx| page.change(change, cx)) else {
                return;
            };
            if changed.await {
                let _ = page.update_in(cx, |page, window, cx| {
                    if page.target == Some(Target::Edit(id)) {
                        page.commit(None, window, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// The button beside the title. In a narrow window that is not on this page.
    pub fn add_button(
        page: &Entity<Self>,
        sizing: paseo_ui::layout::Sizing,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        page.read(cx).add_control(page.clone(), sizing, window, cx)
    }

    fn add_control(
        &self,
        page: Entity<Self>,
        sizing: paseo_ui::layout::Sizing,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        if self.reach != Reach::Ready {
            return None;
        }
        let button = TextButton::new(names::ADD, "New profile", Look::Second)
            .icon(Icon::Plus)
            .spoken("Add agent profile")
            .disabled(self.profiles.is_none())
            .draw(sizing, window, cx)
            .on_click(Box::new(move |_, window, cx| {
                page.update(cx, |page, cx| page.add(window, cx));
            }));
        Some(button.into_any_element())
    }

    fn text(&self, text: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        div()
            .text_size(size)
            .line_height(line(size, window))
            .text_color(theme.colors.foreground_muted)
            .child(text.into())
    }

    /// A card without rows.
    fn note(&self, text: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
        div()
            .px_4()
            .py_6()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .child(self.text(text, window, cx))
    }

    fn card(&self, room: &Room, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.profiles.is_none() {
            return self.note("Loading...", window, cx).into_any_element();
        }
        if self.kept().is_empty() {
            let text = "No profiles yet. Add one to start agents from a saved provider and model.";
            let add = TextButton::new(names::EMPTY_ADD, "New profile", Look::Second)
                .icon(Icon::Plus)
                .draw(room.sizing, window, cx)
                .on_click(Box::new(cx.listener(|page, _, window, cx| {
                    page.add(window, cx);
                })));
            return self
                .note(text, window, cx)
                .child(div().mt_2().child(add))
                .named(names::EMPTY)
                .into_any_element();
        }
        let query = self.search.read(cx).text().trim().to_owned();
        let entries = listed(self.kept(), &query, self.providers.as_deref());
        if entries.is_empty() {
            let text = format!("No profiles match \"{query}\"");
            return self
                .note(text, window, cx)
                .named(names::NO_MATCHES)
                .into_any_element();
        }
        self.roster(&entries, query.is_empty(), room.sizing, window, cx)
            .into_any_element()
    }

    fn body(&self, room: &Room, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.reach != Reach::Ready {
            let text = match self.reach {
                Reach::Unsupported => {
                    "This host runs a daemon that does not support agent profiles yet"
                }
                _ => "Connect to this host to manage agent profiles",
            };
            let note = self.note(text, window, cx);
            return paseo_ui::card::card(cx.theme())
                .child(note)
                .named(names::UNAVAILABLE)
                .into_any_element();
        }
        let search = (!self.kept().is_empty()).then(|| {
            let clear = cx.listener(|page, _, window, cx| {
                page.search.update(cx, |search, cx| {
                    search.set_text("", window, cx);
                    search.focus(window, cx);
                });
            });
            let frame = Name::of(names::SEARCH.as_str(), "frame");
            let named = (frame, names::SEARCH_CLEAR);
            let clear = Box::new(clear);
            filter(named, &self.search, clear, room.sizing, window, cx)
        });
        let card = self.card(room, window, cx);
        let card = paseo_ui::card::card(cx.theme())
            .child(card)
            .named(names::CARD);
        div()
            .named(names::SECTION)
            .flex()
            .flex_col()
            .gap_4()
            .children(search)
            .child(card)
            .into_any_element()
    }

    fn description(&self, cx: &App) -> gpui::Stateful<Div> {
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        div()
            .named(names::DESCRIPTION)
            .text_size(size)
            .line_height((size * 1.45).round())
            .text_color(theme.colors.foreground_muted)
            .child(
                "Save agent settings that you can pick quickly and that agents can use to \
                 delegate work",
            )
    }

    fn title(&self, room: &Room, window: &Window, cx: &Context<Self>) -> Div {
        let size = cx.theme().font_sizes.xl4;
        let title = div()
            .named(names::TITLE)
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(size)
            .line_height(line(size, window))
            .font_weight(FontWeight::MEDIUM)
            .child("Agent profiles");
        let add = self.add_control(cx.entity(), room.sizing, window, cx);
        let row = div().ml_1().flex().items_center().gap_4();
        let row = row.child(title).children(add);
        let about = self.description(cx).ml_1().mt(px(6.));
        div().mb_6().child(row).child(about)
    }

    /// The list, in a window that has room for more than it.
    fn pane(&self, room: &Room, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let title = self.title(room, window, cx);
        let body = self.body(room, window, cx);
        let column = div()
            .w_full()
            .max_w(MOST)
            .mx_auto()
            .p_4()
            .pt_6()
            .pb(px(16. + room.insets.bottom))
            .child(title)
            .child(body);
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .pt(px(room.insets.top))
            .flex()
            .flex_col()
            .child(moves_window(div()).flex_none().h(TOP_LINE))
            .child(
                div()
                    .named(names::SCROLL)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(scrolled(&self.scroll, column)),
            )
    }

    /// Learns how wide the page is.
    fn measure(cx: &Context<Self>) -> impl IntoElement + use<> {
        let page = cx.weak_entity();
        canvas(
            move |bounds: Bounds<Pixels>, window, cx| {
                window.defer(cx, move |window, cx| {
                    let _ = page.update(cx, |page, cx| {
                        let width = f32::from(bounds.size.width);
                        if page.width != width {
                            page.width = width;
                            page.settle_sheet(window, cx);
                            cx.notify();
                        }
                    });
                });
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let has_drawer = self.editor.is_some() && self.frame().has_drawer;
        if event.keystroke.key != "escape" || !has_drawer {
            return;
        }
        cx.stop_propagation();
        let editor = self.editor.as_ref();
        if editor.is_some_and(|editor| !editor.form.read(cx).is_saving()) {
            self.close(window, cx);
        }
    }
}

impl Render for ProfilesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(room) = self.room else {
            return div().into_any_element();
        };
        if self.is_unsettled {
            cx.defer_in(window, Self::settle);
        }
        let page = div()
            .named(names::PAGE)
            .track_focus(&self.focus)
            .relative()
            .on_key_down(cx.listener(Self::hear_key));
        if room.is_compact {
            let about = self.description(cx).mb_4();
            let body = self.body(&room, window, cx);
            return page
                .child(Self::measure(cx))
                .child(about)
                .child(body)
                .into_any_element();
        }
        let frame = self.frame();
        let pane = self.pane(&room, window, cx);
        let drawer = frame.has_drawer.then(|| self.drawer(&room, window, cx));
        page.size_full()
            .flex()
            .child(Self::measure(cx))
            .child(pane)
            .children(drawer.flatten())
            .into_any_element()
    }
}

/// Asks before a profile goes.
pub fn remove_question(name: &str) -> Question {
    let text = format!("Remove \"{name}\"?");
    Question::new("Remove profile?", text, "Remove")
}

/// Tells why a change of the profiles did not work.
pub fn unable_to_save(why: &str, cx: &mut App) {
    let text = if why.is_empty() {
        "Unable to save".to_owned()
    } else {
        format!("Unable to save: {why}")
    };
    toast::show(Toast::error(text), cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_page_has_a_drawer_and_a_wider_one_has_it_beside_the_list() {
        let frame = |has_drawer, is_docked, is_stacked| Frame {
            has_drawer,
            is_docked,
            is_stacked,
        };
        assert_eq!(Frame::new(false, 0., false), frame(false, false, false));
        assert_eq!(Frame::new(false, 719., false), frame(false, false, true));
        assert_eq!(Frame::new(false, 720., true), frame(false, false, false));
        assert_eq!(Frame::new(false, 940., true), frame(true, false, false));
        assert_eq!(Frame::new(false, 1320., true), frame(true, true, false));
        assert_eq!(Frame::new(true, 1320., true), frame(false, false, true));
    }
}
