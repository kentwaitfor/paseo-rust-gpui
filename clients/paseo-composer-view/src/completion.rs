//! The list over the box while somebody writes a command or the name of a file.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Empty, EventEmitter, HighlightStyle, Pixels, Role,
    ScrollStrategy, SharedString, Size, StyledText, Task, UniformListScrollHandle, Window, div, px,
    relative, uniform_list,
};
use paseo_completion::{
    Chosen, Commands as Shown, Entry, File, Files, Key, Menu, Missing, Pick, Place, Provided,
    REVEAL, SEARCH_DELAY, Sign, Status, Typed,
};
use paseo_ui::control::{Control, Ring};
use paseo_ui::floating::above;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use web_time::Instant;

use crate::names;
use crate::sizes::{Sizes, is_compact};

const ROW: Pixels = px(36.);
const STATUS: Pixels = px(44.);
const MOST: Pixels = px(220.);
/// One row with what is around it.
const LEAST: Pixels = px(46.);
/// From the box, and from the top of the window.
const DISTANCE: Pixels = px(12.);
/// Above the first row and below the last one, with the line around the list.
const AROUND_ROWS: Pixels = px(10.);
/// How long files that were found stay what a search for the same text gives.
const FRESH: Duration = Duration::from_secs(15);

/// The commands of the provider, as far as they are known.
#[derive(Debug, Clone, Default)]
pub enum Commands {
    #[default]
    Loading,
    Failed(SharedString),
    Ready(Rc<[Provided]>),
    /// An agent that does not exist yet needs this first.
    Missing(Missing),
}

/// What the box can offer.
#[derive(Debug, Clone, Default)]
pub struct Offers {
    pub commands: Commands,
    /// The name of the provider.
    pub provider: Option<String>,
    /// Whether Paseo's own commands can run. They are about an agent that exists.
    pub has_own: bool,
    /// Whether files can be looked for.
    pub has_files: bool,
    pub is_connected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CompletionEvent {
    Chosen(Pick),
    /// Somebody begins to write a command.
    Command,
    /// Look for files with this text.
    Search(String),
    /// Ask for the commands again.
    Retry,
}

/// The files of the last searches.
#[derive(Default)]
struct Found {
    files: Option<Rc<[File]>>,
    /// Why the last one failed.
    error: Option<String>,
    /// The last one that was asked for, and when.
    asked: Option<(String, Instant)>,
    /// What is typed now, and what was when nothing changed for [`SEARCH_DELAY`].
    typed: String,
    settled: String,
    settling: Option<Task<()>>,
}

pub(crate) struct Completion {
    offers: Offers,
    typed: Option<Typed>,
    menu: Option<Menu>,
    is_covered: bool,
    chosen: Chosen,
    found: Found,
    is_revealed: bool,
    revealing: Option<Task<()>>,
    rows: UniformListScrollHandle,
}

impl EventEmitter<CompletionEvent> for Completion {}

impl Completion {
    pub(crate) fn new() -> Self {
        Self {
            offers: Offers::default(),
            typed: None,
            menu: None,
            is_covered: false,
            chosen: Chosen::default(),
            found: Found::default(),
            is_revealed: false,
            revealing: None,
            rows: UniformListScrollHandle::new(),
        }
    }

    pub(crate) fn offer(&mut self, offers: Offers, cx: &mut Context<Self>) {
        self.offers = offers;
        self.refresh(cx);
    }

    pub(crate) fn set_covered(&mut self, is_covered: bool, cx: &mut Context<Self>) {
        self.is_covered = is_covered;
        cx.notify();
    }

    /// Hears what the caret is in now. With `None`, there is nothing to offer.
    pub(crate) fn follow(&mut self, typed: Option<Typed>, cx: &mut Context<Self>) {
        self.chosen.follow(typed.as_ref().map(Typed::query));
        let was_command = self.is_command();
        self.typed = typed;
        if self.is_command() && !was_command {
            cx.emit(CompletionEvent::Command);
        }
        self.wait_for_commands(cx);
        self.settle(cx);
        self.refresh(cx);
    }

