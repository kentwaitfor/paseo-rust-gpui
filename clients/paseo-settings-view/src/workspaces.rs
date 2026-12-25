//! What a host does with its workspaces: when it archives them, and how it writes the names and
//! texts for them.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, SharedString, Task, WeakEntity, Window, div, px};
use paseo_client::providers::Catalog;
use paseo_composer::controls::model_name;
use paseo_composer::models::Offer;
use paseo_composer_view::{ModelPicked, ModelPicker};
use paseo_settings::host::{Change, HostSettings, Metadata, OwnModel};
use paseo_ui::card::{
    Beside, Density, Detail, Room, detail_row, round, row, rows, section, section_with,
};
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::segments::{Segment, close_segments};
use paseo_ui::shell::Shell;
use paseo_ui::switch::switch;
use paseo_ui::theme::ActiveTheme;

use crate::heading::link;
use crate::instructions_sheet::{ABOUT, InstructionsSheet};
use crate::names;
use crate::tools::{HostStore, unavailable};

const DOCS: &str = "https://paseo.sh/docs/metadata-generation";

/// Who chooses the model that writes the names and texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Automatic,
    Manual,
}

pub(crate) struct WorkspacesPage {
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn HostStore>>,
    archives_merged: bool,
    /// None until the daemon told its settings.
    metadata: Option<Metadata>,
    /// What was pressed, until the daemon tells of another model.
    wanted: Option<Mode>,
    saving: Option<Task<()>>,
    /// None until the daemon told them.
    providers: Option<Catalog>,
    models: Entity<ModelPicker>,
    is_online: bool,
    sizing: Sizing,
}

impl WorkspacesPage {
    pub(crate) fn new(shell: &Entity<Shell>, cx: &mut Context<Self>) -> Self {
        let models = cx.new(ModelPicker::new);
        cx.observe(&models, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&models, Self::hear_model).detach();
        Self {
            shell: shell.downgrade(),
            store: None,
            archives_merged: false,
            metadata: None,
            wanted: None,
            saving: None,
            providers: None,
            models,
            is_online: false,
            sizing: Sizing::Pointer,
        }
    }

    /// For another host.
    pub(crate) fn set_store(&mut self, store: Option<Rc<dyn HostStore>>, cx: &mut Context<Self>) {
        self.store = store;
        self.archives_merged = false;
        self.metadata = None;
        self.wanted = None;
        self.saving = None;
        self.providers = None;
        self.show_models(cx);
    }

    pub(crate) fn set_settings(&mut self, settings: &HostSettings, cx: &mut Context<Self>) {
        self.archives_merged = settings.archives_merged;
        let before = self.model().cloned();
        self.metadata.clone_from(&settings.metadata);
        if self.model() != before.as_ref() {
            self.wanted = None;
        }
        self.show_models(cx);
    }

    pub(crate) fn set_providers(&mut self, providers: Catalog, cx: &mut Context<Self>) {
        self.providers = Some(providers);
        self.show_models(cx);
    }

    fn model(&self) -> Option<&OwnModel> {
        self.metadata.as_ref()?.model.as_ref()
    }

    fn mode(&self) -> Mode {
        self.wanted.unwrap_or(match self.model() {
            Some(_) => Mode::Manual,
            None => Mode::Automatic,
        })
    }

    fn show_models(&self, cx: &mut Context<Self>) {
        let own = self.model();
        let provider = own.map_or("", |own| &own.provider);
        let model = own.map(|own| &*own.model);
        let offer = Offer::all(self.providers.as_deref(), provider, model);
        self.models.update(cx, |models, cx| models.show(offer, cx));
        cx.notify();
    }

    fn hear_model(&mut self, _: Entity<ModelPicker>, event: &ModelPicked, cx: &mut Context<Self>) {
        match event {
            ModelPicked::Model { provider, model } => {
                let (provider, model) = (provider.clone(), model.clone());
                self.save(Some(OwnModel { provider, model }), cx);
            }
            ModelPicked::Retry(provider) => {
                let Some(store) = &self.store else { return };
                let looked = store.look_again(provider, cx);
                let models = self.models.downgrade();
                cx.spawn(async move |_, cx| {
                    // What was found comes with the providers.
                    let _ = looked.await;
                    let _ = models.update(cx, ModelPicker::retried);
                })
                .detach();
            }
        }
    }

