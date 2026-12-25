//! "Manage labels": the list of all labels, and a page to change one or to delete it.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EventEmitter, FocusHandle, Role, SharedString, Subscription, Window,
    div, px,
};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::lines;
use paseo_ui::form::{self, State};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_workspaces::{Access, Catalog, End, Label, LabelChange, LabelName, Managing};

use super::ink;
use super::swatches::{Choose, swatches};
use crate::names;

/// What the user wants. Tell [`ManageLabels::settle`] what came of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManageLabelsEvent {
    Save(LabelChange),
    /// Ask the user first.
    Delete(LabelName),
}

/// What is in the sheet. It stays when the sheet closes.
pub struct ManageLabels {
    managing: Managing,
    catalog: Catalog,
    search: Entity<TextField>,
    name: Entity<TextField>,
    /// Of the page, so that Escape works when what had the focus is gone.
    focus: FocusHandle,
    _heard: [Subscription; 2],
}

impl EventEmitter<Done> for ManageLabels {}
impl EventEmitter<ManageLabelsEvent> for ManageLabels {}

impl ManageLabels {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            let label = "Search labels";
            let mut field = TextField::new(names::MANAGER_SEARCH, label, Kind::Line, window, cx)
                .clear_placeholder();
            field.set_placeholder(label, cx);
            field
        });
        let name = cx.new(|cx| {
            let field = TextField::new(names::MANAGER_NAME, "Name", Kind::Line, window, cx);
            field.clear_placeholder()
        });
        Self {
            managing: Managing::default(),
            catalog: Catalog::default(),
            _heard: [
                cx.subscribe(&search, Self::hear_search),
                cx.subscribe_in(&name, window, Self::hear_name),
            ],
            search,
            name,
            focus: cx.focus_handle(),
        }
    }

    /// Takes over the labels as they are now.
    pub fn follow(&mut self, catalog: Catalog, cx: &mut Context<Self>) {
        self.catalog = catalog;
        self.changed(cx);
    }

    pub fn settle(&mut self, end: End, window: &mut Window, cx: &mut Context<Self>) {
        let was_editing = self.is_editing();
        self.managing.settle(end);
        if was_editing && !self.is_editing() {
            self.leave_page(window, cx);
        }
        self.changed(cx);
    }

    fn hear_search(
        &mut self,
        field: Entity<TextField>,
        event: &TextFieldEvent,
        cx: &mut Context<Self>,
    ) {
        if *event == TextFieldEvent::Changed {
            self.managing.search(field.read(cx).text());
            cx.notify();
        }
    }

    fn hear_name(
        &mut self,
        field: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Changed => self.managing.write_name(field.read(cx).text()),
            TextFieldEvent::Return => {
                // As in the original, where this ends the typing whatever comes of it.
                window.focus(&self.focus, cx);
                self.save(cx);
            }
            TextFieldEvent::Focused | TextFieldEvent::Blurred => {}
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => return,
        }
        cx.notify();
    }

    const fn is_editing(&self) -> bool {
        self.managing.draft().is_some()
    }

    fn is_disabled(&self) -> bool {
        self.managing.is_busy() || !matches!(self.catalog.access, Access::Online { .. })
    }

    fn changed(&self, cx: &mut Context<Self>) {
        let is_disabled = self.is_disabled();
        self.name
            .update(cx, |field, cx| field.set_disabled(is_disabled, cx));
        cx.notify();
    }

    /// If the keyboard was on something of the page, that is gone.
    fn leave_page(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
    }

    fn edit(&mut self, label: &Label, window: &mut Window, cx: &mut Context<Self>) {
        self.managing.edit(label);
        self.name.update(cx, |field, cx| {
            field.set_text(label.name.as_str(), window, cx);
        });
        // As in the original, the field is empty when the user comes back, though the list still has only
        // what was looked for.
        self.search
            .update(cx, |field, cx| field.set_text("", window, cx));
        self.leave_page(window, cx);
        self.changed(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_disabled() {
            return;
        }
        if let Some(change) = self.managing.save(&self.catalog) {
            cx.emit(ManageLabelsEvent::Save(change));
        }
        self.changed(cx);
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if let Some(label) = self.managing.delete(&self.catalog) {
            cx.emit(ManageLabelsEvent::Delete(label));
        }
        self.changed(cx);
    }

    fn list(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let small = lines(window).1;
        let theme = cx.theme();
        let text = |text: &'static str| {
            div()
                .text_size(theme.font_sizes.sm)
                .line_height(small)
                .text_color(theme.colors.foreground_muted)
                .child(text)
        };
        let labels = self.managing.labels(&self.catalog);
        let nothing = labels.is_empty().then(|| text("No labels on this host."));
        let rows = labels.into_iter();
        let rows = rows.map(|label| self.row(label, sizing, window, cx));
        let hint = match self.catalog.access {
            Access::Offline => Some("This host is offline."),
            Access::Unsupported => Some("Update this host to manage labels."),
            Access::Online { .. } => None,
        };
        let has_failed = self.catalog.access == Access::Online { has_failed: true };
        let problem = self.managing.problem();
        let problem = problem.or_else(|| has_failed.then_some("Unable to load labels"));
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(rows)
                    .children(nothing),
            )
            .children(hint.map(text))
            .children(problem.map(|problem| Self::problem(problem, window, cx)))
    }

    fn problem(problem: &str, window: &Window, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        div()
            .named(names::MANAGER_PROBLEM)
            .role(Role::Label)
            .aria_label(problem.to_owned())
            .text_size(theme.font_sizes.sm)
            .line_height(lines(window).1)
            .text_color(theme.colors.destructive)
            .child(problem.to_owned())
    }

    fn row(
        &self,
        label: &Label,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let text = label.name.as_str().to_owned();
        let row = names::managed_label(&label.name);
        let group = SharedString::from(row.as_str().to_owned());
        let shows_all = sizing == Sizing::Touch || Pointer::of(cx).is_finger();
        // A finger can also press beside it, as far as the next one begins.
        let (above, beside) = match sizing {
            Sizing::Touch => (px(11.), px(15.)),
            Sizing::Pointer => (px(0.), px(0.)),
        };
        let name = names::edit_label(&label.name);
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(format!("Edit {text}"))
            .flex_none()
            .py(above)
            .my(-above)
            .px(beside)
            .mx(-beside)
            .when(!shows_all, |button| {
                button
                    .opacity(0.)
                    .group_hover(group.clone(), |button| button.opacity(1.))
            })
            .active(|button| button.opacity(0.6))
            .child(
                Icon::Pencil
                    .draw(px(14.), Sizing::Pointer)
                    .text_color(theme.colors.foreground_muted),
            );
        let own = label.clone();
        let button = Control::new(name, button, Ring::Around(px(0.)))
            .inert(self.is_disabled())
            .on_click(Box::new(cx.listener(move |sheet, _, window, cx| {
                sheet.edit(&own, window, cx);
            })));
        div()
            .named(row)
            .group(group)
            .min_h(px(32.))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_none()
                    .size(px(10.))
                    .rounded(radius::FULL)
                    .bg(ink(label.color, theme)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme.font_sizes.sm)
                    .line_height(lines(window).1)
                    .text_color(theme.colors.foreground)
                    .child(text),
            )
            .child(button)
    }

    fn page(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let draft = self.managing.draft()?;
        self.managing.edited(&self.catalog)?;
        let is_disabled = self.is_disabled();
        let part = |label: &'static str| {
            let theme = cx.theme();
            let label = div()
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.foreground_muted)
                .child(label);
            div().flex().flex_col().gap_2().child(label)
        };
        let state = State::disabled(is_disabled);
        let name = names::MANAGER_NAME_FIELD;
        let name = form::field(name, &self.name, state, sizing, window, cx);
        let sheet = cx.weak_entity();
        let choose: Choose = Rc::new(move |color, _, cx| {
            // It is there, because somebody pressed something in it.
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.managing.choose_color(color);
                cx.notify();
            });
        });
        let colors = swatches(
            names::MANAGER_COLORS,
            draft.color,
            is_disabled,
            &choose,
            sizing,
            cx.theme(),
        );
        let problem = self.managing.problem();
        let page = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(part("Name").child(name))
            .child(part("Color").child(colors))
            .children(problem.map(|problem| Self::problem(problem, window, cx)));
        Some(page)
    }
}

