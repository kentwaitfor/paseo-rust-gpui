//! The report about the app, in a sheet. It is only shown and copied, and goes nowhere by itself.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, ClipboardItem, Context, Div, Entity, EventEmitter, Pixels, ScrollHandle, SharedString,
    Task, WeakEntity, Window, div, px,
};
use paseo_ui::button::{Place, busy_button, icon_button};
use paseo_ui::content::{Choices, Listing, Rows, Selection, Tone, selectable};
use paseo_ui::control::{Control, Press, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::{Name, Named};
use paseo_ui::scroller::sideways;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::toast::{self, Toast};

use crate::names;

/// Of the report, without the lines around it.
const MOST: Pixels = px(520.);

/// How far the report is with a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Running,
    Done,
    Failed,
}

struct Part {
    id: String,
    label: SharedString,
    stage: Stage,
}

enum State {
    /// The parts that were begun, in their order.
    Collecting(Vec<Part>),
    Ready(Report),
}

struct Report {
    text: String,
    listing: Entity<Listing>,
    selection: Entity<Selection>,
}

/// Collects a report and tells the sheet about it, with [`Diagnostics::progress`] and
/// [`Diagnostics::finish`]. Without its task it stops.
pub type Collect = Rc<dyn Fn(WeakEntity<Diagnostics>, &mut App) -> Task<()>>;

/// It begins as soon as it is made.
pub struct Diagnostics {
    collect: Collect,
    state: State,
    _work: Task<()>,
    down: ScrollHandle,
    across: ScrollHandle,
}

impl EventEmitter<Done> for Diagnostics {}

impl Diagnostics {
    pub fn new(collect: Collect, cx: &mut Context<Self>) -> Self {
        let work = collect(cx.weak_entity(), cx);
        Self {
            collect,
            state: State::Collecting(Vec::new()),
            _work: work,
            down: ScrollHandle::new(),
            across: ScrollHandle::new(),
        }
    }

    /// Collects it anew.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.state = State::Collecting(Vec::new());
        self.down = ScrollHandle::new();
        self.across = ScrollHandle::new();
        self._work = (self.collect)(cx.weak_entity(), cx);
        cx.notify();
    }

    /// A part began, or came to its end.
    pub fn progress(
        &mut self,
        id: &str,
        label: impl Into<SharedString>,
        stage: Stage,
        cx: &mut Context<Self>,
    ) {
        let State::Collecting(parts) = &mut self.state else {
            return;
        };
        match parts.iter_mut().find(|part| part.id == id) {
            Some(part) => part.stage = stage,
            None => parts.push(Part {
                id: id.to_owned(),
                label: label.into(),
                stage,
            }),
        }
        cx.notify();
    }

    pub fn finish(&mut self, text: String, cx: &mut Context<Self>) {
        let selection = cx.new(Selection::new);
        let rows = Rows::text(&[(&text, Tone::Plain)]);
        let choices = Choices::of(cx);
        let listing = cx.new(|cx| {
            let listing = Listing::new(rows, choices);
            listing.selected_in(&selection, Default::default(), cx)
        });
        self.state = State::Ready(Report {
            text,
            listing,
            selection,
        });
        cx.notify();
    }

    fn copy(&self, cx: &mut App) {
        if let State::Ready(report) = &self.state {
            cx.write_to_clipboard(ClipboardItem::new_string(report.text.clone()));
            toast::show(Toast::copied(Some("diagnostic")), cx);
        }
    }
}

/// The box around it all.
fn surface(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_shrink(1.)
        .min_h_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface1)
}

fn collecting(parts: &[Part], window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let muted = theme.colors.foreground_muted;
    let row = |name: Name, front: Option<Stage>, text: SharedString| {
        let front = match front {
            None | Some(Stage::Running) => {
                let spinner = Name::of(name.as_str(), "spinner");
                spinner_of(spinner, icon::SM, muted).into_any_element()
            }
            Some(stage) => div()
                .size(px(8.))
                .flex_none()
                .rounded(radius::FULL)
                .bg(match stage {
                    Stage::Failed => theme.colors.destructive,
                    _ => theme.colors.success,
                })
                .into_any_element(),
        };
        div()
            .named(name)
            .min_h(px(24.))
            .flex()
            .items_center()
            .gap_2()
            .text_size(theme.font_sizes.base)
            .line_height(lines(window).0)
            .text_color(muted)
            .child(front)
            .child(div().flex_1().min_w_0().child(text))
    };
    let rows: Vec<_> = if parts.is_empty() {
        let text = "Running diagnostic...".into();
        vec![row(names::progress("all"), None, text)]
    } else {
        let rows = parts.iter().map(|part| {
            let stage = match part.stage {
                Stage::Running => "running",
                Stage::Done => "done",
                Stage::Failed => "failed",
            };
            let text = format!("{}: {stage}", part.label);
            row(names::progress(&part.id), Some(part.stage), text.into())
        });
        rows.collect()
    };
    surface(cx).child(div().p_4().flex().flex_col().gap_3().children(rows))
}

impl Diagnostics {
    fn report(&self, report: &Report, cx: &App) -> Div {
        // A line can be long, and does not wrap.
        let across = div()
            .id("report-across")
            .w_full()
            .flex()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.across)
            .child(div().flex_none().min_w_full().child(report.listing.clone()));
        let down = div()
            .named(names::REPORT)
            .w_full()
            .max_h(MOST)
            .flex_shrink(1.)
            .min_h_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.down)
            .child(
                div()
                    .py_3()
                    .px_4()
                    .child(selectable(&report.selection, sideways(across), cx)),
            );
        surface(cx).child(down)
    }
}

impl Filling for Diagnostics {
    const COVERS: [f32; 2] = [0.55, 0.88];
    const SCROLLS_INSIDE: bool = true;

    fn title(&self) -> SharedString {
        "App diagnostic".into()
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn scroll(&self) -> Option<ScrollHandle> {
        Some(self.down.clone())
    }

    fn header_actions(
        &mut self,
        sizing: Sizing,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Control> {
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let is_ready = matches!(self.state, State::Ready(_));
        let button = |(name, label), icon, press: Press| {
            icon_button((name, label), icon, muted, Place::Sheet, sizing, theme)
                .tooltip(Tooltip::new(label, Side::Bottom))
                .disabled(!is_ready)
                .on_click(press)
        };
        let copy = button(
            (names::COPY, "Copy diagnostic"),
            Icon::Copy,
            Box::new(cx.listener(|own, _, _, cx| own.copy(cx))),
        );
        let refresh = if is_ready {
            button(
                (names::REFRESH, "Refresh diagnostic"),
                Icon::RotateCw,
                Box::new(cx.listener(|own, _, _, cx| own.refresh(cx))),
            )
        } else {
            let label = "Refreshing diagnostic";
            busy_button((names::REFRESH, label), Place::Sheet, sizing, theme)
                .tooltip(Tooltip::new(label, Side::Bottom))
        };
        vec![copy, refresh]
    }

    fn body(&mut self, _: Sizing, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.state {
            State::Collecting(parts) => collecting(parts, window, cx),
            State::Ready(report) => self.report(report, cx),
        }
    }
}
