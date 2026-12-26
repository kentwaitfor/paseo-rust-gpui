//! The sheet that changes the name of a project and its icon, and saves both at once.

use std::path::Path;

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, FontWeight, PathPromptOptions, Pixels, SharedString,
    Subscription, Window, div, px,
};
use paseo_settings::project_icon::{IconDraft, NewIcon, Picked};
use paseo_ui::card::line;
use paseo_ui::content::Picture;
use paseo_ui::form::{State, field, hint, labeled};
use paseo_ui::layout::Sizing;
use paseo_ui::names::Name;
use paseo_ui::project_tile::{ProjectTile, project_tile};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::projects::{Project, initial_or_mark};

/// What the user wants to be different.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Save {
    /// The new name, or none of its own.
    pub(crate) name: Option<Option<SharedString>>,
    pub(crate) icon: Option<NewIcon>,
}

/// What could not be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Name,
    Icon,
}

pub(crate) struct ProjectEdit {
    project: Project,
    /// The host that it is on.
    host: SharedString,
    name: Entity<TextField>,
    /// `None` if the daemon only shows what it finds by itself.
    icon: Option<IconField>,
    is_saving: bool,
    problem: Option<(Part, SharedString)>,
    _heard: Subscription,
}

struct IconField {
    draft: IconDraft,
    /// How the file looks that was chosen.
    picture: Picture,
    address: Entity<TextField>,
    _heard: Subscription,
}

impl EventEmitter<Done> for ProjectEdit {}
impl EventEmitter<Save> for ProjectEdit {}

impl IconField {
    fn new(has_own: bool, window: &mut Window, cx: &mut Context<ProjectEdit>) -> Self {
        let address = cx.new(|cx| {
            let name = names::PROJECT_ICON_ADDRESS;
            let label = "Image or website URL";
            let field = TextField::new(name, label, Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(label, cx);
            field
        });
        let heard = cx.subscribe_in(&address, window, |this, field, event, window, cx| {
            if *event == TextFieldEvent::Changed
                && let Some(icon) = &mut this.icon
            {
                icon.draft.set_address(field.read(cx).text());
            }
            this.hear(event, window, cx);
        });
        Self {
            draft: IconDraft::new(has_own),
            picture: Picture::Pending,
            address,
            _heard: heard,
        }
    }
}

impl ProjectEdit {
    /// `has_icons` tells whether the daemon takes icons for its projects.
    pub(crate) fn new(
        project: &Project,
        host: SharedString,
        has_icons: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| {
            let name = names::PROJECT_NAME;
            let field = TextField::new(name, "Project name", Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(project.name.clone(), cx);
            field.set_text(project.own_name.as_deref().unwrap_or_default(), window, cx);
            field
        });
        let heard = cx.subscribe_in(&name, window, |this, _, event, window, cx| {
            this.hear(event, window, cx);
        });
        Self {
            project: project.clone(),
            host,
            name,
            icon: has_icons.then(|| IconField::new(project.has_own_icon, window, cx)),
            is_saving: false,
            problem: None,
            _heard: heard,
        }
    }

    fn hear(&mut self, event: &TextFieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TextFieldEvent::Changed => {
                self.problem = None;
                cx.notify();
            }
            TextFieldEvent::Return => window.blur(cx),
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        }
    }

    /// None if all is as before.
    fn wanted(&self, cx: &Context<Self>) -> Option<Save> {
        let text = self.name.read(cx).text().trim();
        let name = (!text.is_empty()).then(|| SharedString::from(text.to_owned()));
        let wanted = Save {
            name: (name != self.project.own_name).then_some(name),
            icon: self.icon.as_ref().and_then(|icon| icon.draft.wanted()),
        };
        (wanted.name.is_some() || wanted.icon.is_some()).then_some(wanted)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(wanted) = self.wanted(cx).filter(|_| !self.is_saving) {
            self.is_saving = true;
            cx.emit(wanted);
            cx.notify();
        }
    }

    pub(crate) fn hear_saved(
        &mut self,
        result: Result<(), (Part, String)>,
        cx: &mut Context<Self>,
    ) {
        self.is_saving = false;
        match result {
            Ok(()) => cx.emit(Done),
            Err((part, why)) => self.problem = Some((part, why.into())),
        }
        cx.notify();
    }

