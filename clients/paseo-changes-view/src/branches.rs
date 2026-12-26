//! The bar that says which branch this is, and what it goes back to.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, SharedString, Subscription, Task, Window, div, px,
    relative,
};
use paseo_changes::Git;
use paseo_git_actions::{Hosting, Outcome, Request};
use paseo_ui::control::Tooltip;
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::layout::Viewport;
use paseo_ui::names::Name;
use paseo_ui::picker::{Choice, Finds, Opens, Picker, PickerEvent, Searched};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_ui::toolbar::{End, controls, label_button, lead, link_button, toolbar, toolbar_button};

use crate::below::{Below, Retried};
use crate::git_button::{GitButton, GitButtonStyle, GitEvent};
use crate::names;

/// What somebody wants with the branches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchEvent {
    /// Tell the branches, with [`crate::Panel::tell_branches`].
    List,
    Switch(String),
    /// Tell what fits this text and can be the base, with [`crate::Panel::tell_bases`].
    FindBases(String),
    /// Set it, and say how it went with [`crate::Panel::base_was_set`].
    SetBase(String),
    /// Show the change request in a tab.
    ShowRequest,
    /// Open this address in the browser.
    OpenRequest(String),
    Git(GitEvent),
}

/// What is known of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub git: Git,
    pub hosting: Hosting,
    pub is_offline: bool,
    pub sets_base: bool,
}

pub struct Branches {
    repository: Option<Repository>,
    is_sidebar: bool,
    current: Entity<Picker<String>>,
    base: Entity<Picker<String>>,
    /// What is said below each list.
    current_below: Entity<Below>,
    base_below: Entity<Below>,
    /// The text that the list of bases has to fit.
    sought: String,
    _search: Option<Task<()>>,
    git: Entity<GitButton>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<BranchEvent> for Branches {}

const LOADING: &str = "Loading...";
const NOTHING: &str = "No branches found.";
/// How long after the last letter the daemon is asked.
const PAUSE: Duration = Duration::from_millis(200);

impl Branches {
    /// `is_sidebar` is for its color.
    pub fn new(is_sidebar: bool, cx: &mut Context<Self>) -> Self {
        let picker = |name, title: &'static str, width, cx: &mut Context<Picker<String>>| {
            Picker::new(name, title, Opens::Below, cx)
                .least_width(px(width))
                .search("Filter branches...", Finds::BestFirst)
                .nothing_found(LOADING)
        };
        let current = cx.new(|cx| picker(names::BRANCHES, "Switch branch", 280., cx));
        let base = cx.new(|cx| picker(names::BASES, "Change base", 300., cx).stays_open());
        let git = cx.new(|cx| GitButton::new(GitButtonStyle::Menu, cx));
        let current_below = cx.new(|_| Below::new(names::BRANCHES_FAILED));
        let base_below = cx.new(|_| Below::new(names::BASE_FAILED));
        let subscriptions = vec![
            cx.subscribe(&current, |own, _, event, cx| match event {
                PickerEvent::Opened => {
                    // An earlier problem gives its place to the next try.
                    own.current_below.update(cx, |below, cx| {
                        if below.has_problem() {
                            below.say(Some(LOADING.into()), false, false, cx);
                        }
                    });
                    cx.emit(BranchEvent::List);
                }
                PickerEvent::Picked(branch) if own.branch() != Some(branch) => {
                    cx.emit(BranchEvent::Switch(branch.clone()));
                }
                PickerEvent::Picked(_) | PickerEvent::Closed => cx.notify(),
            }),
            cx.subscribe(&base, |own, _, event, cx| match event {
                PickerEvent::Opened => {
                    own.say_of_base(None, false, cx);
                    own.find_bases(String::new(), cx);
                }
                PickerEvent::Picked(base) => {
                    own.wait_for_base(true, cx);
                    cx.emit(BranchEvent::SetBase(base.clone()));
                }
                PickerEvent::Closed => cx.notify(),
            }),
            cx.subscribe(&base, |own, _, Searched(text), cx| {
                let text = text.clone();
                own._search = Some(cx.spawn(async move |own, cx| {
                    cx.background_executor().timer(PAUSE).await;
                    own.update(cx, |own, cx| own.find_bases(text, cx)).ok();
                }));
            }),
            cx.subscribe(&base_below, |own, _, Retried, cx| {
                own.find_bases(own.sought.clone(), cx);
            }),
            cx.subscribe(&git, |_, _, event, cx| {
                cx.emit(BranchEvent::Git(event.clone()));
            }),
        ];
        Self {
            repository: None,
            is_sidebar,
            current,
            base,
            current_below,
            base_below,
            sought: String::new(),
            _search: None,
            git,
            _subscriptions: subscriptions,
        }
    }

