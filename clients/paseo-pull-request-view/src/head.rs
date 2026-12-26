//! What the pull request is: its title, its state and where it is.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, FontWeight, HighlightStyle, MouseButton, Role, StyledText, div, px,
};
use paseo_pull_request::{PullRequest, RequestState};
use paseo_ui::button::Place;
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::Named;
use paseo_ui::theme::{icon, radius};
use paseo_ui::toolbar::{End, toolbar};

use crate::names;
use crate::panel::{Panel, PanelEvent};
use crate::parts::Look;

const HEADER: &str = "pr-pane-header";

impl Panel {
    pub(crate) fn draw_toolbar(
        &self,
        request: &PullRequest,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = look.theme;
        let bright = theme.colors.foreground;
        let name = names::VIEW;
        let view = div()
            .group(name.as_str().to_owned())
            .named(name.clone())
            .role(Role::Button)
            .aria_label("View")
            .h_6()
            .px(px(5.))
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .rounded(radius::BASE)
            .active(|button| button.opacity(0.85))
            .child(
                look.muted_icon(Icon::ExternalLink, icon::XS)
                    .group_hover(name.as_str().to_owned(), move |icon| {
                        icon.text_color(bright)
                    }),
            )
            .child(
                look.small("View")
                    // Without an ID, GPUI does not color its letters under a mouse.
                    .id("label")
                    .font_weight(FontWeight::MEDIUM)
                    .group_hover(name.as_str().to_owned(), move |text| {
                        text.text_color(bright)
                    }),
            );
        let view = Control::new(name, view, Ring::Around(radius::BASE));
        let refresh = self
            .told
            .refreshes
            .map(|is_refreshing| self.draw_refresh(is_refreshing, request, look, cx));
        toolbar(names::TOOLBAR, End::Icon, look.sizing, theme)
            .px_3()
            .justify_between()
            .child(view.on_click(self.opens(&request.url, cx)))
            .children(refresh)
            .into_any_element()
    }

    fn draw_refresh(
        &self,
        is_refreshing: bool,
        request: &PullRequest,
        look: &Look,
        cx: &Context<Self>,
    ) -> Control {
        let colors = &look.theme.colors;
        let highlight = colors.interaction_highlight;
        let glyph = Place::Block.glyph(look.sizing);
        let (label, inside) = if is_refreshing {
            let ring = spinner_of(names::REFRESHING, glyph, colors.foreground_muted);
            ("Refreshing".into(), ring.into_any_element())
        } else {
            // It has no more room than this, also where such icons are larger.
            let icon = look.muted_icon(Icon::RotateCw, glyph.min(icon::MD));
            let label = format!("Refresh git and {} state", request.forge.name());
            (label, icon.into_any_element())
        };
        let button = div()
            .named(names::REFRESH)
            .role(Role::Button)
            .aria_label(label)
            .size(Place::Block.size(look.sizing))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .hover(move |button| button.bg(highlight))
            .active(move |button| button.bg(highlight))
            .child(inside);
        Control::new(names::REFRESH, button, Ring::Inside(radius::MD))
            .inert(is_refreshing)
            .on_click(Box::new(cx.listener(|_, _, _, cx| {
                cx.emit(PanelEvent::Refresh);
            })))
    }

    pub(crate) fn draw_header(
        &self,
        request: &PullRequest,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = look.theme;
        let (muted, signals) = (theme.colors.foreground_muted, &theme.colors.signals);
        let (icon, color) = match request.state {
            RequestState::Open => (Icon::GitPullRequest, signals.status_success),
            RequestState::Draft => (Icon::GitPullRequestDraft, muted),
            RequestState::Merged => (Icon::GitMerge, signals.status_merged),
            RequestState::Closed => (Icon::GitPullRequestClosed, signals.status_danger),
        };
        let title = format!("{} {}", request.title, request.sign());
        let number = HighlightStyle::color(muted.into());
        let text = StyledText::new(title.clone())
            .with_highlights([(request.title.len()..title.len(), number)]);
        let approvals = request.approvals.map(|approvals| {
            let color = match approvals.are_enough() {
                true => signals.status_success,
                false => muted,
            };
            div()
                .named(names::APPROVALS)
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .child(look.icon(Icon::CircleCheck, px(11.), color))
                .child(look.small(approvals.label()))
        });
        let state = request.state.label();
        let meta = div()
            .flex()
            .items_center()
            .gap_1()
            .min_h_4()
            .child(look.icon(icon, icon::SM, color))
            .child(
                look.small(state)
                    .flex_none()
                    .text_color(color)
                    .named(names::STATE)
                    .role(Role::Label)
                    .aria_label(state),
            )
            .children(approvals)
            .children(request.place().map(|place| look.small(place).ml_1()))
            .child(
                look.muted_icon(Icon::ExternalLink, icon::XS)
                    .ml_1()
                    .opacity(0.)
                    .group_hover(HEADER, |icon| icon.opacity(1.)),
            );
        let header = div()
            .group(HEADER)
            .named(names::TITLE)
            .role(Role::Button)
            .aria_label(title)
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .text_size(theme.font_sizes.base)
                    .line_height(px(22.))
                    .text_color(theme.colors.foreground)
                    .child(text),
            )
            .child(meta);
        Control::new(names::TITLE, header, Ring::Missing)
            .on_click(self.opens(&request.url, cx))
            .into_any_element()
    }
}