    /// Whether the caret is in a command.
    pub(crate) fn is_command(&self) -> bool {
        matches!(self.typed, Some(Typed::Command(_)))
    }

    fn wait_for_commands(&mut self, cx: &Context<Self>) {
        if !self.is_command() {
            self.is_revealed = false;
            self.revealing = None;
        } else if self.revealing.is_none() {
            self.revealing = Some(cx.spawn(async |own, cx| {
                cx.background_executor().timer(REVEAL).await;
                // The box may be gone by then.
                let _ = own.update(cx, |own, cx| {
                    own.is_revealed = true;
                    own.refresh(cx);
                });
            }));
        }
    }

    /// Waits until somebody stops typing.
    fn settle(&mut self, cx: &Context<Self>) {
        let query = match &self.typed {
            Some(Typed::File(mention)) => mention.query.as_str(),
            _ => "",
        };
        if self.found.typed == query {
            return;
        }
        self.found.typed = query.to_owned();
        self.found.settling = Some(cx.spawn(async |own, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            // The box may be gone by then.
            let _ = own.update(cx, |own, cx| {
                own.found.settled.clone_from(&own.found.typed);
                own.refresh(cx);
            });
        }));
    }

    /// Asks for files that are not known yet.
    fn search(&mut self, cx: &mut Context<Self>) {
        let is_wanted = matches!(self.typed, Some(Typed::File(_)))
            && self.offers.has_files
            && self.offers.is_connected;
        let now = cx.background_executor().now();
        let found = &mut self.found;
        let is_known = found.asked.as_ref().is_some_and(|(query, at)| {
            *query == found.settled && now.saturating_duration_since(*at) < FRESH
        });
        if is_wanted && !is_known {
            found.asked = Some((found.settled.clone(), now));
            found.error = None;
            cx.emit(CompletionEvent::Search(found.settled.clone()));
        }
    }

    /// What came of a search, unless there was another one since.
    pub(crate) fn found(
        &mut self,
        query: &str,
        files: Result<Vec<File>, String>,
        cx: &mut Context<Self>,
    ) {
        let found = &mut self.found;
        if found
            .asked
            .as_ref()
            .is_some_and(|(asked, _)| asked == query)
        {
            match files {
                Ok(files) => found.files = Some(files.into()),
                Err(why) => found.error = Some(why),
            }
            self.refresh(cx);
        }
    }

