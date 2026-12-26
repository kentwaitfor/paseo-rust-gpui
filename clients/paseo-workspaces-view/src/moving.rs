//! Moving pinned rows, projects and the workspaces of a project by dragging them.

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Context, Entity, Modifiers, MouseDownEvent, Window};
use paseo_ui::dragging::{Reorder, Reordering, handle};
use paseo_ui::pointer::Pointer;
use paseo_ui::shortcut::Keyboard;
use paseo_workspaces::{
    Body, Group, GroupKey, List, ProjectKey, Reordered, Row, Rows, Sequence, WorkspaceKey,
};

use crate::lifted::Spread;
use crate::view::{ListEvent, ListView, Look};

/// What the list does while something is dragged, and until then.
pub(crate) struct Moving {
    pub(crate) own: Entity<Reordering<Sequence>>,
    /// What changed since the drag started. It shows after that.
    pub(crate) next: Option<List>,
    /// The mouse went down on this row, which opened it. The click then does nothing more.
    opened: Option<WorkspaceKey>,
}

impl Moving {
    pub(crate) fn new(own: Entity<Reordering<Sequence>>) -> Self {
        Self {
            own,
            next: None,
            opened: None,
        }
    }
}

impl ListView {
    pub(crate) fn hear_moving(
        &mut self,
        _: &Entity<Reordering<Sequence>>,
        event: &Reorder<Sequence>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            Reorder::Started => return self.leave_card(cx),
            Reorder::Cancelled => {}
            Reorder::Dropped { list, from, to } => {
                if let Some(new) = reordered(&self.list, list, *from, *to) {
                    cx.emit(ListEvent::Reorder(new));
                }
            }
        }
        // Whoever heard of the new order may have told already how the list is now.
        let view = cx.weak_entity();
        window.defer(cx, move |_, cx| {
            let _ = view.update(cx, |view, cx| {
                if let Some(next) = view.moving.next.take() {
                    let selected = view.selected.clone();
                    view.show(next, selected, cx);
                }
            });
        });
    }

    /// Whether a drag just ended with this press.
    pub(crate) fn has_dragged(&self, cx: &App) -> bool {
        self.moving.own.read(cx).takes_press()
    }

    pub(crate) fn is_dragged(&self, list: &Sequence, item: usize, cx: &App) -> bool {
        self.moving.own.read(cx).is_dragged(list, item)
    }

    /// The rows of a part of the list, which the user can move if it is a sequence.
    pub(crate) fn rows_of(
        &self,
        rows: &Rows,
        moves: Option<Sequence>,
        spread: Spread,
        look: &Look,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let leading = rows
            .leading
            .iter()
            .map(|row| self.row(row, false, look, cx));
        let mut all: Vec<_> = leading.collect();
        let Some(list) = moves else {
            all.extend(rows.shown.iter().map(|row| self.row(row, false, look, cx)));
            return all;
        };
        let count = rows.shown.len();
        let draw = |(item, row): (usize, &Row)| {
            let own = self.row(row, self.is_dragged(&list, item, cx), look, cx);
            let is_written = self.fields.contains_key(&row.workspace.key);
            if is_written || self.selection.is_some() {
                return own;
            }
            handle(&self.moving.own, (list.clone(), item, count), own).into_any_element()
        };
        let rows: Vec<_> = rows.shown.iter().enumerate().map(draw).collect();
        if count > 0 {
            let rows = self.moving.own.read(cx).items(&list, rows);
            all.push(rows.gap(spread.between).into_any_element());
        }
        all
    }

    /// The room that the parts of a project take while it is dragged.
    pub(crate) fn spread(&self, at: usize, group: &Group, cx: &App) -> Spread {
        let place = self.moving.own.read(cx).place_of(Sequence::Projects, at);
        let rows = &group.rows;
        let items = 1 + rows.leading.iter().len() + rows.shown.len();
        let items = items + usize::from(rows.more.is_some() || group.offers_first());
        place.map_or_else(Spread::default, |place| {
            Spread::of(place.size.height, items)
        })
    }

    /// The mouse went down on a row. It opens at once, where the sidebar stays.
    pub(crate) fn hold_row(
        &mut self,
        key: &WorkspaceKey,
        event: &MouseDownEvent,
        is_docked: bool,
        cx: &mut Context<Self>,
    ) {
        let opens = is_docked
            && self.selection.is_none()
            && !Pointer::of(cx).is_finger()
            && !event.modifiers.shift
            && !is_command(event.modifiers, cx);
        self.moving.opened = opens.then(|| key.clone());
        if opens {
            cx.emit(ListEvent::Open(key.clone()));
        }
    }

    /// Whether this click still has something to do.
    pub(crate) fn hears_click(&mut self, key: &WorkspaceKey, event: &ClickEvent, cx: &App) -> bool {
        let is_open = self.moving.opened.take().as_ref() == Some(key);
        let is_new = !is_open || event.is_keyboard() || is_command(event.modifiers(), cx);
        is_new && !self.has_dragged(cx)
    }
}

pub(crate) fn is_command(keys: Modifiers, cx: &App) -> bool {
    match Keyboard::of(cx) {
        Keyboard::Mac => keys.platform,
        Keyboard::Other => keys.control,
    }
}

/// The places count only what can move.
fn reordered(list: &List, sequence: &Sequence, from: usize, to: usize) -> Option<Reordered> {
    let keys = |rows: &Rows| {
        let keys = rows.shown.iter().map(|row| row.workspace.key.clone());
        moved(keys.collect(), from, to)
    };
    let groups = match &list.workspaces.body {
        Body::Groups(groups) => &groups[..],
        Body::Folded(_) | Body::Empty(_) => &[],
    };
    Some(match sequence {
        Sequence::Pinned => Reordered::Pinned(keys(&list.pinned.as_ref()?.rows)?),
        Sequence::Projects => {
            let projects = groups.iter().filter_map(|group| match &group.key {
                GroupKey::Project(key) => Some(key.clone()),
                _ => None,
            });
            Reordered::Projects(moved(projects.collect::<Vec<ProjectKey>>(), from, to)?)
        }
        Sequence::Workspaces(project) => {
            let own = GroupKey::Project(project.clone());
            let group = groups.iter().find(|group| group.key == own)?;
            Reordered::Workspaces(project.clone(), keys(&group.rows)?)
        }
    })
}

fn moved<K>(mut keys: Vec<K>, from: usize, to: usize) -> Option<Vec<K>> {
    if from >= keys.len() || to >= keys.len() {
        return None;
    }
    let own = keys.remove(from);
    keys.insert(to, own);
    Some(keys)
}
