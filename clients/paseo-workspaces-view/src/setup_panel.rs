//! What a new worktree does to prepare itself, with what each command printed.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, Pixels, Role, SharedString, Stateful,
    Transformation, Window, div, percentage, px,
};
use paseo_ui::alert::{self, Alert, Kind, Size};
use paseo_ui::capped::Capped;
use paseo_ui::color::Color;
use paseo_ui::content::{Choices, Listing, Place, Rows, Selection, Tone, Wrapped, selectable};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::{interface, line_height};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner, spinner_of};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::tight::tight;
use paseo_workspaces::worktree_setup::{
    Command, CommandState, Number, Opened, Shown, WorktreeSetup,
};

use crate::names;

const GREEN: Color = Color::hex(0x22c55e);
const RED: Color = Color::hex(0xef4444);
/// Behind a problem and its text, in every theme.
const PALE_RED: Color = Color::hex(0xfee2e2);
const DARK_RED: Color = Color::hex(0x991b1b);

/// Within the line around a command. GPUI cuts nothing off at round corners.
const INNER: Pixels = px(7.);

/// What a daemon tells about a setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observed {
    /// It is too old for that.
    Unsupported,
    /// Why it can't.
    Failed(SharedString),
    /// `None` as long as it said nothing.
    Said(Option<WorktreeSetup>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupEvent {
    /// A setup that was blocked is to run. [`SetupPanel::run_ended`] hears how that went.
    Run,
}

/// Of a setup that somebody wants to run although it was blocked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Run {
    NotAsked,
    Asked,
    Failed(SharedString),
}

/// A text of which people can copy parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Text {
    Output(Number),
    ProblemOf(Number),
    Problem,
}

impl Text {
    /// Below one another, as they are drawn.
    fn place(self) -> Place {
        let of = |number: Number, part| Place {
            message: usize::try_from(number.0).unwrap_or_default(),
            part,
        };
        match self {
            Self::Output(number) => of(number, 0),
            Self::ProblemOf(number) => of(number, 1),
            Self::Problem => Place {
                message: usize::MAX,
                part: 0,
            },
        }
    }
}

struct Listed {
    said: String,
    view: Entity<Listing>,
}

pub struct SetupPanel {
    observed: Observed,
    can_run: bool,
    run: Run,
    opened: Opened,
    selection: Entity<Selection>,
    texts: HashMap<Text, Listed>,
}

impl EventEmitter<SetupEvent> for SetupPanel {}

