//! What an agent did: its tool calls and thoughts, one by one, in groups, or a whole turn.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, Pixels, SharedString, Window, div, px};
use paseo_chat::{
    Folded, Group, Outcome, Place, Sign, Told, outcome, spoken, target, tell, thinking,
};
use paseo_client::chat::{Content, Row};
use paseo_content::markdown::prepare::Growth;
use paseo_protocol::AgentPermissionRequestPayloadDetail as Detail;
use paseo_ui::icon::Icon;

use crate::approval::card;
use crate::badge::{Act, Badge, Shape};
use crate::details::{self, Of, Room};
use crate::known::Known;
use crate::opened::{Fold, Opened};
use crate::plan::Plan;
use crate::scroll::Capped;
use crate::texts::{Shelf, Texts};
use crate::{names, notes, plan, row};

/// How high the calls of a group get.
const MOST: Pixels = px(460.);

/// What a click does.
pub(crate) enum Wish {
    Toggle(Fold),
    /// Shows the details of a call in a sheet.
    Look {
        id: String,
        told: Box<Told>,
    },
    OpenFile(String),
}

pub(crate) type Grant = Rc<dyn Fn(Wish, &mut App)>;

/// Draws the work in a chat.
pub(crate) struct Work<'a> {
    pub(crate) opened: &'a Opened,
    pub(crate) known: &'a Known,
    /// Thoughts that stand for themselves are open, also on a phone.
    pub(crate) shows_thoughts: bool,
    pub(crate) wish: Grant,
    pub(crate) texts: Entity<Texts>,
    /// Calls and groups open in sheets.
    pub(crate) is_compact: bool,
}

pub(crate) fn icon(sign: Sign) -> Icon {
    match sign {
        Sign::Wrench => Icon::Wrench,
        Sign::Terminal => Icon::SquareTerminal,
        Sign::Eye => Icon::Eye,
        Sign::Pencil => Icon::Pencil,
        Sign::Magnifier => Icon::Search,
        Sign::Robot => Icon::Bot,
        Sign::Sparkles => Icon::Sparkles,
        Sign::Brain => Icon::Brain,
        Sign::Microphone => Icon::MicVocal,
        Sign::Paseo => Icon::Paseo,
    }
}

