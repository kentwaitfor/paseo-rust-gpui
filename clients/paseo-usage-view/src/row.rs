//! What is pinned, in a row of the sidebar.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, FontFeatures, Pixels, Role, Subscription,
    Task, TextRun, Window, canvas, div, px,
};
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::pulsing;
use paseo_ui::names::{Name, Named, SIDEBAR_USAGE};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::{Part, tight};
use paseo_usage::summary::{self, Item, LEAST_METER, Layout, METER_GAP, Source, Value, Widths};

use crate::drawing::{meter, source_icon};
use crate::known::Usage;
use crate::names;

const LINE: Pixels = px(16.);
const BETWEEN_LINES: Pixels = px(4.);
const TWO_LINES: Pixels = px(36.);
/// Before the first value of a source, before each other one, and before the next source.
const AFTER_ICON: f32 = 6.;
const BEFORE_VALUE: f32 = 8.;
const BEFORE_SOURCE: f32 = 12.;
const ICON: f32 = 14.;
const ERROR: f32 = 12.;
const BEFORE_ERROR: f32 = 4.;

/// How many lines the values take. The row keeps them while nothing is known yet, so that nothing
/// moves when they come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lines {
    #[default]
    One,
    Two,
}

impl Lines {
    const fn of(layout: Layout) -> Self {
        match layout {
            Layout::Wrapped => Self::Two,
            _ => Self::One,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageRowEvent {
    /// The user wants to see more.
    Open,
    /// To [remember](UsageRow::new).
    Lines(Lines),
}

/// Values that are final, and how they fit.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    sources: Vec<Source>,
    layout: Layout,
}

pub struct UsageRow {
    usage: Entity<Usage>,
    /// Whether somebody can see it, as long as the window is to see.
    is_visible: bool,
    is_window_hidden: bool,
    /// The host it shows, and whether that can be asked.
    host: Option<(String, bool)>,
    /// How much room the values have.
    width: Option<Pixels>,
    /// It stays until there is something else that is final.
    shown: Option<Shown>,
    /// The last ones that were final.
    lines: Lines,
    next: Option<Task<()>>,
    window: Option<Subscription>,
    _follow: Subscription,
}

impl EventEmitter<UsageRowEvent> for UsageRow {}

impl UsageRow {
    /// `lines` are those it had last time.
    pub fn new(usage: Entity<Usage>, lines: Lines, cx: &mut Context<Self>) -> Self {
        Self {
            _follow: cx.observe(&usage, |this, _, cx| this.follow(cx)),
            usage,
            is_visible: false,
            is_window_hidden: false,
            host: None,
            width: None,
            shown: None,
            lines,
            next: None,
            window: None,
        }
    }

    /// Nothing is asked while the window is hidden. What became due then is asked soon after that.
    fn follow_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window.get_or_insert_with(|| {
            cx.observe_window_visibility(window, |this, visibility, _, cx| {
                this.is_window_hidden = !visibility.is_visible();
                this.follow(cx);
            })
        });
    }

    /// It asks for news only while somebody can see it.
    pub fn set_visible(&mut self, is_visible: bool, cx: &mut Context<Self>) {
        if self.is_visible != is_visible {
            self.is_visible = is_visible;
            // It looks again when it comes back.
            self.host = None;
            self.follow(cx);
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let usage = self.usage.read(cx);
        let host = usage.in_sidebar().filter(|_| self.is_visible);
        let host = host.map(|host| (usage.tells(&host), host));
        let host = host.map(|(tells, host)| (host, tells));
        let is_new = self.host != host;
        self.host = host;
        self.next = match self.host.clone() {
            Some((host, true)) if !self.is_window_hidden => Some(self.ask(host, is_new, cx)),
            _ => None,
        };
        cx.notify();
    }

    /// Asks the host again when it is time to.
    fn ask(&self, host: String, is_new: bool, cx: &mut Context<Self>) -> Task<()> {
        let wait = self.usage.read(cx).next_poll(&host, cx);
        let usage = self.usage.clone();
        if is_new {
            let (usage, host) = (usage.clone(), host.clone());
            // It may be telling of a change just now.
            cx.defer(move |cx| usage.update(cx, |usage, cx| usage.look(&host, cx)));
        }
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(wait).await;
            usage.update(cx, |usage, cx| usage.fetch(&host, false, cx));
        })
    }

    fn item(&self, cx: &App) -> Item {
        let usage = self.usage.read(cx);
        let host = usage.in_sidebar();
        let reports = host
            .as_ref()
            .map(|host| usage.all(host))
            .unwrap_or_default();
        let sources = summary::sources(reports, usage.preferences());
        let is_settled = host.as_ref().is_none_or(|host| usage.is_settled(host));
        Item::of(sources, usage.is_pending(), is_settled)
    }