impl SetupPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            observed: Observed::Said(None),
            can_run: false,
            run: Run::NotAsked,
            opened: Opened::default(),
            selection: cx.new(Selection::new),
            texts: HashMap::new(),
        }
    }

    /// `can_run` is whether the daemon runs a blocked setup if it is asked to.
    pub fn tell(&mut self, observed: Observed, can_run: bool, cx: &mut Context<Self>) {
        if self.observed == observed && self.can_run == can_run {
            return;
        }
        self.can_run = can_run;
        self.observed = observed;
        if self.blocked_by().is_none() {
            self.run = Run::NotAsked;
        }
        cx.notify();
    }

    /// The daemon answered to [`SetupEvent::Run`]. `Err` says why it runs nothing.
    pub fn run_ended(&mut self, result: Result<(), SharedString>, cx: &mut Context<Self>) {
        if self.run == Run::Asked {
            self.run = result.map_or_else(Run::Failed, |()| Run::NotAsked);
            cx.notify();
        }
    }

    fn said(&self) -> Option<&WorktreeSetup> {
        match &self.observed {
            Observed::Said(setup) => setup.as_ref(),
            Observed::Unsupported | Observed::Failed(_) => None,
        }
    }

    fn blocked_by(&self) -> Option<&str> {
        match WorktreeSetup::shown(self.said()) {
            Shown::Blocked(repository) => Some(repository),
            _ => None,
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.run = Run::Asked;
        cx.emit(SetupEvent::Run);
        cx.notify();
    }

    fn toggle(&mut self, number: Number, cx: &mut Context<Self>) {
        let Observed::Said(Some(setup)) = &self.observed else {
            return;
        };
        if let Some(command) = setup.commands.iter().find(|one| one.number == number) {
            self.opened.toggle(setup, command);
            cx.notify();
        }
    }

    fn blocked(&self, repository: &str, window: &Window, cx: &mut Context<Self>) -> Div {
        let sizing = sizing(window, cx);
        let button = self.can_run.then(|| {
            TextButton::new(names::SETUP_RUN, "Run setup", Look::Second)
                .running(self.run == Run::Asked)
                .draw(sizing, window, cx)
                .on_click(Box::new(cx.listener(|panel, _, _, cx| panel.start(cx))))
                .into_any_element()
        });
        let text = format!(
            "This PR comes from {repository}, a different repository. Its setup and scripts could run code you have not \
             reviewed."
        );
        let look = (Kind::Warning, Size::Small);
        let blocked = Alert::new(names::SETUP_BLOCKED, look, "Setup was not run", text)
            .actions(button.into_iter().collect())
            .draw(window, cx);
        let problem = match &self.run {
            Run::Failed(why) => Some(alert::error(
                names::SETUP_NOT_STARTED,
                why.clone(),
                window,
                cx,
            )),
            Run::NotAsked | Run::Asked => None,
        };
        div().flex().flex_col().child(blocked).children(problem)
    }

    fn text(
        &mut self,
        text: Text,
        said: &str,
        look: Wrapped,
        cx: &mut Context<Self>,
    ) -> Entity<Listing> {
        let choices = Choices {
            ui: interface(cx),
            ..Choices::of(cx)
        };
        // A browser draws no empty line at the end.
        let rows =
            |said: &str| Rows::text(&[(said.strip_suffix('\n').unwrap_or(said), Tone::Plain)]);
        if let Some(listed) = self.texts.get_mut(&text) {
            listed.view.update(cx, |view, cx| {
                view.set_look(choices, cx);
                view.set_wrapped(look, cx);
                if listed.said != said {
                    view.set_rows(rows(said), cx);
                }
            });
            said.clone_into(&mut listed.said);
            return listed.view.clone();
        }
        let selection = &self.selection;
        let view = cx.new(|cx| {
            let listing = Listing::new(rows(said), choices).wrapped(look);
            listing.selected_in(selection, text.place(), cx)
        });
        let listed = Listed {
            said: said.to_owned(),
            view: view.clone(),
        };
        self.texts.insert(text, listed);
        view
    }

    fn problem(
        &mut self,
        (name, text): (Name, Text),
        said: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let size = cx.theme().font_sizes.base;
        let look = Wrapped {
            size: Some(size),
            line_height: line_height(size, window),
            color: DARK_RED,
        };
        let shown = self.text(text, said, look, cx);
        div()
            .named(name)
            .role(Role::Label)
            .aria_label(said.to_owned())
            .p_3()
            .bg(PALE_RED)
            .child(shown)
    }

    fn output(&mut self, command: &Command, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        const MOST: f32 = 400.;
        let theme = cx.theme();
        let name = names::setup_log(command.number);
        let Some(output) = &command.output else {
            let size = theme.font_sizes.base;
            return div()
                .named(name)
                .role(Role::Label)
                .aria_label("Workspace setup log")
                .p_3()
                .text_size(size)
                .line_height(line_height(size, window))
                .italic()
                .text_color(theme.colors.foreground_muted)
                .child("No output")
                .into_any_element();
        };
        let look = Wrapped {
            size: None,
            line_height: px(20.),
            color: theme.colors.foreground,
        };
        let shown = self.text(Text::Output(command.number), output, look, cx);
        let content = div()
            .named(Name::of(name.as_str(), "text"))
            .role(Role::Label)
            .aria_label("Workspace setup log")
            .p_3()
            .child(shown);
        Capped {
            name,
            most: px(MOST),
            latest: None,
            content: content.into_any_element(),
        }
        .into_any_element()
    }

    fn command(
        &mut self,
        setup: &WorktreeSetup,
        command: &Command,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let number = command.number;
        let is_open = self.opened.has(setup, command);
        let problem = setup.problem_of(command).filter(|_| is_open);
        let line = line(command, is_open, window, cx).on_click(Box::new(
            cx.listener(move |panel, _, _, cx| panel.toggle(number, cx)),
        ));
        let output = is_open.then(|| self.output(command, window, cx));
        let problem = problem.map(|problem| {
            let place = (names::setup_problem(number), Text::ProblemOf(number));
            self.problem(place, problem, window, cx).rounded_b(INNER)
        });
        div()
            .rounded(radius::LG)
            .border_1()
            .border_color(cx.theme().colors.border)
            .overflow_hidden()
            .child(line)
            .children(output)
            .children(problem)
    }

    /// Texts that are not to see any more can't be selected either.
    fn forget(&mut self, setup: Option<&WorktreeSetup>) {
        let opened = &self.opened;
        self.texts.retain(|text, _| {
            let Some(setup) = setup else { return false };
            let shows = |number: Number, has: &dyn Fn(&Command) -> bool| {
                let command = setup.commands.iter().find(|one| one.number == number);
                command.is_some_and(|command| opened.has(setup, command) && has(command))
            };
            match text {
                Text::Output(number) => shows(*number, &|command| command.output.is_some()),
                Text::ProblemOf(number) => {
                    shows(*number, &|command| setup.problem_of(command).is_some())
                }
                Text::Problem => setup.own_problem().is_some(),
            }
        });
    }

    fn body(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, size) = (theme.colors.foreground_muted, theme.font_sizes.base);
        let said = self.said().cloned();
        self.forget(said.as_ref());
        let middle = div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .text_size(size)
            .line_height(line_height(size, window))
            .text_color(muted);
        match WorktreeSetup::shown(said.as_ref()) {
            Shown::Waiting => middle
                .child(spinner(names::SETUP_WAITS, SpinnerSize::Large, muted))
                .child("Setting up workspace..."),
            Shown::Blocked(repository) => self.blocked(repository, window, cx),
            Shown::Nothing => middle.child(
                div()
                    .named(names::SETUP_NOTHING)
                    .role(Role::Label)
                    .aria_label("No setup commands ran for this workspace")
                    .child("No setup commands ran for this workspace."),
            ),
            Shown::Commands(setup) => {
                let commands: Vec<_> = (setup.commands.iter())
                    .map(|command| self.command(setup, command, window, cx))
                    .collect();
                let problem = setup.own_problem().map(|problem| {
                    self.problem((names::SETUP_PROBLEM, Text::Problem), problem, window, cx)
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(commands)
                    .children(problem)
            }
        }
        .into_any_element()
    }
}

/// What opens and closes the output of a command.
fn line(command: &Command, is_open: bool, window: &Window, cx: &mut gpui::App) -> Control {
    const CHEVRON: Pixels = icon::SM;
    let theme = cx.theme();
    let colors = &theme.colors;
    let name = names::setup_command(command.number);
    let draw = |icon: Icon, color: Color| {
        let icon = icon.draw(icon::SM, Sizing::Pointer);
        icon.text_color(color).into_any_element()
    };
    let state = match command.state {
        CommandState::Running => {
            let name = Name::of(name.as_str(), "spinner");
            spinner_of(name, icon::SM, colors.foreground).into_any_element()
        }
        CommandState::Completed => draw(Icon::CircleCheck, GREEN),
        CommandState::Failed => draw(Icon::CircleAlert, RED),
    };
    let state = div()
        .size(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(state);
    let sizes = &theme.font_sizes;
    let text = div()
        .flex()
        .flex_1()
        .min_w_0()
        .text_size(sizes.base)
        .line_height(line_height(sizes.base, window))
        .text_color(colors.foreground)
        .child(tight(command.text.clone()).shortens());
    let duration = command.duration.clone().map(|duration| {
        div()
            .flex_none()
            .text_size(sizes.sm)
            .line_height(line_height(sizes.sm, window))
            .text_color(colors.foreground_muted)
            .child(tight(duration))
    });
    let turn = percentage(if is_open { 0.25 } else { 0. });
    let chevron = Icon::ChevronRight
        .draw(CHEVRON, Sizing::Pointer)
        .text_color(colors.foreground_muted)
        .with_transformation(Transformation::rotate(turn));
    let heard = [Some(&command.text), command.duration.as_ref()];
    let heard: Vec<_> = heard.into_iter().flatten().map(String::as_str).collect();
    let line = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(heard.join(" "))
        .aria_expanded(is_open)
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .bg(colors.surface1)
        .map(|line| match is_open {
            true => {
                let line = line.rounded_t(INNER).border_b_1();
                line.border_color(colors.border)
            }
            false => line.rounded(INNER),
        })
        .cursor_pointer()
        .active(|style| style.opacity(0.8))
        .child(state)
        .child(text)
        .children(duration)
        .child(chevron);
    Control::new(name, line, Ring::Inside(radius::LG))
}

impl Render for SetupPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.observed {
            Observed::Unsupported => {
                let look = (Kind::Warning, Size::Medium);
                let title = "Update the host to view workspace setup details";
                let alert = Alert::new(names::SETUP_UNKNOWN, look, title, "");
                alert.draw(window, cx).into_any_element()
            }
            Observed::Failed(why) => {
                let look = (Kind::Error, Size::Medium);
                let alert = Alert::new(names::SETUP_UNKNOWN, look, why.clone(), "");
                alert.draw(window, cx).into_any_element()
            }
            Observed::Said(_) => self.body(window, cx),
        };
        let status = self.said().map(|setup| setup.status);
        let status = div()
            .named(names::SETUP_STATUS)
            .role(Role::Status)
            .aria_label(paseo_workspaces::worktree_setup::Status::label(status))
            .absolute()
            .size(px(1.));
        let content = div()
            .relative()
            .min_h_full()
            .flex()
            .flex_col()
            .p_4()
            .child(status)
            .child(content);
        let content = div()
            .named(names::SETUP)
            .size_full()
            .overflow_y_scroll()
            .child(content);
        div()
            .size_full()
            .bg(cx.theme().colors.surface0)
            .child(selectable(&self.selection, content, cx))
    }
}
