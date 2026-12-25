//! A row of colors to choose from.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Div, Role, Toggled, Window, div, px};
use paseo_ui::control::{Control, Ring};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{Theme, radius};
use paseo_workspaces::LabelColor;

use super::ink;
use crate::names;

pub(super) type Choose = Rc<dyn Fn(LabelColor, &mut Window, &mut App)>;

pub(super) fn swatches(
    name: Name,
    chosen: LabelColor,
    is_disabled: bool,
    choose: &Choose,
    sizing: Sizing,
    theme: &Theme,
) -> impl IntoElement {
    let swatch = |color: LabelColor| {
        let (name, choose) = (names::label_swatch(color), choose.clone());
        let is_chosen = color == chosen;
        let swatch = div()
            .size_full()
            .rounded(radius::FULL)
            .bg(ink(color, theme))
            .when(is_chosen, |swatch| {
                swatch.border_2().border_color(theme.colors.foreground)
            });
        // A finger can also press beside it, where the next one is not.
        let around = match sizing {
            Sizing::Touch => px(6.),
            Sizing::Pointer => px(0.),
        };
        let button = div()
            .named(name.clone())
            .role(Role::RadioButton)
            .aria_label(color.label())
            .aria_toggled(match is_chosen {
                true => Toggled::True,
                false => Toggled::False,
            })
            .flex_none()
            .size(px(20.) + around * 2.)
            .m(-around)
            .p(around)
            .child(swatch);
        Control::new(name, button, Ring::Around(px(10.)))
            .inert(is_disabled)
            .on_click(Box::new(move |_, window, cx| choose(color, window, cx)))
    };
    let row: Div = div().flex().flex_wrap().items_center().gap_3();
    row.named(name).children(LabelColor::ALL.map(swatch))
}
