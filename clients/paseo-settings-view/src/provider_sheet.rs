//! The settings of one provider as a sheet, for where somebody chooses a model.

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription, Window, div};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::shell::Shell;

use crate::providers::ProvidersPage;

pub(crate) struct ProviderSheet {
    shell: Entity<Shell>,
    id: String,
    label: SharedString,
    page: Entity<ProvidersPage>,
    _changed: Subscription,
}

impl EventEmitter<Done> for ProviderSheet {}

impl ProviderSheet {
    pub(crate) fn new(
        shell: Entity<Shell>,
        id: String,
        page: Entity<ProvidersPage>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            shell,
            id,
            label: page.read(cx).label().into(),
            _changed: cx.observe(&page, |sheet, page, cx| {
                sheet.label = page.read(cx).label().into();
                cx.notify();
            }),
            page,
        }
    }
}

impl Filling for ProviderSheet {
    const COVERS: [f32; 2] = [0.65, 0.92];
    /// A model is added in a sheet of its own.
    const STAYS_BEHIND: bool = true;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn icon(&self) -> Option<Icon> {
        Some(Icon::of_provider(&self.id))
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_compact = self.shell.read(cx).room(window).is_compact;
        self.page.update(cx, |page, _| page.fit(is_compact, sizing));
        div().child(self.page.clone())
    }

    fn has_footer(&self) -> bool {
        false
    }
}