    /// Takes what is final. While the rest is on its way, what was there stays.
    fn settle(&mut self, item: &Item, window: &Window, cx: &mut Context<Self>) {
        let lines = match (item, self.width) {
            (Item::Entry, _) => {
                self.shown = None;
                Some(Lines::One)
            }
            (Item::Loading, _) => {
                self.shown = None;
                None
            }
            (
                Item::Summary {
                    sources,
                    is_complete: true,
                },
                Some(width),
            ) => {
                let layout = widths(sources, window, cx).choose(width.into(), sources);
                self.shown = Some(Shown {
                    sources: sources.clone(),
                    layout,
                });
                Some(Lines::of(layout))
            }
            (Item::Summary { .. }, _) => None,
        };
        if let Some(lines) = lines.filter(|lines| *lines != self.lines) {
            self.lines = lines;
            cx.emit(UsageRowEvent::Lines(lines));
        }
    }

    /// Learns how much room there is.
    fn measured(cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        canvas(
            move |bounds, window, cx| {
                let width = Some(bounds.size.width);
                // Without it there is nothing to draw.
                let is_new = this.read_with(cx, |this, _| this.width != width);
                if is_new.unwrap_or(false) {
                    window.defer(cx, move |_, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.width = width;
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }
}

/// The figures have the same width, so that nothing moves with them.
fn figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

fn text_of(value: &Value, layout: Layout) -> String {
    match layout.suffix(value) {
        "" => value.text.clone(),
        suffix => format!("{} {suffix}", value.text),
    }
}

/// How wide all are on one line.
fn width(sources: &[Source], layout: Layout, window: &Window, cx: &App) -> f32 {
    let mut font = window.text_style().font();
    font.family = paseo_ui::font::interface(cx);
    font.features = figures();
    let size = cx.theme().font_sizes.sm;
    let text = |text: String| {
        let run = TextRun {
            len: text.len(),
            font: font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(text.into(), size, &[run], None);
        f32::from(line.width)
    };
    let source = |(at, source): (usize, &Source)| {
        let before = if at == 0 { 0. } else { BEFORE_SOURCE };
        let error = if source.has_error {
            BEFORE_ERROR + ERROR
        } else {
            0.
        };
        let values = source.values.iter().enumerate();
        let values = values.map(|(at, value)| lead(at) + text(text_of(value, layout)));
        before + ICON + error + values.sum::<f32>()
    };
    sources.iter().enumerate().map(source).sum()
}

const fn lead(at: usize) -> f32 {
    if at == 0 { AFTER_ICON } else { BEFORE_VALUE }
}

fn widths(sources: &[Source], window: &Window, cx: &App) -> Widths {
    let width = |layout| width(sources, layout, window, cx);
    Widths {
        labels: width(Layout::Labels),
        compact: width(Layout::Compact),
        values: width(Layout::Values),
    }
}

fn value(value: &Value, layout: Layout, theme: &Theme) -> Div {
    let text = text_of(value, layout);
    let suffix = Part {
        range: value.text.len()..text.len(),
        color: theme.colors.foreground_muted,
        background: None,
    };
    let parts = Some(suffix).filter(|part| !part.range.is_empty());
    let mut around = div()
        .flex_none()
        .text_size(theme.font_sizes.sm)
        .line_height(LINE)
        .text_color(theme.colors.foreground)
        .child(tight(text).parts(parts.into_iter().collect()));
    around.text_style().font_features = Some(figures());
    around
}

/// The parts of a source, from left to right.
fn parts(source: &Source, layout: Layout, sizing: Sizing, theme: &Theme) -> Vec<AnyElement> {
    let error = source.has_error.then(|| {
        let mark = Icon::TriangleAlert.draw(px(ERROR), sizing);
        let mark = mark.text_color(theme.colors.signals.status_danger);
        div().named(names::summary_error(&source.id)).child(mark)
    });
    let front = div()
        .named(names::summary_source(&source.id))
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .child(source_icon(source.icon.as_deref(), px(ICON), sizing, theme))
        .children(error);
    let mut parts = vec![front.into_any_element()];
    for (at, own) in source.values.iter().enumerate() {
        let lead = px(lead(at));
        let share = own.meter.filter(|_| layout == Layout::Meters);
        let text = value(own, layout, theme);
        if let Some((share, _)) = share {
            // They share what is left of the line.
            let bar = meter(share, theme.colors.surface4, theme);
            let slot = div()
                .flex_1()
                .min_w(px(LEAST_METER))
                .ml(lead)
                .mr(px(METER_GAP));
            parts.push(slot.child(bar).into_any_element());
            parts.push(text.into_any_element());
        } else {
            parts.push(text.ml(lead).into_any_element());
        }
    }
    parts
}

fn draw_values(shown: &Shown, sizing: Sizing, theme: &Theme) -> Div {
    let Shown { sources, layout } = shown;
    if *layout == Layout::Wrapped {
        // A source is never on two lines.
        let groups = sources.iter().map(|source| {
            div()
                .h(LINE)
                .flex()
                .flex_none()
                .items_center()
                .children(parts(source, *layout, sizing, theme))
        });
        return div()
            .h(TWO_LINES)
            .flex()
            .flex_wrap()
            .items_center()
            .content_start()
            .gap_x_3()
            .gap_y(BETWEEN_LINES)
            .overflow_hidden()
            .children(groups);
    }
    let sources = sources.iter().enumerate().flat_map(|(at, source)| {
        let gap = (at > 0).then(|| div().flex_none().w(px(BEFORE_SOURCE)).into_any_element());
        gap.into_iter().chain(parts(source, *layout, sizing, theme))
    });
    div()
        .h(LINE)
        .flex()
        .items_center()
        .overflow_hidden()
        .children(sources)
}

/// Where the values will be.
fn skeleton(lines: Lines, theme: &Theme) -> Div {
    let color = theme.colors.surface_sidebar_selected;
    let line = |line: usize| {
        let shape = |at: usize, width: f32, height: f32, before: f32| {
            let name = Name::of(names::SKELETON.as_str(), format!("{line}-{at}"));
            let shape = div()
                .flex_none()
                .w(px(width))
                .h(px(height))
                .ml(px(before))
                .rounded(radius::FULL)
                .bg(color);
            pulsing(name, shape)
        };
        div().h(LINE).flex().items_center().children([
            shape(0, ICON, ICON, 0.),
            shape(1, 18., 6., AFTER_ICON),
            shape(2, 24., 10., METER_GAP),
            shape(3, ICON, ICON, BEFORE_SOURCE),
            shape(4, 18., 6., AFTER_ICON),
            shape(5, 24., 10., METER_GAP),
        ])
    };
    let (count, height) = match lines {
        Lines::One => (1, LINE),
        Lines::Two => (2, TWO_LINES),
    };
    div()
        .h(height)
        .flex()
        .flex_col()
        .gap(BETWEEN_LINES)
        .overflow_hidden()
        .children((0..count).map(line))
}

impl Render for UsageRow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_window(window, cx);
        let item = self.item(cx);
        self.settle(&item, window, cx);
        let sizing = sizing(window, cx);
        let theme = cx.theme();
        let colors = &theme.colors;
        let (least, glyph) = match sizing {
            Sizing::Touch => (px(44.), icon::TOUCH_MD),
            Sizing::Pointer => (px(28.), icon::SM),
        };
        let (foreground, muted) = (colors.foreground, colors.foreground_muted);
        let (hovered, pressed) = (
            colors.surface_sidebar_hover,
            colors.surface_sidebar_selected,
        );
        let label = self.shown.as_ref().map(|own| summary::label(&own.sources));
        let lines = self.shown.as_ref().map(|own| Lines::of(own.layout));
        let lines = lines.unwrap_or(self.lines);
        let content = match (&item, &self.shown) {
            (Item::Entry, _) => {
                let icon = Icon::CircleGauge.draw(glyph, sizing).text_color(muted);
                let icon = icon.group_hover("usage", move |icon| icon.text_color(foreground));
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon)
                    .child("Usage")
                    .into_any_element()
            }
            (_, Some(shown)) => draw_values(shown, sizing, theme).into_any_element(),
            (_, None) => skeleton(lines, theme)
                .named(names::SKELETON)
                .into_any_element(),
        };
        let row = div()
            .group("usage")
            .named(SIDEBAR_USAGE)
            .role(Role::Button)
            .aria_label(label.unwrap_or_else(|| "Usage".into()))
            .w_full()
            .min_h(match lines {
                Lines::One => least,
                // With the room above and below them.
                Lines::Two => least.max(TWO_LINES + px(8.)),
            })
            .py_1()
            .px_2()
            .flex()
            .items_center()
            .rounded(radius::LG)
            .text_size(theme.font_sizes.base)
            .text_color(muted)
            .hover(move |row| row.bg(hovered).text_color(foreground))
            .active(move |row| row.bg(pressed))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(Self::measured(cx))
                    .child(content),
            );
        let row = Control::new(SIDEBAR_USAGE, row, Ring::Around(radius::LG));
        let row = row.on_click(Box::new(
            cx.listener(|_, _, _, cx| cx.emit(UsageRowEvent::Open)),
        ));
        // As in the original, this cuts off almost all of the ring.
        div().overflow_hidden().child(row)
    }
}
