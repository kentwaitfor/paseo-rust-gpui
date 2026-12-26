//! The dialog and the sheet around the steps.

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, Context, Div, Entity, EventEmitter, Pixels, ScrollHandle, SharedString,
    Window, div, px,
};
use paseo_settings_view::{Choices, theme_tiles};
use paseo_setup::{Host, Open, Setup, State, Step, Visit};
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::names::Named;
use paseo_ui::sheet::{self, Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::rail::rail;
use crate::{names, steps};

/// What the setup needs from the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupEvent {
    /// To be shown in a sheet with the name [`names::SETUP`].
    Opened,
    /// The user wants to add a project, in a sheet over this one.
    AddProject,
    /// Agents should get Paseo's tools, or not. [`FirstSetup::applied`] hears how that went.
    UseTools { is_on: bool, visit: Visit },
    /// The user is done with it, and wants to see it no more.
    Completed,
}

/// The setup of this start of the app.
pub struct FirstSetup {
    setup: Setup,
    choices: Entity<Choices>,
    /// The list of them, which opens each in a sheet over this one.
    providers: AnyView,
    /// The folders of the daemon's projects.
    projects: Vec<SharedString>,
    wants_tools: bool,
    is_applying: bool,
    /// The last step that was open. It is still to see while the sheet leaves.
    shown: Option<Open>,
    /// From its opening until the app hears of its end.
    is_running: bool,
    scroll: ScrollHandle,
}

impl EventEmitter<SetupEvent> for FirstSetup {}
impl EventEmitter<Done> for FirstSetup {}

impl FirstSetup {
    /// `was_completed` tells whether the user was done with it at an earlier start.
    pub fn new(was_completed: bool, choices: Entity<Choices>, providers: AnyView) -> Self {
        Self {
            setup: Setup::new(was_completed),
            choices,
            providers,
            projects: vec![],
            wants_tools: true,
            is_applying: false,
            shown: None,
            is_running: false,
            scroll: ScrollHandle::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self.setup.state(), State::Open(_))
    }

    /// Whether it may still open by itself.
    pub fn is_deciding(&self) -> bool {
        self.setup.state() == State::Deciding
    }

    /// Hears what is known of the daemon, and opens if it is new.
    pub fn look_at(&mut self, host: Host, cx: &mut Context<Self>) {
        let was_open = self.is_open();
        self.setup.look_at(host);
        if !was_open && self.is_open() {
            self.begin(cx);
        }
    }

    /// Opens it at its first step.
    pub fn reopen(&mut self, cx: &mut Context<Self>) {
        self.setup.reopen();
        self.begin(cx);
    }

    /// Goes to a step of the open setup.
    pub fn go_to(&mut self, step: Step, cx: &mut Context<Self>) {
        self.change(|setup| setup.go_to(step), cx);
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        (self.wants_tools, self.is_applying) = (true, false);
        self.scroll = ScrollHandle::new();
        self.moved(cx);
        cx.emit(SetupEvent::Opened);
    }

    pub fn set_projects(&mut self, projects: Vec<SharedString>, cx: &mut Context<Self>) {
        if self.projects != projects {
            self.projects = projects;
            cx.notify();
        }
    }

    /// What came of [`SetupEvent::UseTools`]. It goes on if that worked.
    pub fn applied(&mut self, visit: Visit, has_worked: bool, cx: &mut Context<Self>) {
        self.is_applying = false;
        if has_worked {
            self.setup.next(visit);
        }
        self.moved(cx);
    }

    /// The setup may be on another step, or over.
    fn moved(&mut self, cx: &mut Context<Self>) {
        match self.setup.state() {
            State::Open(open) => (self.shown, self.is_running) = (Some(open), true),
            State::Hidden if self.is_running => {
                self.is_running = false;
                cx.emit(Done);
                cx.emit(SetupEvent::Completed);
            }
            State::Hidden | State::Deciding => {}
        }
        cx.notify();
    }

