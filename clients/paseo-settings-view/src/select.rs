//! Settings of which one of a few choices is taken, in a menu.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, Pixels, SharedString, Window, div, px};
use paseo_highlight::Theme as Syntax;
use paseo_settings::{
    ChatDisplay, PullRequestPlace, SendBehavior, SendShortcut, ServiceUrls, Settings, SidePane,
    SyntaxTheme,
};
use paseo_ui::dropdown::dropdown;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Item, Menu, MenuEvent, Opens};
use paseo_ui::theme::ActiveTheme;

use crate::choices::Choices;
use crate::names;
use paseo_ui::card::{Room, row};

/// Something in a workspace that can open beside the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    ExplorerFiles,
    Diffs,
    ChatFiles,
    DiffFiles,
    Subagents,
}

impl Source {
    const fn is_beside(self, side: &mut SidePane) -> &mut bool {
        match self {
            Self::ExplorerFiles => &mut side.explorer_files,
            Self::Diffs => &mut side.diffs,
            Self::ChatFiles => &mut side.chat_files,
            Self::DiffFiles => &mut side.diff_files,
            Self::Subagents => &mut side.subagents,
        }
    }
}

/// What a menu asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Question {
    SendShortcut,
    SendBehavior,
    ChatDisplay,
    Syntax,
    Place(Source),
    PullRequests,
    ServiceUrls,
    SidebarView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    SendShortcut(SendShortcut),
    SendBehavior(SendBehavior),
    ChatDisplay(ChatDisplay),
    Syntax(SyntaxTheme),
    Place(Source, bool),
    PullRequests(PullRequestPlace),
    ServiceUrls(ServiceUrls),
    /// Paseo's own. Others come with plugins.
    SidebarView,
}

const MOD: &str = if cfg!(any(target_os = "macos", target_os = "ios")) {
    "⌘"
} else {
    "Ctrl"
};

impl Question {
    const fn id(self) -> &'static str {
        match self {
            Self::SendShortcut => "send-shortcut",
            Self::SendBehavior => "send-behavior",
            Self::ChatDisplay => "chat-display",
            Self::Syntax => "syntax",
            Self::Place(Source::ExplorerFiles) => "explorer-files",
            Self::Place(Source::Diffs) => "diffs",
            Self::Place(Source::ChatFiles) => "chat-files",
            Self::Place(Source::DiffFiles) => "diff-files",
            Self::Place(Source::Subagents) => "subagents",
            Self::PullRequests => "pull-requests",
            Self::ServiceUrls => "service-urls",
            Self::SidebarView => "sidebar-view",
        }
    }

    const fn title(self) -> &'static str {
        match self {
            Self::SendShortcut => "Send shortcut",
            Self::SendBehavior => "Default send",
            Self::ChatDisplay => "Chat display",
            Self::Syntax => "Highlight theme",
            Self::Place(Source::ExplorerFiles) => "Clicking a file in the Explorer sidebar",
            Self::Place(Source::Diffs) => "Clicking a change in the Explorer sidebar or a chat",
            Self::Place(Source::ChatFiles) => "Clicking a file in an agent chat",
            Self::Place(Source::DiffFiles) => "Clicking a file in a diff",
            Self::Place(Source::Subagents) => "Clicking a subagent in an agent chat",
            Self::PullRequests => "Clicking a pull request in the Explorer sidebar",
            Self::ServiceUrls => "Clicking a script's service URL",
            Self::SidebarView => "View",
        }
    }

    fn hint(self, settings: &Settings) -> Option<SharedString> {
        let hint = match self {
            Self::SendBehavior => return Some(sending(settings)),
            Self::ChatDisplay => "How much of an agent's work the chat shows",
            Self::Syntax => "Colors for code, independent of the app theme",
            Self::SendShortcut
            | Self::Place(_)
            | Self::PullRequests
            | Self::ServiceUrls
            | Self::SidebarView => return None,
        };
        Some(hint.into())
    }

    const fn menu_width(self) -> Pixels {
        match self {
            Self::Syntax => px(200.),
            _ => px(220.),
        }
    }

    fn answers(self) -> Vec<Answer> {
        fn all<T: Copy>(all: &[T], answer: fn(T) -> Answer) -> Vec<Answer> {
            all.iter().copied().map(answer).collect()
        }
        match self {
            Self::SendShortcut => all(SendShortcut::ALL, Answer::SendShortcut),
            Self::SendBehavior => all(SendBehavior::ALL, Answer::SendBehavior),
            Self::ChatDisplay => all(ChatDisplay::ALL, Answer::ChatDisplay),
            Self::Syntax => all(SyntaxTheme::ALL, Answer::Syntax),
            Self::Place(source) => {
                let place = |is_beside| Answer::Place(source, is_beside);
                [false, true].map(place).into()
            }
            Self::PullRequests => all(PullRequestPlace::ALL, Answer::PullRequests),
            Self::ServiceUrls => all(ServiceUrls::ALL, Answer::ServiceUrls),
            Self::SidebarView => vec![Answer::SidebarView],
        }
    }

    fn chosen(self, settings: &Settings) -> Answer {
        match self {
            Self::SendShortcut => Answer::SendShortcut(settings.send_shortcut),
            Self::SendBehavior => Answer::SendBehavior(settings.send_behavior),
            Self::ChatDisplay => Answer::ChatDisplay(settings.chat_display),
            Self::Syntax => Answer::Syntax(settings.syntax_theme),
            Self::Place(source) => {
                let mut side = settings.side_pane;
                Answer::Place(source, *source.is_beside(&mut side))
            }
            Self::PullRequests => Answer::PullRequests(settings.pull_request_place),
            Self::ServiceUrls => Answer::ServiceUrls(settings.service_urls),
            Self::SidebarView => Answer::SidebarView,
        }
    }
}

