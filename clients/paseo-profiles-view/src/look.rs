//! The icon and the color of a profile, and the box in which the user picks them.

use gpui::prelude::*;
use gpui::{AnyElement, Context, MouseButton, Pixels, Role, WeakEntity, Window, div, px, relative};
use paseo_composer::profiles::{Form, Glyph, Hue, Look};
use paseo_composer_view::{color_of, draw_look};
use paseo_ui::control::{Control, Ring};
use paseo_ui::form::framed_button;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Sizing, Viewport};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::form::ProfileForm;
use crate::names;

const CELL: Pixels = px(40.);
const COLOR_CELL: Pixels = px(32.);
const SWATCH: Pixels = px(20.);
/// Five icons in a row, without the border around the box.
const WIDTH: Pixels = px(240.);

/// Where the button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shape {
    /// Before a field.
    Field,
    /// At the top of the drawer.
    Hero,
}

const fn label(hue: Option<Hue>) -> &'static str {
    match hue {
        None => "Default",
        Some(Hue::Violet) => "Violet",
        Some(Hue::Sky) => "Sky",
        Some(Hue::Emerald) => "Emerald",
        Some(Hue::Orange) => "Orange",
        Some(Hue::Pink) => "Pink",
        Some(Hue::Indigo) => "Indigo",
        Some(Hue::Teal) => "Teal",
        Some(Hue::Red) => "Red",
        Some(Hue::Amber) => "Amber",
        Some(Hue::Blue) => "Blue",
    }
}

pub(crate) fn button(
    form: &ProfileForm,
    shape: Shape,
    is_open: bool,
    sizing: Sizing,
    cx: &Context<ProfileForm>,
) -> Control {
    let theme = cx.theme();
    let colors = &theme.colors;
    let look = form.look();
    let spoken = format!("Icon ({})", label(look.hue));
    let is_disabled = form.is_saving();
    let frame = framed_button(names::LOOK, spoken, is_open, is_disabled, sizing, cx);
    let glyph = |size| draw_look(look, form.provider(), size, theme);
    let arrow = Icon::ChevronDown.draw(icon::XS, sizing);
    let arrow = arrow.text_color(colors.foreground_muted);
    let button = match shape {
        Shape::Field => frame.px_2().gap_1().child(glyph(icon::MD)).child(arrow),
        Shape::Hero => {
            let badge = div()
                .absolute()
                .right(px(-4.))
                .bottom(px(-4.))
                .size_4()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::FULL)
                .border_1()
                .border_color(colors.border_accent)
                .bg(colors.surface1)
                .child(arrow);
            let size = match sizing {
                Sizing::Pointer => px(40.),
                Sizing::Touch => px(44.),
            };
            // The header around it moves the window.
            let frame = frame
                .size(size)
                .justify_center()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            frame.child(glyph(icon::LG)).child(badge)
        }
    };
    Control::new(names::LOOK, button, Ring::Around(radius::LG)).disabled(is_disabled)
}

/// What is in the box.
pub(crate) struct LookPicker {
    form: WeakEntity<ProfileForm>,
}

impl LookPicker {
    pub(crate) fn new(form: WeakEntity<ProfileForm>, cx: &mut Context<Self>) -> Self {
        if let Some(form) = form.upgrade() {
            cx.observe(&form, |_, _, cx| cx.notify()).detach();
        }
        Self { form }
    }

    /// Colors leave the box open, because the user is still choosing. An icon is the last choice.
    fn change(
        &self,
        change: impl FnOnce(&mut Form),
        closes: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = self.form.update(cx, |form, cx| {
            form.change_look(change, closes, window, cx);
        });
    }

    fn color(&self, hue: Option<Hue>, look: Look, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let is_chosen = look.hue == hue;
        let (color, mark) = match hue {
            Some(hue) => (color_of(hue, theme.scheme), colors.background),
            None => (colors.surface2, colors.foreground_muted),
        };
        let mark = is_chosen.then(|| {
            let check = Icon::Check.draw(icon::SM, Sizing::Pointer);
            check.text_color(mark)
        });
        let swatch = div()
            .size(SWATCH)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::FULL)
            .border_1()
            .border_color(colors.border)
            .bg(color)
            .children(mark);
        let name = names::color(hue.map_or("none", Hue::key));
        let cell = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label(hue))
            .aria_selected(is_chosen)
            .size(COLOR_CELL)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .active(|cell| cell.opacity(0.5))
            .child(swatch);
        Control::new(name, cell, Ring::Inside(radius::MD))
            .on_click(Box::new(cx.listener(move |own, _, window, cx| {
                own.change(|form| form.set_hue(hue), false, window, cx);
            })))
            .into_any_element()
    }

    fn glyph(
        &self,
        glyph: Option<Glyph>,
        look: Look,
        provider: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (raised, line) = (theme.colors.surface2, theme.colors.border);
        let is_chosen = look.glyph == glyph;
        let key = glyph.map_or("default", Glyph::key);
        let name = names::glyph(key);
        let shown = Look { glyph, ..look };
        let cell = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(key)
            .aria_selected(is_chosen)
            .size(CELL)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .border_1()
            .hover(move |cell| cell.bg(raised))
            .active(|cell| cell.opacity(0.5))
            .when(is_chosen, |cell| cell.bg(raised).border_color(line))
            .child(draw_look(shown, provider, icon::LG, theme));
        Control::new(name, cell, Ring::Inside(radius::MD))
            .on_click(Box::new(cx.listener(move |own, _, window, cx| {
                own.change(|form| form.set_glyph(glyph), true, window, cx);
            })))
            .into_any_element()
    }
}

impl Render for LookPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(form) = self.form.upgrade() else {
            return div().into_any_element();
        };
        let form = form.read(cx);
        let (look, provider) = (form.look(), form.provider().to_owned());
        let hues = std::iter::once(None).chain(Hue::ALL.iter().copied().map(Some));
        let hues: Vec<_> = hues.map(|hue| self.color(hue, look, cx)).collect();
        let glyphs = std::iter::once(None).chain(Glyph::ALL.iter().copied().map(Some));
        let glyphs = glyphs.map(|glyph| self.glyph(glyph, look, &provider, cx));
        let glyphs: Vec<_> = glyphs.collect();
        let area = window.viewport_size();
        // The box is a sheet then.
        let is_sheet = Viewport::new(area.width.into(), area.height.into()).is_compact();
        div()
            .named(names::LOOK_PICKER)
            .map(|own| {
                if is_sheet {
                    own.w(relative(1.))
                } else {
                    own.w(WIDTH)
                }
            })
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .pb_3()
                    .border_b_1()
                    .border_color(cx.theme().colors.border)
                    .children(hues),
            )
            .child(div().flex().flex_wrap().gap_1().children(glyphs))
            .into_any_element()
    }
}