    fn branch(&self) -> Option<&String> {
        self.repository.as_ref()?.git.branch.as_ref()
    }

    pub fn show(&mut self, repository: Option<Repository>, cx: &mut Context<Self>) {
        if self.repository != repository {
            self.repository = repository;
            cx.notify();
        }
    }

    pub fn git_button(&self) -> &Entity<GitButton> {
        &self.git
    }

    pub fn tell_branches(&mut self, told: Result<Vec<String>, String>, cx: &mut Context<Self>) {
        let chosen = self.branch().cloned();
        let problem = told.as_ref().err().map(|_| {
            SharedString::from("Could not load branches. Reopen the picker to try again.")
        });
        let has_problem = problem.is_some();
        self.current_below
            .update(cx, |below, cx| below.say(problem, false, false, cx));
        let footer = has_problem.then(|| self.current_below.clone().into());
        self.current.update(cx, |picker, cx| {
            picker.set_nothing_found(if has_problem { "" } else { NOTHING }, cx);
            picker.set_footer(footer, cx);
            // After a problem the branches of the last answer are still there.
            if let Ok(branches) = told {
                let branches = branches.into_iter();
                let choices = branches.map(|name| choice(name.clone(), name)).collect();
                picker.show(choices, chosen, cx);
            }
        });
    }

    fn find_bases(&mut self, text: String, cx: &mut Context<Self>) {
        self.sought.clone_from(&text);
        self.base
            .update(cx, |picker, cx| picker.set_nothing_found(LOADING, cx));
        cx.emit(BranchEvent::FindBases(text));
    }

    /// Answers for an earlier text are ignored.
    pub fn tell_bases(
        &mut self,
        text: &str,
        told: Result<Vec<String>, String>,
        cx: &mut Context<Self>,
    ) {
        if text != self.sought {
            return;
        }
        let git = self.repository.as_ref().map(|repository| &repository.git);
        let chosen = git.and_then(|git| git.comparison_base.clone().or(git.base.clone()));
        self.say_of_base(
            told.as_ref().err().map(|error| error.clone().into()),
            true,
            cx,
        );
        self.base.update(cx, |picker, cx| {
            picker.set_nothing_found(NOTHING, cx);
            let bases = told.unwrap_or_default().into_iter();
            let choices = bases.map(|base| choice(base.clone(), short(&base).to_owned()));
            picker.show(choices.collect(), chosen, cx);
        });
    }

    fn say_of_base(
        &mut self,
        problem: Option<SharedString>,
        can_retry: bool,
        cx: &mut Context<Self>,
    ) {
        let footer = problem.is_some().then(|| self.base_below.clone().into());
        self.base_below.update(cx, |below, cx| {
            below.say(problem, false, can_retry, cx);
        });
        self.base
            .update(cx, |picker, cx| picker.set_footer(footer, cx));
    }

    fn wait_for_base(&mut self, is_running: bool, cx: &mut Context<Self>) {
        self.base_below
            .update(cx, |below, cx| below.say(None, is_running, false, cx));
        let footer = is_running.then(|| self.base_below.clone().into());
        self.base.update(cx, |picker, cx| {
            picker.set_busy(is_running, cx);
            picker.set_footer(footer, cx);
        });
        cx.notify();
    }

    pub fn base_was_set(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wait_for_base(false, cx);
        match result {
            Ok(()) => self.base.update(cx, |picker, cx| picker.close(window, cx)),
            Err(error) => self.say_of_base(Some(error.into()), false, cx),
        }
    }

