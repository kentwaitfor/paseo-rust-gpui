//! The settings of one provider as a sheet, for where somebody chooses a model and for the first
//! setup.

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, Pixels, ScrollHandle, SharedString, Subscription, Window, div,
    px,
};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::shell::Shell;

use crate::providers::ProvidersPage;

/// In the setup it covers the setup's own sheet exactly, and looks like a page of it.
pub(crate) struct ProviderSheet<const IN_SETUP: bool> {
    scroll: ScrollHandle,
    shell: Entity<Shell>,
    id: String,
    label: SharedString,
    page: Entity<ProvidersPage>,
    _changed: Subscription,
}

impl<const IN_SETUP: bool> EventEmitter<Done> for ProviderSheet<IN_SETUP> {}

impl<const IN_SETUP: bool> ProviderSheet<IN_SETUP> {
    pub(crate) fn new(
        shell: Entity<Shell>,
        id: String,
        page: Entity<ProvidersPage>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            scroll: ScrollHandle::new(),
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

impl<const IN_SETUP: bool> Filling for ProviderSheet<IN_SETUP> {
    const COVERS: [f32; 2] = if IN_SETUP { [0.92, 0.92] } else { [0.65, 0.92] };
    const WIDTH: Pixels = if IN_SETUP { px(880.) } else { px(520.) };
    const HEIGHT: Option<Pixels> = if IN_SETUP { Some(px(640.)) } else { None };
    const HAS_CLOSE: bool = !IN_SETUP;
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
        let content = div().child(self.page.clone());
        // The sheet leaves the scrolling to a body with a fixed height. It goes up to the edges.
        if !IN_SETUP {
            return content.into_any_element();
        }
        let content = div().flex_none().p_6().child(content);
        let around = div().id("provider-scroll").flex_1().min_h_0().m(px(-24.));
        around
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(content)
            .into_any_element()
    }

    fn scroll(&self) -> Option<ScrollHandle> {
        IN_SETUP.then(|| self.scroll.clone())
    }

    fn has_back(&self) -> bool {
        IN_SETUP
    }

    fn back_label(&self) -> &'static str {
        "Back to providers"
    }

    fn go_back(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(Done);
    }

    fn has_footer(&self) -> bool {
        false
    }
}
