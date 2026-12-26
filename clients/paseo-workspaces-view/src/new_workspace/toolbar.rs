//! Between the search and the list of what a worktree can start from: which of the two lists it is,
//! and what happens with what the user picks.

use gpui::prelude::*;
use gpui::{Context, SharedString, WeakEntity, Window, div, px};
use paseo_ui::control::{Press, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::names::Name;
use paseo_ui::pointer::sizing;
use paseo_ui::segments::{Segment, small_segments};
use paseo_workspaces::new_workspace::{Action, Kind};

use super::{FieldsEvent, FieldsView, names};

/// A narrower window has no room for the long names.
const SHORT_BELOW: gpui::Pixels = px(390.);

pub(super) struct Toolbar {
    fields: WeakEntity<FieldsView>,
}

impl Toolbar {
    pub(super) const fn new(fields: WeakEntity<FieldsView>) -> Self {
        Self { fields }
    }

    fn press(&self, act: impl Fn(&mut FieldsView, &mut Context<FieldsView>) + 'static) -> Press {
        let fields = self.fields.clone();
        Box::new(move |_, _, cx| {
            let _ = fields.update(cx, |fields, cx| act(fields, cx));
        })
    }
}

fn segment(
    name: Name,
    label: impl Into<SharedString>,
    is_selected: bool,
    on_choose: Press,
) -> Segment {
    Segment {
        name,
        label: label.into(),
        icon: None,
        is_selected,
        why_not: None,
        tooltip: None,
        is_disabled: false,
        on_choose,
    }
}

impl Render for Toolbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex().items_center().justify_between().gap_2();
        let Some(fields) = self.fields.upgrade() else {
            return row;
        };
        let fields = fields.read(cx);
        let Some(base) = &fields.shown.base else {
            return row;
        };
        let changes = match (window.viewport_size().width < SHORT_BELOW, base.is_gitlab) {
            (false, false) => "Pull requests",
            (false, true) => "Merge requests",
            (true, false) => "PRs",
            (true, true) => "MRs",
        };
        let kind = fields.kind;
        let of_kind = |name, label: &'static str, own: Kind| {
            let press = self.press(move |fields, cx| fields.show_kind(own, cx));
            segment(name, label, own == kind, press)
        };
        let kinds = [
            of_kind(names::BRANCHES, "Branches", Kind::Branch),
            of_kind(names::CHANGES, changes, Kind::Change),
        ];
        let action = base.action(kind);
        let of_action = |name, label: &'static str, hint: &'static str, own: Action| {
            let press = self.press(move |_, cx| cx.emit(FieldsEvent::Action(kind, own)));
            Segment {
                tooltip: Some(Tooltip::new(hint, Side::Bottom)),
                ..segment(name, label, own == action, press)
            }
        };
        let actions = base.chooses_action.then(|| {
            [
                of_action(
                    names::BRANCH_OFF,
                    "Branch off",
                    "Start a new branch from it",
                    Action::BranchOff,
                ),
                of_action(
                    names::CHECK_OUT,
                    "Check out",
                    "Work on it directly",
                    Action::CheckOut,
                ),
            ]
        });
        let sizing = sizing(window, cx);
        let kinds = small_segments(names::KINDS, kinds, sizing, window, cx);
        let actions =
            actions.map(|actions| small_segments(names::ACTIONS, actions, sizing, window, cx));
        row.child(kinds).children(actions)
    }
}
