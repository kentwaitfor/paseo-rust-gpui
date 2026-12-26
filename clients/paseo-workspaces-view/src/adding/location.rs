//! The folder that a new project goes into.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, Role, SharedString, Subscription, Task, Window, div, px};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::picker::{Choice, Finds, Opens, Picker, PickerEvent, Searched};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::adding::{Page, Search, locations, short};

use super::host::known;
use super::{AddProject, AddProjectEvent, Asks};
use crate::names;

pub(super) struct Location {
    picker: Entity<Picker<String>>,
    typed: String,
    pub(super) search: Search<String>,
    pause: Task<()>,
    _heard: [Subscription; 3],
}

impl Location {
    pub(super) fn new(cx: &mut Context<AddProject>) -> Self {
        let picker = cx.new(|cx| {
            Picker::new(names::ADDING_LOCATIONS, "Location", Opens::Below, cx)
                .search("Search folders or enter a path", Finds::Elsewhere)
        });
        Self {
            _heard: [
                cx.observe(&picker, |_, _, cx| cx.notify()),
                cx.subscribe(&picker, AddProject::hear_location),
                cx.subscribe(&picker, AddProject::search_location),
            ],
            picker,
            typed: String::new(),
            search: Search::default(),
            pause: Task::ready(()),
        }
    }

    pub(super) fn is_open(&self, cx: &Context<AddProject>) -> bool {
        self.picker.read(cx).is_open()
    }

    /// False if it was not open.
    pub(super) fn close(&self, window: &mut Window, cx: &mut Context<AddProject>) -> bool {
        let is_open = self.is_open(cx);
        if is_open {
            self.picker
                .update(cx, |picker, cx| picker.close(window, cx));
        }
        is_open
    }
}

impl AddProject {
    fn hear_location(
        &mut self,
        _: Entity<Picker<String>>,
        event: &PickerEvent<String>,
        cx: &mut Context<Self>,
    ) {
        match event {
            PickerEvent::Picked(path) => self.adding.set_location(path),
            PickerEvent::Closed => {
                self.location.typed.clear();
                self.location.search.pause("");
                self.location.pause = Task::ready(());
            }
            PickerEvent::Opened => {}
        }
        self.show_locations(cx);
    }

    fn search_location(
        &mut self,
        _: Entity<Picker<String>>,
        Searched(text): &Searched,
        cx: &mut Context<Self>,
    ) {
        self.location.typed.clone_from(text);
        let wait = cx.background_executor().timer(Search::<String>::PAUSE);
        self.location.pause = cx.spawn(async move |sheet, cx| {
            wait.await;
            // The sheet may be gone by then.
            let _ = sheet.update(cx, |sheet, cx| {
                let location = &mut sheet.location;
                location.search.pause(&location.typed);
                sheet.show_locations(cx);
            });
        });
        self.show_locations(cx);
    }

    /// Asks for what was typed, and shows what there is.
    fn show_locations(&mut self, cx: &mut Context<Self>) {
        let Some((chosen, _)) = self.page().location else {
            return;
        };
        let online = self.adding.target().filter(|target| target.is_online);
        let host = online.map(|target| target.id.clone());
        let is_typing = !self.location.typed.trim().is_empty();
        let host = host.filter(|_| is_typing && self.location.is_open(cx));
        if let Some(host) = &host
            && let Some(question) = self.location.search.ask(host)
        {
            cx.emit(AddProjectEvent::FindFolders(Asks::Location, question));
        }
        let Location { search, typed, .. } = &self.location;
        let findings = host.map(|host| search.findings(&host, typed, "Unable to search folders"));
        let (found, is_pending, problem) = findings.map_or((&[][..], false, None), |findings| {
            (findings.found, findings.is_pending, findings.problem)
        });
        let projects = known(&self.homes, self.adding.target()).projects;
        let folders = locations(&chosen, projects, found, typed);
        let waits = is_pending && !folders.first().is_some_and(|folder| folder.is_typed);
        let nothing: SharedString = match problem {
            Some(problem) => problem.to_owned().into(),
            None if is_pending => "Searching...".into(),
            None => "No matching folders".into(),
        };
        let choices = folders.into_iter().map(|folder| {
            let label = short(&folder.path);
            let choice = Choice::new(folder.path, label).muted_icon(Icon::Folder);
            match folder.is_typed {
                true => choice.description("Use this folder"),
                false => choice,
            }
        });
        let choices = choices.collect();
        self.location.picker.update(cx, |picker, cx| {
            picker.set_nothing_found(nothing, cx);
            picker.set_searching(waits, cx);
            picker.show(choices, Some(chosen), cx);
        });
        cx.notify();
    }

    /// Nobody can choose one while it can't be changed.
    pub(super) fn follow_location(
        &mut self,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_shown = page.location.is_some() && page.unavailable.is_none();
        if !is_shown || self.adding.is_running() {
            self.location.close(window, cx);
        }
        self.show_locations(cx);
    }

    pub(super) fn draw_location(
        &self,
        page: &Page,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (_, goal) = page.location.as_ref()?;
        let theme = cx.theme();
        let colors = &theme.colors;
        let (line, small_line) = lines(window);
        let is_disabled = self.adding.is_running() || page.unavailable.is_some();
        let over = colors.surface2;
        let label = div()
            .text_size(theme.font_sizes.sm)
            .line_height(small_line)
            .text_color(colors.foreground_muted)
            .child("Location");
        let slot = |icon: Icon| -> Div {
            let icon = icon.draw(icon::MD, sizing);
            let slot = div().flex_none().size(icon::MD);
            let slot = slot.flex().items_center().justify_center();
            slot.child(icon.text_color(colors.foreground_muted))
        };
        let value = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(slot(Icon::HardDrive))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(theme.font_sizes.base)
                    .line_height(line)
                    .text_color(colors.foreground)
                    .child(short(goal)),
            );
        let chevron = Icon::ChevronDown.draw(icon::SM, sizing).flex_none();
        let button = div()
            .named(names::ADDING_LOCATION)
            .role(Role::Button)
            .aria_label("Project location")
            .flex_none()
            .h(px(56.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::XL)
            .bg(colors.surface1)
            .when(is_disabled, |button| button.opacity(0.6))
            .when(!is_disabled, |button| {
                button
                    .hover(move |style| style.bg(over))
                    .active(move |style| style.bg(over))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(label)
                    .child(value),
            )
            // Its ink is high in its box.
            .child(
                chevron
                    .relative()
                    .top(px(1.))
                    .text_color(colors.foreground_extra_muted),
            );
        let picker = self.location.picker.clone();
        let own = picker.clone();
        let button = Control::new(names::ADDING_LOCATION, button, Ring::Around(radius::XL))
            .inert(is_disabled)
            .on_click(Box::new(move |_, window, cx| {
                own.update(cx, |picker, cx| picker.toggle(window, cx));
            }));
        Some(button.child(picker))
    }
}
