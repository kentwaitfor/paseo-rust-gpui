//! What somebody writes about lines. The page only keeps room for it, and says where it goes.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, Pixels, Role, Window, div, px};
use paseo_content::diff::{Arrangement, Position, Rooms, Section, Spot};

use super::{Diffs, DiffsEvent};
use crate::control::{Control, Ring};
use crate::icon::Icon;
use crate::names::{DIFF_COMMENT, Named};
use crate::theme::{ActiveTheme, radius};

const BUTTON: Pixels = px(22.);
/// How far the button reaches into the numbers.
const BEFORE_LINE: f64 = 12.;

/// Draws what is written about a line, if there is something.
pub type DrawNote = Rc<dyn Fn(&Spot, &mut Window, &mut App) -> Option<AnyElement>>;

/// What is written about the changes. It goes over the page, as wide as the column of its line.
#[derive(Clone)]
pub struct Notes {
    /// How high it is below each line.
    pub rooms: Rooms,
    pub draw: DrawNote,
}

/// Where the button is that starts a comment.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Adding {
    spot: Spot,
    pub left: f64,
    /// In the window that the page is seen through.
    pub top: f64,
}

impl Diffs {
    /// None if nobody can write about these changes.
    pub fn set_notes(&mut self, notes: Option<Notes>, cx: &mut Context<Self>) {
        let rooms = |notes: &Option<Notes>| notes.as_ref().map(|notes| notes.rooms.clone());
        let is_changed = rooms(&self.notes) != rooms(&notes);
        self.notes = notes;
        if self.notes.is_none() {
            self.adding = None;
        }
        if is_changed {
            self.change(false, cx);
        }
    }

    /// The line at a place, if it has a number.
    pub(super) fn spot_at(&self, position: Position) -> Option<Spot> {
        self.notes.as_ref()?;
        let section = self.document()?.sections().get(position.section)?;
        let cells = section.shown_rows().get(position.row)?.cells()?;
        section.spot(cells.get(position.column)?)
    }

    pub(super) fn point_at(&mut self, position: Option<Position>, cx: &mut Context<Self>) {
        let adding = position.and_then(|position| {
            let spot = self.spot_at(position)?;
            let document = self.document()?;
            let section: &Section = &document.sections()[position.section];
            let row = &section.rows[position.row];
            let column = match document.setting().arrangement {
                Arrangement::Unified => 0.,
                Arrangement::Split => position.column as f64 * document.column_width(row.cells()?),
            };
            let line_height = document.setting().line_height;
            Some(Adding {
                spot,
                left: column + section.gutter - BEFORE_LINE,
                top: section.body() + row.top - self.scroll
                    + (line_height - f64::from(BUTTON)) / 2.,
            })
        });
        if self.adding != adding {
            self.adding = adding;
            cx.notify();
        }
    }
}

pub(super) fn button(diffs: Entity<Diffs>, adding: &Adding, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let button = div()
        .named(DIFF_COMMENT)
        .role(Role::Button)
        .aria_label("Add review comment")
        .occlude()
        .size(BUTTON)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .bg(theme.colors.accent)
        .child(
            Icon::Plus
                .draw_with(px(16.), 2.4)
                .text_color(theme.colors.accent_foreground),
        );
    let spot = adding.spot.clone();
    Control::new(DIFF_COMMENT, button, Ring::Around(radius::MD))
        .on_click(Box::new(move |_, _, cx| {
            let event = DiffsEvent::Commented(spot.clone());
            diffs.update(cx, |_, cx| cx.emit(event));
        }))
        .into_any_element()
}

/// Something written about a line. The page behind it hears nothing but the wheel.
pub(super) fn over(diffs: Entity<Diffs>, note: AnyElement) -> AnyElement {
    div()
        .size_full()
        .block_mouse_except_scroll()
        .cursor_text()
        .on_mouse_move(move |_, _, cx| diffs.update(cx, |diffs, cx| diffs.point_at(None, cx)))
        .child(note)
        .into_any_element()
}
