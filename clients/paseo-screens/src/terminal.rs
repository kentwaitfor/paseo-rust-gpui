//! One terminal of the open workspace, with what there is to say about it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, EventEmitter, Focusable, Pixels, Point, Subscription, Task, Window, div,
    px, rgba,
};

use paseo_content::links::{FileTarget, Lead, Origin};
use paseo_protocol::TerminalDefaultColors;
use paseo_terminal::attachment::{Attachment, State, TerminalId};
use paseo_terminal::colors::{Palette, Selection};
use paseo_terminal::keyboard::Held;
use paseo_terminal::paste::quote_path;
use paseo_terminal::paths::MOST as MOST_LINKS;
use paseo_terminal::screen::Rgb;
use paseo_terminal::session::{Abilities, Order, Place, Session};
use paseo_terminal::shared::SharedEngine;
use paseo_terminal::size::Size;
use paseo_terminal::stream::Event;
use paseo_terminal_view::font::TerminalFont;
use paseo_terminal_view::view::{TerminalEvent, TerminalView};
use paseo_ui::color::Color;
use paseo_ui::device::PhoneApp;
use paseo_ui::drop_zone::DropZone;
use paseo_ui::font::line_height;
use paseo_ui::layout::Viewport;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Named;
use paseo_ui::theme::{self, ActiveTheme, Terminal as Theme};
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::Dock;

use crate::daemon::{Daemon, FromTerminal};
use crate::files::{self, Files};
use crate::key_bar::{self, Button, KeyBar};
use crate::names;
use crate::search::Search;
use crate::whereabouts::TookKeyboard;

/// How many lines above the screen are kept. The user can't choose it yet.
const HISTORY: u32 = 10_000;
/// Until the terminal is drawn for the first time.
const SIZE: Size = Size::new(24, 80).expect("both are more than zero");

pub(crate) type View = TerminalView<SharedEngine>;

/// Somebody pressed a path that leads to this file or folder.
pub(crate) struct OpenPath {
    pub(crate) file: FileTarget,
    /// Beside the terminal.
    pub(crate) is_beside: bool,
}

impl EventEmitter<OpenPath> for TerminalPane {}
impl EventEmitter<TookKeyboard> for TerminalPane {}

pub(crate) struct TerminalPane {
    /// Where the workspace is, once somebody knows.
    pub(crate) folder: Option<String>,
    /// The daemon is on this device.
    pub(crate) is_near: bool,
    /// Where the paths under the mouse lead.
    leads: HashMap<String, FileTarget>,
    looking: Option<Task<()>>,
    daemon: Rc<dyn Daemon>,
    session: Session,
    /// `None` without a connection. A new one starts empty, until the daemon sends what is there.
    view: Option<(Entity<View>, [Subscription; 2])>,
    /// What the daemon sends comes for as long as this is there.
    attached: Option<Task<()>>,
    place: Place,
    has_focused: Option<Dock>,
    menu: Option<(Entity<Menu<Act>>, Subscription)>,
    files: Files,
    /// It stays when it is closed, with the text.
    pub(crate) search: Option<Search>,
    pub(crate) keys: KeyBar,
    /// The size is to count once the keyboard of the phone has arrived or left.
    claims_soon: Option<Task<()>>,
    _others: [Subscription; 2],
}

/// What the menu of the right button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Copy,
    Paste,
    SelectAll,
}

impl TerminalPane {
    pub(crate) fn new(id: &str, daemon: Rc<dyn Daemon>, cx: &mut Context<Self>) -> Self {
        let colors = default_colors(&cx.theme().colors.terminal);
        Self {
            folder: None,
            is_near: false,
            leads: HashMap::new(),
            looking: None,
            daemon,
            session: Session::new(TerminalId(id.into()), colors, HISTORY),
            view: None,
            attached: None,
            place: Place::default(),
            has_focused: None,
            menu: None,
            files: Files::default(),
            search: None,
            keys: KeyBar::default(),
            claims_soon: None,
            _others: [
                theme::on_change(cx, Self::follow_theme),
                cx.on_release(|pane, cx| {
                    pane.files.cancel(cx);
                }),
            ],
        }
    }

