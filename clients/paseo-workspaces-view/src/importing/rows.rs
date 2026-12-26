//! The sessions to choose from.

use gpui::prelude::*;
use gpui::{Context, FocusHandle, Role, Stateful, Subscription, Window, div, px};
use jiff::Zoned;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::importing::{Page, Row, SessionKey};

use super::{BEYOND, FEW, ImportSession};
use crate::ago::{ago, in_words};
use crate::names;

pub(super) struct Place {
    key: SessionKey,
    focus: FocusHandle,
    _focused: Subscription,
}

impl ImportSession {
    /// Tells the list which rows are new. The others stay where the user scrolled them.
    pub(super) fn follow_rows(&mut self, page: &Page, window: &mut Window, cx: &mut Context<Self>) {
        let (rows, places) = (&page.rows, &self.places);
        let is_same = |(row, place): &(&Row, &Place)| row.key == place.key;
        let start = rows.iter().zip(places).take_while(is_same).count();
        let (old, new) = (places.len() - start, rows.len() - start);
        let ends = rows.iter().rev().zip(places.iter().rev());
        let end = ends.take(old.min(new)).take_while(is_same).count();

        let was_long = places.len() > FEW;
        let gone = start..places.len() - end;
        let mut before: Vec<_> = self.places.splice(gone.clone(), []).collect();
        let added: Vec<_> = rows[start..rows.len() - end]
            .iter()
            .map(|row| {
                // A row that moves keeps the keyboard.
                match before.iter().position(|place| place.key == row.key) {
                    Some(at) => before.swap_remove(at),
                    None => Self::place(row.key.clone(), window, cx),
                }
            })
            .collect();
        let handles: Vec<_> = added
            .iter()
            .map(|place| Some(place.focus.clone()))
            .collect();
        self.places.splice(start..start, added);
        // Above them is one more item.
        self.list
            .splice_focusable(gone.start + 1..gone.end + 1, handles);
        if was_long {
            self.list.remeasure();
        } else {
            self.list.scroll_to(gpui::ListOffset::default());
        }
    }

    fn place(key: SessionKey, window: &mut Window, cx: &mut Context<Self>) -> Place {
        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let own = key.clone();
        Place {
            key,
            _focused: cx.on_focus(&focus, window, move |_, window, cx| {
                let own = own.clone();
                // It is told while the window draws, when a change would not be noticed.
                cx.defer_in(window, move |sheet, window, cx| {
                    let at = sheet.places.iter().position(|place| place.key == own);
                    if let Some(at) = at.filter(|_| window.last_input_was_keyboard()) {
                        // Tab only finds what is drawn, so the rows beside it have to be.
                        sheet.list.scroll_to_reveal_item(at);
                        sheet.list.scroll_to_reveal_item(at + 2);
                    }
                    cx.notify();
                });
            }),
            focus,
        }
    }

    pub(super) fn draw_row(
        &self,
        row: &Row,
        now: &Zoned,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let (line, small_line) = lines(window);
        let muted = colors.foreground_muted;
        let (over, pressed) = (colors.surface_hover, colors.surface_selected);
        let is_disabled = self.page.is_busy;
        let place = self.places.iter().find(|place| place.key == row.key);
        let focus = place.map(|place| &place.focus);
        let has_ring =
            window.last_input_was_keyboard() && focus.is_some_and(|focus| focus.is_focused(window));
        let time = match row.is_importing {
            true => "Importing...".into(),
            false => in_words(ago(row.last_activity, now).0),
        };
        let small = || div().text_size(theme.font_sizes.sm).line_height(small_line);
        let key = row.key.clone();
        let icon = Icon::of_provider(&row.key.provider).draw(icon::MD, sizing);
        let title = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(line)
            .text_color(colors.foreground)
            .child(row.title.clone());
        let preview = div()
            .min_w_0()
            .line_clamp(2)
            .text_ellipsis()
            .text_size(theme.font_sizes.base)
            .line_height(px(20.))
            .text_color(muted)
            .child(row.preview.clone());
        let folder = row.folder.clone().map(|folder| {
            small()
                .named(names::importing_folder(&row.key))
                .truncate()
                .text_color(muted)
                .child(folder)
        });
        div()
            .named(names::importing_session(&row.key))
            .role(Role::Button)
            .aria_label(row.title.clone())
            .relative()
            .px(BEYOND)
            .py_2()
            .flex()
            .items_start()
            .gap_2()
            .rounded(radius::LG)
            .when(!is_disabled, |row| {
                row.cursor_pointer()
                    .hover(move |row| row.bg(over))
                    .active(move |row| row.bg(pressed))
                    .when_some(focus, |row, focus| row.track_focus(focus))
                    .on_click(cx.listener(move |sheet, _, window, cx| {
                        sheet.import(&key, window, cx);
                    }))
            })
            .child(
                div()
                    .flex_none()
                    .w(icon::MD)
                    .pt(px(2.))
                    .flex()
                    .justify_center()
                    .child(icon.text_color(muted)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_2()
                            .child(title)
                            .child(small().flex_none().text_color(muted).child(time)),
                    )
                    .child(preview)
                    .children(folder),
            )
            .children(has_ring.then(|| {
                let ring = div().absolute().top_0().right_0().bottom_0().left_0();
                ring.rounded(radius::LG)
                    .border_2()
                    .border_color(colors.ring)
            }))
    }
}