    fn change(&mut self, change: impl FnOnce(&mut Setup), cx: &mut Context<Self>) {
        change(&mut self.setup);
        self.moved(cx);
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        let State::Open(open) = self.setup.state() else {
            return;
        };
        if open.step() == Step::Orchestration {
            self.is_applying = true;
            cx.emit(SetupEvent::UseTools {
                is_on: self.wants_tools,
                visit: open.visit(),
            });
            cx.notify();
        } else {
            self.change(|setup| setup.next(open.visit()), cx);
        }
    }

    /// The open step, with its title.
    fn step(
        &self,
        open: Open,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let content = match open.step() {
            Step::Appearance => {
                theme_tiles(&self.choices, is_compact(window), window, cx).into_any_element()
            }
            Step::Providers => self.providers.clone().into_any_element(),
            Step::Projects => self.projects(sizing, window, cx),
            Step::Orchestration => {
                let turn = cx.listener(|this, _, _, cx| {
                    this.wants_tools = !this.wants_tools;
                    cx.notify();
                });
                let turn = (!self.is_applying).then(|| Box::new(turn) as _);
                steps::tools(self.wants_tools, turn, sizing, window, cx).into_any_element()
            }
        };
        div()
            .named(names::PANE)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(
                div()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(steps::heading(open.step(), window, cx))
                    .child(content),
            )
    }

    fn projects(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> AnyElement {
        let add = steps::add_project(sizing, window, cx).on_click(Box::new(
            cx.listener(|_, _, _, cx| cx.emit(SetupEvent::AddProject)),
        ));
        let has_projects = !self.projects.is_empty();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().flex().child(add))
            .when(has_projects, |step| {
                step.child(steps::added(&self.projects, sizing, window, cx))
            })
            .into_any_element()
    }

    /// The row of buttons.
    fn actions(&self, open: Open, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let button = |name, label: &'static str, look| {
            let is_busy = name == names::CONTINUE && self.is_applying;
            let button = TextButton::new(name, label, look).running(is_busy);
            button.draw(sizing, window, cx)
        };
        let skip = (!open.is_last()).then(|| {
            button(names::SKIP, "Skip setup", Look::Outlined).on_click(Box::new(
                cx.listener(|this, _, _, cx| this.change(Setup::complete, cx)),
            ))
        });
        let back = (!open.is_first()).then(|| {
            button(names::BACK, "Back", Look::Second).on_click(Box::new(
                cx.listener(|this, _, _, cx| this.change(Setup::back, cx)),
            ))
        });
        let label = if open.is_last() { "Finish" } else { "Continue" };
        let go_on = button(names::CONTINUE, label, Look::Main)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.go_on(cx))));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(div().children(skip))
            .child(div().flex().gap_2().children(back).child(go_on))
    }
}

fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

impl Filling for FirstSetup {
    const COVERS: [f32; 2] = [0.92, 0.92];
    const WIDTH: Pixels = px(880.);
    const HEIGHT: Option<Pixels> = Some(px(640.));
    const IS_BARE: bool = true;
    /// Behind the ones for a provider and for adding a project.
    const STAYS_BEHIND: bool = true;

    fn title(&self) -> SharedString {
        "Paseo".into()
    }

    fn subtitle(&self, _: Sizing, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let at = self.shown?.index() + 1;
        let text = format!("Step {at} of {}", Step::ALL.len());
        Some(sheet::subtitle(text, window, cx))
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let around = div().flex_1().min_h_0().flex();
        let Some(open) = self.shown else {
            return around;
        };
        let step = self.step(open, sizing, window, cx);
        let pane = div().flex_1().min_w_0().flex().flex_col().child(step);
        if is_compact(window) {
            return around.child(pane);
        }
        let go_to = |step| {
            let go = cx.listener(move |this: &mut Self, _: &_, _: &mut Window, cx| {
                this.go_to(step, cx);
            });
            Box::new(go) as _
        };
        let rail = rail(open, go_to, window, cx);
        let actions = div()
            .flex_none()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().colors.border)
            .child(self.actions(open, sizing, window, cx));
        around.child(rail).child(pane.child(actions))
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let actions = self
            .shown
            .map(|open| self.actions(open, sizing, window, cx));
        div().children(actions)
    }

    fn scroll(&self) -> Option<ScrollHandle> {
        Some(self.scroll.clone())
    }

    /// Closing it is the same as skipping it.
    fn left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.change(Setup::complete, cx);
    }
}