    /// A name that opens a list of branches.
    fn button(
        (name, label): (Name, SharedString),
        text: String,
        picker: &Entity<Picker<String>>,
        is_off: bool,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> paseo_ui::control::Control {
        let is_open = picker.read(cx).is_open();
        let button = label_button((name, label), text, is_open, sizing, window, cx.theme());
        let toggled = picker.clone();
        let button = if is_off {
            button
        } else {
            button.on_click(Box::new(move |_, window, cx| {
                toggled.update(cx, |picker, cx| picker.toggle(window, cx));
            }))
        };
        button.child(picker.clone())
    }

    fn base(
        &self,
        repository: &Repository,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<[AnyElement; 2]> {
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let label = repository
            .git
            .base_label()
            .filter(|_| repository.git.is_own_worktree)?;
        let arrow = Icon::ArrowRight.draw(icon::SM, sizing);
        let base = if repository.sets_base {
            let is_off = repository.is_offline || self.base_below.read(cx).is_running();
            let named = (names::BASE, "Change base".into());
            let button = Self::button(named, label, &self.base, is_off, sizing, window, cx);
            div()
                .flex_none()
                .min_w_0()
                .max_w(relative(0.4))
                .flex()
                .child(button)
        } else {
            let size = theme.font_sizes.sm;
            div()
                .flex_none()
                .text_size(size)
                .line_height(paseo_ui::font::line_height(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(label)
        };
        let arrow = arrow.text_color(theme.colors.foreground_extra_muted);
        Some([arrow.into_any_element(), base.into_any_element()])
    }

    fn request(
        hosting: &Hosting,
        request: &Request,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<[paseo_ui::control::Control; 2]> {
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let label = format!("{}{}", hosting.forge.sign(), request.number()?);
        let colors = &theme.colors;
        let (drawing, color) = match request.outcome() {
            Outcome::Open => (Icon::GitPullRequest, colors.signals.status_success),
            Outcome::Merged => (Icon::GitMerge, colors.signals.status_merged),
            Outcome::Closed => (Icon::GitPullRequestClosed, colors.signals.status_danger),
        };
        let drawing = drawing.draw(icon::SM, sizing).text_color(color);
        let named = (names::REQUEST, format!("Pull request {label}"));
        let show = cx.listener(|_, _, _, cx| cx.emit(BranchEvent::ShowRequest));
        let show = link_button(named, drawing, label, window, theme)
            .tooltip(Tooltip::new("Pull request", Side::Bottom).small())
            .on_click(Box::new(show));
        let label = format!("Open on {}", hosting.forge.name());
        let url = request.url.clone();
        let open = cx.listener(move |_, _, _, cx| {
            if url.starts_with("https://") || url.starts_with("http://") {
                cx.emit(BranchEvent::OpenRequest(url.clone()));
            }
        });
        let named = (names::REQUEST_OUTSIDE, label);
        let open =
            toolbar_button(named, Icon::ExternalLink, sizing, theme).on_click(Box::new(open));
        Some([show, open])
    }
}

fn choice(value: String, label: String) -> Choice<String> {
    Choice::new(value, label).quiet_icon(Icon::GitBranch)
}

fn short(reference: &str) -> &str {
    let places = ["refs/heads/", "refs/remotes/"];
    let short = places
        .iter()
        .find_map(|place| reference.strip_prefix(place));
    short.unwrap_or(reference)
}

impl Render for Branches {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex_none();
        let Some(repository) = &self.repository else {
            return row;
        };
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        let branch = repository.git.branch.clone().map(|branch| {
            let label = format!("Current branch: {branch}. Press to switch branch.");
            let named = (names::BRANCH, label.into());
            let is_off = repository.is_offline;
            let button = Self::button(named, branch, &self.current, is_off, sizing, window, cx);
            let tooltip = Tooltip::new("Switch workspace branch", Side::Bottom).small();
            div().min_w_0().flex().child(button.tooltip(tooltip))
        });
        let start = lead()
            .children(branch)
            .children(self.base(repository, window, cx).into_iter().flatten());
        let hosting = &repository.hosting;
        let request = hosting.request.as_ref();
        let request = request.and_then(|request| Self::request(hosting, request, window, cx));
        let end = if is_compact { End::Frame } else { End::Icon };
        let bar = toolbar(names::REPOSITORY, end, sizing, theme)
            .when(self.is_sidebar, |bar| bar.bg(theme.colors.surface_sidebar));
        row.child(
            bar.child(start).child(
                controls()
                    .children(request.into_iter().flatten())
                    .children(is_compact.then(|| self.git.clone())),
            ),
        )
    }
}