    fn save(&mut self, model: Option<OwnModel>, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        self.wanted = Some(match model {
            Some(_) => Mode::Manual,
            None => Mode::Automatic,
        });
        let saved = store.change(Change::MetadataModel(model), cx);
        self.saving = Some(cx.spawn(async move |page, cx| {
            let saved = saved.await;
            let _ = page.update(cx, |page, cx| {
                // As with the switch above, Paseo's desktop app doesn't say why.
                if saved.is_err() {
                    page.wanted = None;
                }
                if let Some(done) = page.saving.take() {
                    done.detach();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn set_online(&mut self, is_online: bool, cx: &mut Context<Self>) {
        self.is_online = is_online;
        cx.notify();
    }

    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    fn archive(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const TITLE: &str = "Archive merged PR workspaces";
        const HINT: &str =
            "Automatically archive clean Paseo workspaces after their pull request is merged";
        let is_on = self.archives_merged;
        let turn = cx.listener(move |this, _, _, cx| {
            // Where Paseo runs in a browser, as its desktop app does, a failure is not to see.
            if let Some(store) = &this.store {
                store.change(Change::ArchiveMerged(!is_on), cx).detach();
            }
        });
        let turn = Some(Box::new(turn) as _);
        let name = names::ARCHIVE_MERGED;
        let control = switch(name, TITLE, is_on, turn, self.sizing, window, cx);
        let control = (control.into_any_element(), Room::Own);
        let texts = (TITLE.into(), Some(HINT.into()));
        let theme = cx.theme();
        let row = row(texts, control, self.sizing, theme, window);
        let card = rows([row], theme).named(names::ARCHIVE_MERGED_CARD);
        section("Workspaces", card, theme, window)
    }

    fn edit(&self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.metadata.as_ref();
        let now = now.and_then(|metadata| metadata.instructions.clone());
        let (Some(store), Some(now)) = (self.store.clone(), now) else {
            return;
        };
        let sheet = cx.new(|cx| InstructionsSheet::new(now, store, window, cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::INSTRUCTIONS_SHEET, sheet, window, cx);
        });
    }

    fn instructions(&self, now: &str, window: &Window, cx: &Context<Self>) -> AnyElement {
        let detail = Detail {
            label: "Instructions".into(),
            hint: Some(ABOUT.into()),
            summary: (!now.is_empty()).then(|| in_one_line(now).into()),
            ..Detail::default()
        };
        let open = cx.listener(|this, _, window, cx| this.edit(window, cx));
        let (name, density) = (names::INSTRUCTIONS_ROW, Density::Page(self.sizing));
        let open = Some(Box::new(open) as _);
        let row = detail_row(name, detail, open, density, cx.theme(), window);
        round(row, (false, true)).into_any_element()
    }

    fn modes(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let chosen = self.mode();
        let choices = [
            (Mode::Automatic, "Automatic", "automatic"),
            (Mode::Manual, "Manual", "preferred"),
        ];
        let choices = choices.map(|(mode, label, id)| Segment {
            name: names::metadata_mode(id),
            label: label.into(),
            icon: None,
            is_selected: mode == chosen,
            why_not: None,
            tooltip: None,
            is_disabled: false,
            on_choose: Box::new(cx.listener(move |this, _, _, cx| match mode {
                Mode::Automatic => this.save(None, cx),
                // It is saved with a model.
                Mode::Manual => {
                    this.wanted = Some(mode);
                    cx.notify();
                }
            })),
        });
        let hint = match chosen {
            Mode::Automatic => "Paseo picks a fast available model",
            Mode::Manual => "Choose the model Paseo uses",
        };
        let modes = close_segments(names::METADATA_MODE, choices, self.sizing, window, cx);
        let texts = ("Model selection".into(), Some(hint.into()));
        let control = (modes.into_any_element(), Room::Own);
        row(texts, control, self.sizing, cx.theme(), window).into_any_element()
    }

    fn model_row(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        const HINT: &str = "Only this model is used. If it fails, Paseo does not try another model";
        let own = self.model();
        let providers = self.providers.as_deref();
        let mut entries = providers.into_iter().flatten();
        let entry = own.and_then(|own| entries.find(|entry| entry.provider == own.provider));
        let model = own.map(|own| &*own.model);
        let text: SharedString = model_name(entry, model, providers.is_none()).into();
        let button = ModelPicker::button(&self.models, text, self.saving.is_some(), window, cx);
        let control = (button.into_any_element(), Room::Own);
        let texts = ("Model".into(), Some(HINT.into()));
        row(texts, control, self.sizing, cx.theme(), window).into_any_element()
    }

    fn metadata(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(metadata) = &self.metadata else {
            let color = cx.theme().colors.foreground_muted;
            let wait = spinner(names::METADATA_LOADING, SpinnerSize::Large, color);
            let around = div().min_h(px(180.)).flex().items_center().justify_center();
            return Some(around.child(wait).into_any_element());
        };
        let mut parts = vec![self.modes(window, cx)];
        if self.mode() == Mode::Manual {
            parts.push(self.model_row(window, cx));
        }
        if let Some(now) = &metadata.instructions {
            parts.push(self.instructions(now, window, cx));
        }
        let rows = rows(parts, cx.theme());
        let docs = link(names::METADATA_DOCS, "Docs", DOCS, None, window, cx);
        let beside = Beside {
            icon: None,
            info: Some((
                names::info_of(&names::METADATA),
                "Choose the model and instructions Paseo uses for workspace titles, branch names, \
                commit messages, and pull request drafts",
            )),
            end: Some(docs),
        };
        let title = "Metadata generation";
        let section = section_with(title, beside, rows, cx.theme(), window);
        Some(section.named(names::METADATA).into_any_element())
    }
}

/// Every space between two words becomes a single one.
fn in_one_line(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();
    words.join(" ")
}

impl Render for WorkspacesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_col();
        if !self.is_online {
            let text = "Connect to this host to manage workspaces";
            return page.child(unavailable(text, window, cx));
        }
        page.child(self.archive(window, cx))
            .children(self.metadata(window, cx))
    }
}