    /// Takes over where the user is, and what the daemon can do if it is connected. A terminal that
    /// comes to see gets the keyboard if `takes_focus` says where the user is with it.
    pub(crate) fn follow(
        &mut self,
        daemon: Option<Abilities>,
        place: Place,
        takes_focus: Option<Dock>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_connected = self.session.is_connected();
        if daemon.is_none() {
            self.view = None;
            self.menu = None;
            self.search = None;
            if self.files.cancel(cx) {
                files::say_failed("Host is not connected", cx);
            }
        } else if self.view.is_none() {
            self.view = Some(Self::draw_anew(window, cx));
            let held = self.keys.held;
            self.change_view(cx, |view, _| view.hold(held));
        }
        if daemon.is_some() != was_connected {
            let orders = self.session.connected(daemon);
            self.obey(orders, cx);
            cx.notify();
        }
        if self.place != place {
            self.place = place;
            let orders = self.session.moved(place);
            self.obey(orders, cx);
            cx.notify();
        }
        // Only once each time, so that the user can put it elsewhere.
        let takes_focus = takes_focus.filter(|_| place.open && place.focused);
        if takes_focus.is_none() {
            self.has_focused = None;
        } else if self.has_focused != takes_focus
            && let Some((view, _)) = &self.view
        {
            view.focus_handle(cx).focus(window, cx);
            self.has_focused = takes_focus;
        }
    }

    fn draw_anew(window: &mut Window, cx: &mut Context<Self>) -> (Entity<View>, [Subscription; 2]) {
        let theme = cx.theme();
        let palette = palette(&theme.colors.terminal);
        let font = TerminalFont::new(None, Some(theme.font_sizes.code.into()), cx);
        let engine = SharedEngine::new(SIZE, HISTORY as usize);
        let is_app = PhoneApp::is_here(cx);
        let view = cx.new(|cx| {
            let view = TerminalView::new(engine, palette, font, window, cx);
            match is_app {
                true => view.with_text_for_phones(),
                false => view,
            }
        });
        let events = cx.subscribe_in(&view, window, Self::hear_view);
        let keyboard = view.focus_handle(cx);
        let keyboard = cx.on_focus(&keyboard, window, |_, _, cx| cx.emit(TookKeyboard));
        (view, [events, keyboard])
    }

    fn hear_view(
        &mut self,
        _: &Entity<View>,
        event: &TerminalEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let orders = match event {
            // Ctrl+C.
            TerminalEvent::Input(text) if text.contains('\x03') => {
                self.files.cancel(cx);
                self.session.input(text.clone()).into_iter().collect()
            }
            TerminalEvent::Input(text) => self.session.input(text.clone()).into_iter().collect(),
            TerminalEvent::Measured(size) => self.session.measured(*size),
            TerminalEvent::Resize(resize) => self.session.resized(*resize),
            TerminalEvent::Pressed => self.session.used(),
            TerminalEvent::Open(page) => {
                cx.open_url(page);
                return;
            }
            TerminalEvent::LookUp(paths) => {
                self.look_up(paths.clone(), cx);
                return;
            }
            TerminalEvent::OpenPath { path, beside } => {
                if let Some(file) = self.leads.get(path) {
                    cx.emit(OpenPath {
                        file: file.clone(),
                        is_beside: *beside,
                    });
                }
                return;
            }
            TerminalEvent::Menu { at, has_selection } => {
                self.open_menu(*at, *has_selection, window, cx);
                return;
            }
            TerminalEvent::PasteImage(image) => {
                self.paste_file(Task::ready(Ok(files::pasted(image))), cx);
                return;
            }
            TerminalEvent::Find => {
                self.open_search(window, cx);
                return;
            }
            TerminalEvent::HeldUsed => {
                self.keys.held = Held::default();
                cx.notify();
                return;
            }
        };
        self.obey(orders, cx);
    }

    /// Asks one after the other, until enough of them lead somewhere.
    fn look_up(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        let daemon = self.daemon.clone();
        self.looking = Some(cx.spawn(async move |pane, cx| {
            let (mut leads, mut count) = (HashMap::new(), 0);
            for path in &paths {
                let file = match Lead::of(path, Origin::Code, Some(&folder), None) {
                    Lead::File(file) => Some(file),
                    Lead::LookFor(search) => {
                        let found = daemon.find_file(&folder, &search.ending).await;
                        let found = found.ok().flatten();
                        found.map(|found| search.found(&folder, &found))
                    }
                    Lead::Nowhere | Lead::Outside => None,
                };
                if let Some(file) = file {
                    leads.insert(path.clone(), file);
                    count += 1;
                }
                if count == MOST_LINKS {
                    break;
                }
            }
            let _ = pane.update(cx, |pane, cx| {
                pane.leads = leads;
                let leads = &pane.leads;
                if let Some((view, _)) = &pane.view {
                    view.update(cx, |view, cx| {
                        view.know_paths(&paths, |path| leads.contains_key(path), cx);
                    });
                }
            });
        }));
    }