    fn make(&self) -> Option<Menu> {
        let offers = &self.offers;
        match self.typed.as_ref()? {
            Typed::Command(slash) => {
                let commands = match &offers.commands {
                    Commands::Loading => Shown::Loading {
                        is_revealed: self.is_revealed,
                    },
                    Commands::Failed(why) => Shown::Failed(why),
                    Commands::Ready(commands) => Shown::Ready(commands),
                    Commands::Missing(what) => Shown::Missing(*what),
                };
                let place = match (slash.is_at_start(), offers.has_own) {
                    (false, _) => Place::Inline,
                    (true, true) => Place::Start,
                    (true, false) => Place::StartOfDraft,
                };
                let provider = offers.provider.as_deref();
                Menu::of_commands(commands, place, &slash.query, provider)
            }
            Typed::File(_) => offers.has_files.then(|| {
                let found = &self.found;
                Menu::of_files(match (&found.error, &found.files) {
                    (Some(why), _) => Files::Failed(why),
                    (None, Some(files)) => Files::Found(files),
                    (None, None) => Files::Searching,
                })
            }),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.search(cx);
        let menu = self.make();
        if menu == self.menu {
            return;
        }
        let picks = |menu: &Option<Menu>| -> Vec<Pick> {
            let entries = menu.iter().flat_map(Menu::entries);
            entries.map(|entry| entry.pick.clone()).collect()
        };
        // Other entries begin next to the text again.
        if picks(&menu) != picks(&self.menu) {
            self.rows = UniformListScrollHandle::new();
            self.rows.scroll_to_bottom();
        }
        self.menu = menu;
        cx.notify();
    }

    fn entries(&self) -> &[Entry] {
        self.menu.as_ref().map_or(&[], Menu::entries)
    }

    /// Moves to another entry. False if there are none.
    pub(crate) fn go(&mut self, key: Key, cx: &mut Context<Self>) -> bool {
        let count = self.entries().len();
        self.chosen.go(key, count);
        let Some(at) = self.chosen.index(count) else {
            return false;
        };
        self.rows.scroll_to_item(at, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    /// Takes the entry that the keys are on. False if there are none.
    pub(crate) fn choose(&self, cx: &mut Context<Self>) -> bool {
        let entries = self.entries();
        let entry = self
            .chosen
            .index(entries.len())
            .and_then(|at| entries.get(at));
        if let Some(entry) = entry {
            cx.emit(CompletionEvent::Chosen(entry.pick.clone()));
        }
        entry.is_some()
    }

    /// Whether Escape takes the text away, which is so for a command alone.
    pub(crate) fn clears(&self) -> bool {
        let is_command = |typed: &Typed| matches!(typed, Typed::Command(own) if own.is_at_start());
        !self.entries().is_empty() && self.typed.as_ref().is_some_and(is_command)
    }
}

impl Completion {
    fn draw(&self, room: Size<Pixels>, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let most = room.height.min(MOST).max(LEAST);
        let list = div()
            .named(names::COMPLETION)
            .occlude()
            .w(room.width)
            .max_h(most)
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border_accent)
            .bg(theme.colors.surface1)
            .shadow(vec![theme.shadows.md.cast()]);
        match &self.menu {
            Some(Menu::Entries(entries)) => {
                let count = entries.len();
                let rows = cx.processor(|own, range, window, cx| own.draw_rows(range, window, cx));
                let rows = uniform_list("entries", count, rows)
                    .flex_1()
                    .min_h_0()
                    .py_1()
                    .track_scroll(&self.rows);
                let height = ROW * count + AROUND_ROWS;
                list.h(height.min(most)).child(rows).into_any_element()
            }
            Some(Menu::Status(status)) => {
                let status = Self::draw_status(status, window, cx);
                list.child(status).into_any_element()
            }
            None => list.into_any_element(),
        }
    }

    fn draw_rows(
        &self,
        range: Range<usize>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let entries = self.entries();
        let chosen = self.chosen.index(entries.len());
        let highlight = cx.theme().colors.surface2;
        let rows = entries.iter().enumerate().skip(range.start);
        let rows = rows.take(range.len()).map(|(at, entry)| {
            let pick = entry.pick.clone();
            let named = if entry.description.is_empty() {
                entry.label.clone()
            } else {
                format!("{}, {}", entry.label, entry.description)
            };
            draw_entry(entry, window, cx)
                .named(names::completion(&entry.label))
                .role(Role::ListBoxOption)
                .aria_label(named)
                .aria_selected(chosen == Some(at))
                .when(chosen == Some(at), |row| row.bg(highlight))
                .hover(move |row| row.bg(highlight))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(CompletionEvent::Chosen(pick.clone()));
                }))
                .into_any_element()
        });
        rows.collect()
    }

    fn draw_status(status: &Status, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let size = theme.font_sizes.sm;
        let row = div()
            .min_h(STATUS)
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_2()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(muted);
        let text = |text: &str| div().line_clamp(2).child(SharedString::from(text));
        match status {
            Status::Loading(message) => {
                let ring = spinner(names::COMPLETION_SPINNER, SpinnerSize::Tiny, muted);
                row.named(names::COMPLETION_LOADING)
                    .child(cell().child(ring))
                    .child(text(message).flex_1().min_w_0())
                    .into_any_element()
            }
            Status::Nothing(message) => row
                .child(text(message).flex_1().min_w_0())
                .into_any_element(),
            Status::Failed {
                title,
                reason,
                can_retry,
            } => {
                let title = text(title).text_color(theme.colors.foreground);
                let reason = (!reason.is_empty()).then(|| text(reason));
                let words = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(title)
                    .children(reason);
                row.named(names::COMPLETION_ERROR)
                    .child(cell().child(glyph(Icon::CircleAlert, theme)))
                    .child(words)
                    .children(can_retry.then(|| Self::draw_retry(window, cx)))
                    .into_any_element()
            }
        }
    }

    /// Its text takes the size of what is around it.
    fn draw_retry(window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let front = theme.colors.foreground;
        let sizing = Sizes::now(window, cx).sizing;
        let height = match sizing {
            Sizing::Pointer => px(28.),
            Sizing::Touch => px(32.),
        };
        let button = div()
            .named(names::COMPLETION_RETRY)
            .role(Role::Button)
            .aria_label("Retry")
            .flex_none()
            .h(height)
            .px(px(13.))
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::FULL)
            .bg(theme.colors.surface3)
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(front)
            .active(|style| style.opacity(0.85))
            .child(Icon::RotateCw.draw(icon::SM, sizing).text_color(front))
            .child("Retry");
        let press = cx.listener(|_, _, _, cx| cx.emit(CompletionEvent::Retry));
        Control::new(names::COMPLETION_RETRY, button, Ring::Around(radius::FULL))
            .on_click(Box::new(press))
    }
}