impl Filling for ManageLabels {
    fn title(&self) -> SharedString {
        match self.is_editing() {
            true => "Edit label".into(),
            false => "Manage labels".into(),
        }
    }

    fn back(&self, cx: &Context<Self>) -> Option<Press> {
        self.is_editing().then(|| -> Press {
            Box::new(cx.listener(|sheet, _, window, cx| {
                sheet.managing.go_back();
                if !sheet.is_editing() {
                    window.focus(&sheet.focus, cx);
                }
                sheet.changed(cx);
            }))
        })
    }

    fn search(&self) -> Option<Entity<TextField>> {
        (!self.is_editing()).then(|| self.search.clone())
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let page = self.page(sizing, window, cx);
        let page = page.unwrap_or_else(|| self.list(sizing, window, cx));
        page.track_focus(&self.focus)
    }

    fn has_footer(&self) -> bool {
        self.is_editing()
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_disabled = self.is_disabled();
        let has_change = self.managing.change(&self.catalog).is_some();
        let delete = TextButton::new(names::MANAGER_DELETE, "Delete", Look::Outline)
            .disabled(is_disabled)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|sheet, _, _, cx| sheet.delete(cx))));
        let save = TextButton::new(names::MANAGER_SAVE, "Save", Look::Second)
            .disabled(is_disabled || !has_change)
            .running(self.managing.is_busy())
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|sheet, _, _, cx| sheet.save(cx))));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(delete)
            .child(save.min_w(px(112.)))
    }

    fn closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.managing.close();
        self.search
            .update(cx, |field, cx| field.set_text("", window, cx));
        self.changed(cx);
    }
}