    /// In the original it is a menu of the system, and only the desktop app has it.
    fn open_menu(
        &mut self,
        at: Point<Pixels>,
        has_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = cx.new(|cx| {
            let mut menu = Menu::new(names::TERMINAL_MENU, Opens::Below, cx);
            let copy = Item::new(names::TERMINAL_COPY, "Copy", Act::Copy);
            let entries = vec![
                copy.disabled(!has_selection).into(),
                Item::new(names::TERMINAL_PASTE, "Paste", Act::Paste).into(),
                Entry::Separator,
                Item::new(names::TERMINAL_SELECT_ALL, "Select All", Act::SelectAll).into(),
            ];
            menu.show(entries, cx);
            menu
        });
        menu.update(cx, |menu, cx| menu.open_at(at, window, cx));
        let events = cx.subscribe_in(&menu, window, Self::hear_menu);
        self.menu = Some((menu, events));
        cx.notify();
    }

    fn hear_menu(
        &mut self,
        _: &Entity<Menu<Act>>,
        event: &MenuEvent<Act>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            MenuEvent::Opened => {}
            MenuEvent::Closed => {
                if let Some((view, _)) = &self.view {
                    view.focus_handle(cx).focus(window, cx);
                }
            }
            MenuEvent::Chosen(Act::Copy) => self.change_view(cx, |view, cx| view.copy(cx)),
            MenuEvent::Chosen(Act::Paste) => self.change_view(cx, View::paste),
            MenuEvent::Chosen(Act::SelectAll) => self.change_view(cx, View::select_all),
        }
    }

    /// Also when it is open already: then the user can type another text.
    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_ready = matches!(self.session.state(), Some(State::Attached(_)));
        let Some((view, _)) = self.view.as_ref().filter(|_| is_ready) else {
            return;
        };
        let search = self.search.get_or_insert_with(|| {
            let view = view.clone();
            Search::new(view, window, cx)
        });
        search.open(window, cx);
        cx.notify();
    }

    /// The user pressed one of the buttons below the terminal.
    pub(crate) fn press_button(
        &mut self,
        button: Button,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match button {
            Button::Send(key) => self.change_view(cx, |view, cx| view.press_button(key, cx)),
            Button::Hold(modifier) => {
                self.keys.toggle(modifier);
                let held = self.keys.held;
                self.change_view(cx, |view, _| view.hold(held));
            }
            Button::Paste => {
                self.change_view(cx, View::paste);
                return;
            }
            Button::Keyboard if self.keys.hides => {
                self.keys.hides = false;
                if let Some((view, _)) = &self.view
                    && view.focus_handle(cx).is_focused(window)
                {
                    window.blur(cx);
                }
                window.dismiss_virtual_keyboard();
                cx.notify();
                return;
            }
            Button::Keyboard => self.keys.hides = true,
        }
        self.use_again(window, cx);
        if button == Button::Keyboard {
            window.request_virtual_keyboard();
        }
        cx.notify();
    }

    /// The keyboard goes to the terminal, whose size counts from now on.
    fn use_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((view, _)) = &self.view {
            view.focus_handle(cx).focus(window, cx);
        }
        let orders = self.session.used();
        self.obey(orders, cx);
    }

    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        self.change_view(cx, |view, cx| view.copy(cx));
    }

    /// Makes room for the keyboard of a phone. Tells how much of the end of the window it takes,
    /// together with what the system covers there.
    fn make_room(&mut self, window: &Window, cx: &mut Context<Self>) -> Pixels {
        /// After the last of the times at which the original looks again.
        const ARRIVED: Duration = Duration::from_millis(320);
        let insets = window.insets();
        let covered = key_bar::covered(&insets, PhoneApp::is_here(cx));
        if self.keys.follow_keyboard(covered) {
            let timer = cx.background_executor().timer(ARRIVED);
            self.claims_soon = Some(cx.spawn(async move |pane, cx| {
                timer.await;
                // The tab may be closed.
                let _ = pane.update(cx, |pane, cx| pane.change_view(cx, View::claim_size));
            }));
        }
        insets.safe_area.bottom + covered
    }

    /// Gives a file to the daemon and types where it is. Others that wait go first.
    fn paste_file(&mut self, file: files::Read, cx: &mut Context<Self>) {
        self.files.add(file);
        self.send_files(cx);
    }

    /// A daemon on this device can read the files where they are, and any other one gets them.
    fn take_drop(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_near {
            let paths = paths.iter().map(|path| quote_path(&path.to_string_lossy()));
            let text = paths.collect::<Vec<_>>().join(" ");
            self.change_view(cx, |view, cx| view.insert(&text, cx));
        } else {
            for path in paths {
                let file = files::dropped(path, cx);
                self.paste_file(file, cx);
            }
        }
        if let Some((view, _)) = &self.view {
            view.focus_handle(cx).focus(window, cx);
        }
    }

    fn send_files(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.files.next() else {
            return;
        };
        let task = cx.spawn(async move |pane, cx| {
            let sent = match file.await {
                Ok(file) => {
                    let sending = pane.update(cx, |pane, cx| {
                        let file = pane.files.send(file, cx)?;
                        Ok(pane.daemon.send_file(file, cx))
                    });
                    // The terminal is gone without it.
                    let Ok(sending) = sending else { return };
                    match sending {
                        Ok(sending) => sending.await,
                        Err(why) => Err(why),
                    }
                }
                Err(why) => Err(why),
            };
            let _ = pane.update(cx, |pane, cx| pane.sent(sent, cx));
        });
        self.files.wait_for(task);
    }

    fn sent(&mut self, file: Result<String, String>, cx: &mut Context<Self>) {
        self.files.sent(cx);
        match file {
            Ok(path) => {
                let text = format!("{} ", quote_path(&path));
                self.change_view(cx, |view, cx| view.insert(&text, cx));
                toast::show(Toast::success("File uploaded"), cx);
            }
            Err(why) => files::say_failed(&why, cx),
        }
        self.send_files(cx);
    }

    fn hear_daemon(&mut self, told: FromTerminal, cx: &mut Context<Self>) {
        let orders = match told {
            FromTerminal::Answer(answer) => self.session.answered(&answer),
            FromTerminal::Refused(why) => self.session.failed(why),
            FromTerminal::Ended(exit) => {
                self.keys.held = Held::default();
                self.change_view(cx, |view, _| view.hold(Held::default()));
                self.session.ended(&exit)
            }
            FromTerminal::Frame(frame) => {
                let view = self.view.as_ref().map(|(view, _)| view);
                for event in self.session.read(&frame) {
                    let Some(view) = view else { continue };
                    view.update(cx, |view, cx| match event {
                        Event::ReplayBegins(size) => view.begin_replay(size, cx),
                        Event::Replay(bytes) | Event::Output(bytes) => view.write(bytes, cx),
                        Event::ReplayEnds => view.end_replay(cx),
                    });
                }
                return;
            }
        };
        self.obey(orders, cx);
        cx.notify();
    }

    fn obey(&mut self, orders: Vec<Order>, cx: &mut Context<Self>) {
        for order in orders {
            match order {
                Order::Tell(message) => self.daemon.tell_terminal(message),
                Order::Attach(request) => {
                    let pane = cx.weak_entity();
                    let hear = move |told, cx: &mut App| {
                        // The tab may be closed.
                        let _ = pane.update(cx, |pane, cx| pane.hear_daemon(told, cx));
                    };
                    self.attached = Some(self.daemon.attach(request, Box::new(hear), cx));
                }
                Order::Detach => self.attached = None,
                Order::ClaimSize => self.change_view(cx, View::claim_size),
                Order::Clear => self.change_view(cx, View::clear),
            }
        }
    }

    fn change_view(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut View, &mut Context<View>)) {
        if let Some((view, _)) = &self.view {
            view.update(cx, act);
        }
    }

    /// The user chose another theme, or the system did.
    fn follow_theme(&mut self, cx: &mut Context<Self>) {
        let theme = &cx.theme().colors.terminal;
        let (colors, palette) = (default_colors(theme), palette(theme));
        self.change_view(cx, |view, cx| view.set_palette(palette, cx));
        let orders = self.session.set_colors(colors);
        self.obey(orders, cx);
    }

    /// What to say below the terminal.
    fn problem(&self) -> Option<&str> {
        match self.session.state()? {
            State::Attaching | State::Attached(_) => None,
            State::Exited => Some(Attachment::EXITED),
            State::Failed(why) => Some(why),
        }
    }
}