/// What sending does with the keys that were chosen.
fn sending(settings: &Settings) -> SharedString {
    let does = match (settings.send_shortcut, settings.send_behavior) {
        (SendShortcut::Enter, SendBehavior::Interrupt) => {
            "Enter interrupts. Command/Ctrl+Enter queues."
        }
        (SendShortcut::Enter, SendBehavior::Steer) => {
            "Enter steers the active turn. Command/Ctrl+Enter queues."
        }
        (SendShortcut::Enter, SendBehavior::Queue) => "Enter queues. Command/Ctrl+Enter submits.",
        (SendShortcut::ModEnter, behavior) => {
            let does = match behavior {
                SendBehavior::Interrupt => "interrupts",
                SendBehavior::Steer => "steers the active turn",
                SendBehavior::Queue => "queues",
            };
            let keys = format!("{MOD}+Enter {does}. Enter inserts a new line.");
            return format!("When the agent is running, {keys}").into();
        }
    };
    format!("When the agent is running, {does}").into()
}

impl Answer {
    /// Alone in its menu, not among all.
    const fn id(self) -> &'static str {
        match self {
            Self::SendShortcut(shortcut) => shortcut.as_str(),
            Self::SendBehavior(behavior) => behavior.as_str(),
            Self::ChatDisplay(display) => display.as_str(),
            Self::Syntax(syntax) => syntax.as_str(),
            Self::Place(_, false) => "main",
            Self::Place(_, true) => "side",
            Self::PullRequests(place) => place.as_str(),
            Self::ServiceUrls(urls) => urls.as_str(),
            Self::SidebarView => "default",
        }
    }

    fn label(self) -> SharedString {
        let label = match self {
            Self::SendShortcut(SendShortcut::Enter) => "Enter",
            Self::SendShortcut(SendShortcut::ModEnter) => return format!("{MOD}+Enter").into(),
            Self::SendBehavior(SendBehavior::Interrupt) => "Interrupt",
            Self::SendBehavior(SendBehavior::Steer) => "Steer",
            Self::SendBehavior(SendBehavior::Queue) => "Queue",
            Self::ChatDisplay(ChatDisplay::Full) => "Full",
            Self::ChatDisplay(ChatDisplay::CollapseToolCalls) => "Collapse tool calls",
            Self::ChatDisplay(ChatDisplay::CollapseTurns) => "Collapse turns",
            Self::Syntax(syntax) => colors(syntax).label(),
            Self::Place(_, false) | Self::PullRequests(PullRequestPlace::Main) => "Main panel",
            Self::Place(_, true) | Self::PullRequests(PullRequestPlace::Side) => "On the side",
            Self::PullRequests(PullRequestPlace::Explorer) => "Explorer sidebar",
            Self::ServiceUrls(ServiceUrls::Ask) => "Ask",
            Self::ServiceUrls(ServiceUrls::InApp) => "In Paseo",
            Self::ServiceUrls(ServiceUrls::External) => "External browser",
            Self::SidebarView => "Default view",
        };
        label.into()
    }

    const fn take(self, settings: &mut Settings) {
        match self {
            Self::SendShortcut(shortcut) => settings.send_shortcut = shortcut,
            Self::SendBehavior(behavior) => settings.send_behavior = behavior,
            Self::ChatDisplay(display) => settings.chat_display = display,
            Self::Syntax(syntax) => settings.syntax_theme = syntax,
            Self::Place(source, is_beside) => {
                *source.is_beside(&mut settings.side_pane) = is_beside;
            }
            Self::PullRequests(place) => settings.pull_request_place = place,
            Self::ServiceUrls(urls) => settings.service_urls = urls,
            Self::SidebarView => {}
        }
    }
}

pub(crate) fn colors(choice: SyntaxTheme) -> Syntax {
    Syntax::from_id(choice.as_str()).unwrap_or_default()
}

/// A row with such a menu.
pub(crate) struct Select {
    question: Question,
    choices: Entity<Choices>,
    menu: Entity<Menu<Answer>>,
}

impl Select {
    pub(crate) fn new(
        question: Question,
        choices: Entity<Choices>,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = names::select_menu(question.id());
        let menu = cx.new(|cx| {
            Menu::<Answer>::new(name, Opens::BelowAtEnd, cx).width(question.menu_width())
        });
        cx.subscribe(&menu, |this, _, event, cx| {
            if let MenuEvent::Chosen(answer) = event {
                this.choices.update(cx, |choices, cx| {
                    choices.change(|settings| answer.take(settings), cx);
                });
            }
            cx.notify();
        })
        .detach();
        Self {
            question,
            choices,
            menu,
        }
    }

    pub(crate) fn row(&self, sizing: Sizing, window: &Window, cx: &mut Context<Self>) -> Div {
        let question = self.question;
        let settings = self.choices.read(cx).settings();
        let (chosen, hint) = (question.chosen(settings), question.hint(settings));
        let label = chosen.label();
        let spoken = format!("{}: {label}", question.title());
        let name = names::select(question.id());
        let button = dropdown(name, spoken, label, sizing, window, cx).on_click(Box::new(
            cx.listener(move |this, _, window, cx| {
                this.menu.update(cx, |menu, cx| {
                    let items = question.answers().into_iter().map(|answer| {
                        let item = Item::new(names::answer(answer.id()), answer.label(), answer);
                        item.chosen(answer == chosen).into()
                    });
                    menu.show(items.collect(), cx);
                    menu.toggle(window, cx);
                });
            }),
        ));
        let button = div().relative().child(button).child(self.menu.clone());
        let control = (button.into_any_element(), Room::Own);
        row(
            (question.title().into(), hint),
            control,
            sizing,
            cx.theme(),
            window,
        )
    }
}