/// Where the picture of a row is.
fn cell() -> Div {
    div().flex_none().w_4().flex().justify_center()
}

fn glyph(icon: Icon, theme: &Theme) -> gpui::Svg {
    let drawing = icon.draw(px(14.), Sizing::Pointer);
    drawing.text_color(theme.colors.foreground_muted)
}

const fn picture(sign: Sign) -> Icon {
    match sign {
        Sign::Command => Icon::SquareSlash,
        Sign::Skill => Icon::Sparkles,
        Sign::Archive => Icon::Archive,
        Sign::NewDraft => Icon::SquarePen,
        Sign::File => Icon::File,
        Sign::Folder => Icon::Folder,
    }
}

fn draw_entry(entry: &Entry, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let muted = theme.colors.foreground_muted;
    let mark = HighlightStyle {
        background_color: Some(theme.colors.surface3.into()),
        ..HighlightStyle::default()
    };
    let marks = entry.marks.iter().map(|part| (part.clone(), mark));
    let label = StyledText::new(entry.label.clone()).with_highlights(marks);
    let label = div()
        .flex_none()
        .max_w(relative(0.6))
        .truncate()
        .text_size(base)
        .line_height(line_height(base, window))
        .text_color(theme.colors.foreground)
        .child(label);
    // A narrow window has no room for it.
    let has_hint = !entry.hint.is_empty() && !is_compact(window);
    let hint = has_hint.then(|| {
        div()
            .flex_none()
            .max_w(relative(0.3))
            .truncate()
            .child(entry.hint.clone())
    });
    let description = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .child(entry.description.clone());
    let tag = entry.tag.map(|tag| {
        div()
            .flex_none()
            .px(px(6.))
            .py(px(1.))
            .rounded(radius::FULL)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface3)
            .child(tag)
    });
    div()
        .w_full()
        .h(ROW)
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .text_size(small)
        .line_height(line_height(small, window))
        .text_color(muted)
        .child(cell().child(glyph(picture(entry.sign), theme)))
        .child(label)
        .children(hint)
        .child(description)
        .children(tag)
}

impl Render for Completion {
    /// Over the element that this is a child of.
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.menu.is_none() || self.is_covered {
            return Empty.into_any_element();
        }
        let own = cx.entity();
        above(DISTANCE, move |room, window, cx| {
            own.update(cx, |own, cx| own.draw(room, window, cx))
        })
        .into_any_element()
    }
}
