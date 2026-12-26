//! The form in a drawer at the right, beside the list or over it.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, Window, div, px};
use paseo_ui::card::line;
use paseo_ui::control::{Control, Press};
use paseo_ui::grab::moves_window;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Entry, Item};
use paseo_ui::names::Named;
use paseo_ui::overlay::focus_beside;
use paseo_ui::shell::{FocusNext, FocusPrevious, Room};
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_ui::toolbar::{menu_button, toolbar_button};

use crate::look::Shape;
use crate::names;
use crate::page::{DRAWER_WIDTH, ProfilesPage, RowAct};
use crate::sheet::buttons;

impl ProfilesPage {
    fn drawer_button(
        named: (paseo_ui::names::Name, &'static str),
        icon: Icon,
        is_disabled: bool,
        press: Press,
        sizing: Sizing,
        cx: &Context<Self>,
    ) -> Control {
        toolbar_button(named, icon, sizing, cx.theme())
            .disabled(is_disabled)
            .on_click(press)
    }

    fn drawer_actions(
        &self,
        is_new: bool,
        is_saving: bool,
        title: &str,
        sizing: Sizing,
        cx: &mut Context<Self>,
    ) -> Div {
        let step = |is_after| {
            Box::new(
                cx.listener(move |page: &mut Self, _: &_, window: &mut _, cx: &mut _| {
                    page.step(is_after, window, cx);
                }),
            )
        };
        let steps = (!is_new).then(|| {
            let is_first = self.beside(false).is_none();
            let is_last = self.beside(true).is_none();
            let up = (names::PREVIOUS, "Previous profile");
            let down = (names::NEXT, "Next profile");
            let up = Self::drawer_button(
                up,
                Icon::ArrowUp,
                is_first || is_saving,
                step(false),
                sizing,
                cx,
            );
            let down = Self::drawer_button(
                down,
                Icon::ArrowDown,
                is_last || is_saving,
                step(true),
                sizing,
                cx,
            );
            [up, down]
        });
        let more = (!is_new).then(|| {
            let label = format!("Actions for {title}");
            let opened = self.more.clone();
            let named = (names::MORE, label);
            let is_open = self.more.read(cx).is_open();
            let icon = Icon::EllipsisVertical;
            let button = menu_button(named, icon, is_open, sizing, cx.theme())
                .disabled(is_saving)
                .on_click(Box::new(move |_, window, cx| {
                    opened.update(cx, |menu, cx| {
                        menu.show(more_entries(), cx);
                        menu.toggle(window, cx);
                    });
                }));
            div().relative().child(button).child(self.more.clone())
        });
        let close = cx.listener(|page, _, window, cx| page.close(window, cx));
        let close = Self::drawer_button(
            (names::CLOSE, "Close"),
            Icon::X,
            is_saving,
            Box::new(close),
            sizing,
            cx,
        );
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .children(steps.into_iter().flatten())
            .children(more)
            .child(close)
    }

    /// What is above and below the fields does not scroll.
    fn drawer_panel(
        &self,
        room: &Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let form = self.editor.as_ref()?.form.clone();
        let sizing = room.sizing;
        let own = form.read(cx);
        let (title, subtitle) = (own.title(), own.subtitle());
        let (is_new, is_saving) = (own.is_new(), own.is_saving());
        let look = form.update(cx, |form, cx| form.look_button(Shape::Hero, sizing, cx));
        let actions = self.drawer_actions(is_new, is_saving, &title, sizing, cx);
        let cancel = Box::new(cx.listener(|page: &mut Self, _, window, cx| page.close(window, cx)));
        let ends = buttons(&form, cancel, sizing, window, cx);
        let fields = form.update(cx, |form, cx| form.fields(false, false, sizing, window, cx));
        let theme = cx.theme();
        let (base, small, colors) = (theme.font_sizes.base, theme.font_sizes.sm, &theme.colors);
        let texts = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .named(names::DRAWER_TITLE)
                    .truncate()
                    .text_size(base)
                    .line_height(line(base, window))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title),
            )
            .child(
                div()
                    .truncate()
                    .text_size(small)
                    .line_height(line(small, window))
                    .text_color(colors.foreground_muted)
                    .child(subtitle),
            );
        // It is at the top of the window, so it moves it.
        let header = moves_window(div())
            .flex_none()
            .pt(px(room.insets.top))
            .border_b_1()
            .border_color(colors.border)
            .child(
                div()
                    .p_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(look.flex_none())
                    .child(texts)
                    .child(actions),
            );
        let body = div()
            .id("agent-profile-drawer-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.drawer_scroll)
            .child(div().p_4().pb_8().child(fields));
        let footer = div()
            .flex_none()
            .px_4()
            .py_3()
            .pb(px(12. + room.insets.bottom))
            .flex()
            .justify_end()
            .border_t_1()
            .border_color(colors.border)
            .child(ends);
        let panel = div()
            .flex_none()
            .w(px(DRAWER_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .bg(colors.surface0)
            .border_l_1()
            .border_color(colors.border_accent)
            .child(header)
            .child(body)
            .child(footer);
        Some(panel)
    }

    pub(crate) fn drawer(
        &self,
        room: &Room,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let panel = self.drawer_panel(room, window, cx)?;
        if self.is_docked() {
            return Some(panel.named(names::DRAWER).into_any_element());
        }
        let theme = cx.theme();
        let form = self.editor.as_ref()?.form.clone();
        let leave = cx.listener(move |page, _, window, cx| {
            cx.stop_propagation();
            if !form.read(cx).is_saving() {
                page.close(window, cx);
            }
        });
        let backdrop = div()
            .named(names::DRAWER_BACKDROP)
            .occlude()
            .absolute()
            .size_full()
            .bg(theme.colors.background)
            .opacity(0.5)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(leave);
        // The keyboard does not leave it.
        let (next, previous) = (self.drawer_focus.clone(), self.drawer_focus.clone());
        let panel = panel
            .shadow(vec![theme.shadows.lg.cast()])
            .named(names::DRAWER)
            .occlude()
            .track_focus(&self.drawer_focus)
            .on_action(move |_: &FocusNext, window, cx| focus_beside(&next, false, window, cx))
            .on_action(move |_: &FocusPrevious, window, cx| {
                focus_beside(&previous, true, window, cx);
            });
        let host = div().absolute().inset_0().flex().justify_end();
        Some(host.child(backdrop).child(panel).into_any_element())
    }
}

fn more_entries() -> Vec<Entry<RowAct>> {
    let duplicate = Item::new(names::DRAWER_DUPLICATE, "Duplicate", RowAct::Duplicate);
    let remove = Item::new(names::DRAWER_REMOVE, "Remove", RowAct::Remove);
    vec![
        duplicate.icon_of(Icon::Copy, icon::SM).into(),
        Entry::Separator,
        remove.icon_of(Icon::Trash, icon::SM).destructive().into(),
    ]
}