impl Work<'_> {
    pub(crate) fn toggle(&self, fold: Fold) -> Act {
        let wish = self.wish.clone();
        Rc::new(move |_, cx| wish(Wish::Toggle(fold.clone()), cx))
    }

    fn look(&self, id: &str, told: &Told) -> Act {
        let wish = self.wish.clone();
        let (id, told) = (id.to_owned(), Box::new(told.clone()));
        Rc::new(move |_, cx| {
            let (id, told) = (id.clone(), told.clone());
            wish(Wish::Look { id, told }, cx);
        })
    }

    pub(crate) fn shelf(&self, id: &str) -> Shelf {
        Shelf {
            texts: self.texts.clone(),
            row: SharedString::from(id),
        }
    }

    /// A tool call or a thought.
    pub(crate) fn call(
        &self,
        row: &Row,
        is_alone: bool,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let told = match &row.content {
            Content::Thought(thought) => thinking(thought),
            Content::ToolCall(call) => {
                if let Some(said) = spoken(call) {
                    return Some(notes::spoken(
                        &row.id,
                        &said,
                        &self.shelf(&row.id),
                        window,
                        cx,
                    ));
                }
                if let Detail::Plan(plan) = &call.detail {
                    return Some(self.plan(&row.id, &plan.text, outcome(call), cx));
                }
                let agent = target(call).and_then(|id| self.known.agents.get(&id));
                let place = Place {
                    folder: self.known.folder.as_deref(),
                    agent: agent.and_then(|agent| agent.title.as_deref()),
                };
                tell(call, place)
            }
            _ => return None,
        };
        let growth = match &row.content {
            Content::Thought(thought) if thought.is_streaming => Some(Growth::Growing),
            Content::Thought(_) => Some(Growth::Complete),
            _ => None,
        };
        Some(self.told(&row.id, &told, growth, is_alone, window, cx))
    }

    /// A plan that needs no answer any more.
    fn plan(&self, id: &str, text: &str, outcome: Option<Outcome>, cx: &App) -> AnyElement {
        let name = names::plan(id);
        let fold = Fold::Plan {
            id: id.to_owned(),
            outcome,
        };
        let plan = Plan {
            title: plan::title(outcome),
            about: None,
            text,
            is_open: self.opened.has(&fold),
            toggle_name: names::toggle(&name),
            toggle: {
                let toggle = self.toggle(fold);
                Box::new(move |_, window, cx| toggle(window, cx))
            },
            shelf: self.shelf(id),
        };
        plan.draw(card(name, cx).my_3(), cx).into_any_element()
    }

    fn told(
        &self,
        id: &str,
        told: &Told,
        growth: Option<Growth>,
        is_alone: bool,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let name = names::call(id);
        let of = Of {
            name: name.clone(),
            shelf: self.shelf(id),
            growth,
        };
        let id = id.to_owned();
        let starts_open = growth.is_some() && is_alone && self.shows_thoughts;
        let has_sheet = self.is_compact && !starts_open;
        let look = (has_sheet && told.opens).then(|| self.look(&id, told));
        let fold = Fold::Call {
            id,
            is_alone,
            starts_open,
        };
        let is_open = !has_sheet && told.opens && self.opened.has(&fold);
        let open_file = told.file.clone().map(|file| -> Act {
            let wish = self.wish.clone();
            Rc::new(move |_, cx| wish(Wish::OpenFile(file.clone()), cx))
        });
        Badge {
            details: is_open.then(|| details::details(&of, told, Room::CARD, window, cx)),
            name,
            label: SharedString::from(&told.label),
            about: told.about.as_ref().map(SharedString::from),
            icon: icon(told.sign),
            is_running: told.is_running,
            has_failed: told.has_failed,
            is_open,
            shape: Shape::Card,
            toggle: look.or_else(|| told.opens.then(|| self.toggle(fold))),
            open_file,
        }
        .into_any_element()
    }

    pub(crate) fn group(&self, group: &Group, window: &Window, cx: &App) -> AnyElement {
        let name = names::group(&group.id);
        let fold = Fold::Group(group.id.clone());
        let is_open = !self.is_compact && self.opened.has(&fold);
        let calls = is_open.then(|| {
            let calls = group.calls.iter();
            let calls = calls.filter_map(|call| self.call(call, false, window, cx));
            let content = div()
                .pt_1()
                .px(px(13.))
                .child(row::rail(cx).children(calls));
            // Who reads an earlier call stays there.
            let (latest, earlier) = group.calls.split_last().expect("a group has calls");
            let reads = earlier.iter().any(|call| self.opened.has_call(&call.id));
            Capped {
                name: names::details(&name),
                most: MOST,
                latest: (!reads).then(|| SharedString::from(&latest.id)),
                content: content.into_any_element(),
            }
            .into_any_element()
        });
        Badge {
            name,
            label: group.work.sentence().into(),
            about: None,
            icon: Icon::Wrench,
            is_running: group.is_running,
            has_failed: false,
            is_open,
            shape: Shape::Pill,
            toggle: Some(self.toggle(fold)),
            open_file: None,
            details: calls,
        }
        .into_any_element()
    }

    /// The line that stands for a turn. The rows of the turn follow it when it is open.
    pub(crate) fn turn(&self, turn: &Folded) -> AnyElement {
        let label = turn.work.sentence();
        Badge {
            name: names::turn(&turn.host),
            label: if label.is_empty() {
                "View turn details".into()
            } else {
                label.into()
            },
            about: None,
            icon: Icon::Summary,
            is_running: false,
            has_failed: false,
            is_open: turn.is_open,
            shape: Shape::Pill,
            toggle: Some(self.toggle(Fold::Turn(turn.host.clone()))),
            open_file: None,
            details: None,
        }
        .into_any_element()
    }
}
