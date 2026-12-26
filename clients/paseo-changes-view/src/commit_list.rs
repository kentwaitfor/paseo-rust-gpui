//! The commits of the branch, below the changes.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, EventEmitter, Pixels, Role, ScrollHandle, SharedString, Stateful,
    Task, Window, div, px, relative,
};
use jiff::{Timestamp, Zoned};
use paseo_changes::{Commit, Commits};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::tight;
use paseo_ui::tree;

use crate::names;
use paseo_ui::ago::ago;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitsEvent {
    /// The list was opened or closed.
    Toggled,
    /// Show the commit with this name.
    Chosen(String),
}

pub struct CommitList {
    commits: Commits,
    is_open: bool,
    mono: SharedString,
    scroll: ScrollHandle,
    /// Draws them again when a time is no longer true.
    _until: Option<Task<()>>,
}

impl EventEmitter<CommitsEvent> for CommitList {}

const DOT: Pixels = px(8.);
const LINE: Pixels = px(2.);

impl CommitList {
    pub fn new(mono: SharedString) -> Self {
        Self {
            commits: Commits::default(),
            is_open: false,
            mono,
            scroll: ScrollHandle::new(),
            _until: None,
        }
    }

    pub fn set_commits(&mut self, commits: Commits, cx: &mut Context<Self>) {
        if self.commits != commits {
            self.commits = commits;
            cx.notify();
        }
    }