impl Render for TerminalPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_compact = is_compact(window);
        let room = match is_compact || PhoneApp::is_here(cx) {
            true => self.make_room(window, cx),
            false => px(0.),
        };
        let theme = cx.theme();
        let (colors, sizes) = (&theme.colors, &theme.font_sizes);
        let Some((view, _)) = &self.view else {
            return div()
                .size_full()
                .px_4()
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(sizes.base)
                .line_height(line_height(sizes.base, window))
                .text_color(colors.foreground_muted)
                .child("Host is not connected")
                .named(names::TERMINAL_DISCONNECTED)
                .into_any_element();
        };
        let waits =
            self.problem().is_none() && !matches!(self.session.state(), Some(State::Attached(_)));
        let loading = waits.then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x0000_0029))
                .child(spinner(
                    names::SPINNER,
                    SpinnerSize::Small,
                    colors.foreground_muted,
                ))
                .named(names::TERMINAL_LOADING)
        });
        let problem = self.problem().map(|why| {
            div()
                .flex_none()
                .px_3()
                .py_1()
                .border_t_1()
                .border_color(colors.border)
                .bg(colors.surface1)
                .text_size(sizes.sm)
                .line_height(line_height(sizes.sm, window))
                .text_color(colors.destructive)
                .child(div().line_clamp(2).child(why.to_owned()))
                .named(names::TERMINAL_PROBLEM)
        });
        let selected = PhoneApp::is_here(cx) && view.read(cx).terminal().has_selection();
        let output = div()
            .size_full()
            .child(view.clone())
            .children(self.search.as_ref().and_then(Search::draw))
            .children(loading)
            .children(selected.then(|| key_bar::copy_button(window, cx)));
        let own = cx.weak_entity();
        let takes_files = DropZone::new("terminal-drop", output, move |paths, window, cx| {
            // The terminal may be closing.
            let _ = own.update(cx, |pane, cx| pane.take_drop(paths, window, cx));
        });
        div()
            .size_full()
            .pb(room)
            .flex()
            .flex_col()
            .bg(colors.surface0)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .bg(colors.background)
                    .child(takes_files)
                    .children(self.menu.as_ref().map(|(menu, _)| menu.clone())),
            )
            .children(problem)
            .children(self.keys.draw(is_compact, window, cx))
            .into_any_element()
    }
}

fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

/// What programs hear that ask for the colors.
pub(crate) fn default_colors(theme: &Theme) -> TerminalDefaultColors {
    TerminalDefaultColors {
        foreground: theme.foreground.to_string(),
        background: theme.background.to_string(),
        cursor: Some(theme.cursor.to_string()),
    }
}

fn palette(theme: &Theme) -> Palette {
    let rgb = |color: Color| {
        let ([red, green, blue], _) = color.parts();
        Rgb(red, green, blue)
    };
    let (_, alpha) = theme.selection_background.parts();
    let selection = Selection {
        color: rgb(theme.selection_background),
        alpha,
        text: Some(rgb(theme.selection_foreground)),
    };
    let named = [
        theme.black,
        theme.red,
        theme.green,
        theme.yellow,
        theme.blue,
        theme.magenta,
        theme.cyan,
        theme.white,
        theme.bright_black,
        theme.bright_red,
        theme.bright_green,
        theme.bright_yellow,
        theme.bright_blue,
        theme.bright_magenta,
        theme.bright_cyan,
        theme.bright_white,
    ];
    let [foreground, background] = [theme.foreground, theme.background].map(rgb);
    let [cursor, under_cursor] = [theme.cursor, theme.cursor_accent].map(rgb);
    Palette::new(
        foreground,
        background,
        cursor,
        under_cursor,
        selection,
        named.map(rgb),
    )
}