    fn choose_picture(window: &Window, cx: &Context<Self>) {
        // As in Paseo, one can choose several files, and the first one counts.
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx.background_spawn(async move { read(&path) });
            // Paseo says nothing about a file that can't be read either.
            let Ok(picked) = read.await else { return };
            let _ = this.update(cx, |this, cx| this.pick(picked, cx));
        })
        .detach();
    }

    /// Shows this file as the icon.
    pub(crate) fn pick(&mut self, picked: Picked, cx: &mut Context<Self>) {
        let Some(icon) = &mut self.icon else { return };
        let (bytes, renderer) = (picked.bytes.clone(), cx.svg_renderer());
        icon.draft.pick(picked);
        icon.picture = Picture::Pending;
        self.problem = None;
        cx.notify();
        let own = bytes.clone();
        let picture = cx.background_spawn(async move { Picture::read(bytes.to_vec(), &renderer) });
        cx.spawn(async move |this, cx| {
            let picture = picture.await;
            let _ = this.update(cx, |this, cx| {
                let icon = this.icon.as_mut();
                let icon = icon.filter(|icon| {
                    let picked = icon.draft.last_picked();
                    picked.is_some_and(|picked| picked.bytes == own)
                });
                if let Some(icon) = icon {
                    icon.picture = picture;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn use_automatic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(icon) = &mut self.icon else { return };
        icon.draft.use_automatic();
        icon.address
            .update(cx, |field, cx| field.set_text("", window, cx));
        self.problem = None;
        cx.notify();
    }

    fn tile(&self, icon: &IconField, window: &Window, cx: &Context<Self>) -> ProjectTile {
        const SIZE: Pixels = px(40.);
        let project = &self.project;
        let size = cx.theme().font_sizes.base;
        let tile = project_tile(&project.key, initial_or_mark(&project.name), SIZE)
            .text_size(size)
            .line_height(line(size, window))
            .font_weight(FontWeight::MEDIUM);
        if icon.draft.shows_current() {
            tile.on(&self.host, &project.id)
        } else {
            let picked = icon.draft.picked();
            tile.showing(picked.map(|_| icon.picture.clone()))
        }
    }

    fn icon_field(
        &self,
        icon: &IconField,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let choose = names::CHOOSE_PROJECT_ICON;
        let choose = TextButton::new(choose, "Choose image", Look::Outlined)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, window, cx| {
                Self::choose_picture(window, cx);
            })));
        let automatic = icon.draft.can_use_automatic().then(|| {
            TextButton::new(names::AUTOMATIC_PROJECT_ICON, "Use automatic", Look::Bare)
                .disabled(self.is_saving)
                .draw(sizing, window, cx)
                .on_click(Box::new(cx.listener(|this, _, window, cx| {
                    this.use_automatic(window, cx);
                })))
        });
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(self.tile(icon, window, cx))
            .child(choose)
            .children(automatic);
        let around = names::container(&names::PROJECT_ICON_ADDRESS);
        let state = State::disabled(self.is_saving);
        let address = field(around, &icon.address, state, sizing, window, cx);
        let own = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(buttons)
            .child(address);

        let problem = self.problem_of(Part::Icon, &names::PROJECT_ICON);
        let picked = icon.draft.picked().filter(|_| problem.is_none());
        let picked = picked.map(|picked| {
            let name = names::field_hint(&names::PROJECT_ICON);
            hint(name, picked.name.clone(), cx)
        });
        labeled("Icon", own, problem, window, cx).children(picked)
    }

    fn problem_of(&self, part: Part, name: &Name) -> Option<(Name, SharedString)> {
        let (of, why) = self.problem.as_ref()?;
        (*of == part).then(|| (names::field_problem(name), why.clone()))
    }
}

fn read(path: &Path) -> std::io::Result<Picked> {
    let name = path.file_name().unwrap_or(path.as_os_str());
    Ok(Picked {
        name: name.to_string_lossy().into_owned(),
        bytes: std::fs::read(path)?.into(),
    })
}

impl Filling for ProjectEdit {
    const WIDTH: Pixels = px(440.);

    fn title(&self) -> SharedString {
        "Edit project".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let problem = self.problem_of(Part::Name, &names::PROJECT_NAME);
        let state = match (&problem, self.is_saving) {
            (_, true) => State::Disabled,
            (Some(_), false) => State::Wrong,
            (None, false) => State::Usual,
        };
        let around = names::container(&names::PROJECT_NAME);
        let name = field(around, &self.name, state, sizing, window, cx);
        let name = labeled("Name", name, problem, window, cx);
        let icon = self.icon.as_ref();
        let icon = icon.map(|icon| self.icon_field(icon, sizing, window, cx));
        div().flex().flex_col().gap_4().child(name).children(icon)
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const LEAST: Pixels = px(112.);
        let cancel = TextButton::new(names::CANCEL_PROJECT, "Cancel", Look::Second)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let save = TextButton::new(names::SAVE_PROJECT_NAME, "Save changes", Look::Main)
            .disabled(self.wanted(cx).is_none())
            .running(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))));
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(cancel.min_w(LEAST))
            .child(save.min_w(LEAST))
    }

    fn may_close(&self) -> bool {
        !self.is_saving
    }
}