    pub fn set_mono(&mut self, mono: SharedString, cx: &mut Context<Self>) {
        self.mono = mono;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub fn set_open(&mut self, is_open: bool, cx: &mut Context<Self>) {
        if self.is_open != is_open {
            self.is_open = is_open;
            cx.notify();
        }
    }

    fn header(&self, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let arrow = if self.is_open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let count = self.commits.count();
        let header = div()
            .named(names::COMMITS)
            .role(Role::Button)
            .aria_label("Commits")
            .aria_expanded(self.is_open)
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .pl(tree::start(0))
            .pr_3()
            .py_2()
            .child(
                slot().child(
                    arrow
                        .draw(icon::SM, sizing(window, cx))
                        .text_color(theme.colors.foreground_muted),
                ),
            )
            .child(
                div()
                    .text_size(base)
                    .line_height(line_height(base, window))
                    .text_color(theme.colors.foreground)
                    .child(tight("Commits")),
            )
            .children(count.map(|count| {
                div()
                    .named(names::COMMIT_COUNT)
                    .role(Role::Label)
                    .aria_label(format!("{count} workspace commits"))
                    .flex_1()
                    .text_size(small)
                    .line_height(line_height(small, window))
                    .text_color(theme.colors.foreground_muted)
                    .child(count.to_string())
            }));
        let press = cx.listener(|list, _, _, cx| {
            list.is_open = !list.is_open;
            cx.emit(CommitsEvent::Toggled);
            cx.notify();
        });
        Control::new(names::COMMITS, header, Ring::Missing).on_click(Box::new(press))
    }

    fn row(
        &self,
        at: usize,
        commit: &Commit,
        when: String,
        window: &Window,
        cx: &Context<Self>,
    ) -> Control {
        let theme = cx.theme();
        let count = self.commits.count().unwrap_or_default();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let active = theme.colors.surface_sidebar_hover;
        let name = names::commit(&commit.short_sha);
        let row = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(format!("{} {} {when}", commit.short_sha, commit.subject))
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .hover(move |row| row.bg(active))
            .active(move |row| row.bg(active))
            .child(node(at == 0, at + 1 == count, commit.is_on_remote, theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_none()
                            .w(px(70.))
                            .truncate()
                            .font_family(self.mono.clone())
                            .text_size(small)
                            .line_height(line_height(small, window))
                            .text_color(theme.colors.foreground_muted)
                            .child(commit.short_sha.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(base)
                            .line_height(line_height(base, window))
                            .text_color(theme.colors.foreground)
                            .child(commit.subject.clone()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(small)
                    .line_height(line_height(small, window))
                    .text_color(theme.colors.foreground_muted)
                    .child(tight(when)),
            )
            .child(
                slot().child(
                    Icon::ChevronRight
                        .draw(icon::SM, sizing(window, cx))
                        .text_color(theme.colors.foreground_muted),
                ),
            );
        let sha = commit.sha.clone();
        let press = cx.listener(move |_, _, _, cx| cx.emit(CommitsEvent::Chosen(sha.clone())));
        Control::new(name, row, Ring::Missing).on_click(Box::new(press))
    }

    fn content(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let small = cx.theme().font_sizes.sm;
        let (muted, danger) = (
            cx.theme().colors.foreground_muted,
            cx.theme().colors.signals.status_danger,
        );
        let says = |name: Name, text: String| {
            div()
                .named(name)
                .flex_none()
                .pl_2()
                .pr_3()
                .pb_2()
                .text_size(small)
                .line_height(line_height(small, window))
                .child(text)
        };
        let (base, commits) = match &self.commits {
            Commits::Known { base, commits } => (base, commits),
            Commits::Failed => {
                return says(names::COMMITS_FAILED, "Failed to load commits".into())
                    .pt_2()
                    .text_color(danger)
                    .into_any_element();
            }
            Commits::Loading | Commits::Unsupported => {
                return loading(cx.theme()).into_any_element();
            }
        };
        if commits.is_empty() {
            let base = base.as_deref().unwrap_or("base");
            return says(names::NO_COMMITS, format!("No commits ahead of {base} yet"))
                .pt_1()
                .text_color(muted)
                .into_any_element();
        }
        let now = Zoned::now();
        let mut soonest = None;
        let rows = commits.iter().enumerate().map(|(at, commit)| {
            let then = commit.written.parse::<Timestamp>().ok();
            let (when, rest) = then.map_or_else(Default::default, |then| ago(then, &now));
            soonest = soonest.into_iter().chain(rest).min();
            self.row(at, commit, when, window, cx)
        });
        let rows: Vec<_> = rows.collect();
        self._until = soonest.map(|rest| {
            cx.spawn(async move |list, cx| {
                cx.background_executor().timer(rest).await;
                list.update(cx, |_, cx| cx.notify()).ok();
            })
        });
        div()
            .named(names::COMMIT_LIST)
            .min_h_0()
            .flex()
            .flex_col()
            .pb_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
            .into_any_element()
    }
}

fn slot() -> Div {
    div()
        .size(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
}

/// The dot of a commit, and the line to its neighbors. The dot is hollow until it is pushed.
fn node(is_first: bool, is_last: bool, is_on_remote: bool, theme: &Theme) -> Div {
    let accent = theme.colors.accent;
    let beyond = px(-5.);
    let line = div()
        .absolute()
        .left((DOT - LINE) / 2.)
        .w(LINE)
        .bg(accent)
        .map(|line| match is_first {
            true => line.top(relative(0.5)),
            false => line.top(beyond),
        })
        .map(|line| match is_last {
            true => line.bottom(relative(0.5)),
            false => line.bottom(beyond),
        });
    let dot = div()
        .size(DOT)
        .rounded(radius::FULL)
        .border_2()
        .border_color(accent)
        .bg(if is_on_remote {
            accent
        } else {
            theme.colors.surface0
        });
    div()
        .relative()
        .self_stretch()
        .flex_none()
        .w(DOT)
        .flex()
        .items_center()
        .children((!(is_first && is_last)).then_some(line))
        .child(dot)
}

/// The shape of a commit, until the first ones are there.
fn loading(theme: &Theme) -> Stateful<Div> {
    let ground = theme.colors.surface2;
    let part = |width: Pixels, height: Pixels| {
        div()
            .flex_none()
            .w(width)
            .h(height)
            .rounded(radius::SM)
            .bg(ground)
    };
    div()
        .named(names::COMMITS_LOADING)
        .role(Role::Label)
        .aria_label("Loading commits…")
        .flex_none()
        .pb_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .min_h(px(20.))
                .child(part(DOT, DOT).rounded(radius::FULL))
                .child(part(px(48.), px(10.)))
                .child(part(px(0.), px(12.)).flex_1())
                .child(part(px(40.), px(10.)))
                .child(slot()),
        )
}

impl Render for CommitList {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = div().w_full().min_h_0().flex().flex_col();
        if self.commits == Commits::Unsupported {
            return list;
        }
        let content = self.is_open.then(|| self.content(window, cx));
        list.border_t_1()
            .border_color(cx.theme().colors.border)
            .child(self.header(window, cx))
            .children(content)
    }
}
