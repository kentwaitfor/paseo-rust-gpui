//! Agent profiles in the lists of models, and the button of a model that makes a profile of it.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Entity, MouseButton, Role, SharedString, Window, div, px};
use paseo_composer::models::{Heading, Offer, Provider, Row as Model};
use paseo_composer::profiles::{Profile, Seed};
use paseo_ui::card;
use paseo_ui::control::{Control, Press, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{ProviderWanted, Shell};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};

use super::look::draw_look_of;
use super::models::{Line, sign};
use super::rows::HEADING;
use crate::names;
use crate::sizes::is_compact;

const DELAY: Duration = Duration::from_millis(250);

/// What the user does with the agent profiles of the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileAct {
    /// The agent goes on with the profile of this ID.
    Apply(String),
    Create(Seed),
    Edit(String),
    /// Goes to where all are.
    EditAll,
}

/// Does something with the profiles, and closes the list.
pub(super) type Act = Rc<dyn Fn(ProfileAct, &mut Window, &mut App)>;

pub(super) fn draw_profile(profile: &Profile, theme: &Theme) -> Line {
    Line {
        name: names::profile(&profile.id),
        label: profile.name.clone().into(),
        is_muted: false,
        tag: None,
        description: Some(profile.summary.clone().into()),
        sign: draw_look_of(profile, icon::SM, theme).into_any_element(),
        after: None,
        is_chosen: None,
    }
}

pub(super) fn draw_create(theme: &Theme) -> Line {
    Line {
        name: names::CREATE_PROFILE,
        label: "Create profile".into(),
        is_muted: true,
        tag: None,
        description: None,
        sign: sign(Icon::Plus, icon::SM, theme).into_any_element(),
        after: None,
        is_chosen: None,
    }
}

/// Leads to where all profiles are.
pub(super) fn draw_pencil(act: &Act, window: &Window, cx: &App) -> Control {
    let act = act.clone();
    let press = Box::new(move |_: &_, window: &mut Window, cx: &mut App| {
        act(ProfileAct::EditAll, window, cx);
    });
    let named = (names::EDIT_PROFILES, "Edit agent profiles".into());
    pencil_button(named, press, window, cx)
}

/// Opens the settings of a provider over the list, which stays.
pub(super) fn draw_provider_pencil(id: &str, label: &str, window: &Window, cx: &App) -> Control {
    let named = (
        names::provider_settings(id),
        format!("Open {label} settings").into(),
    );
    let id = id.to_owned();
    let press = Box::new(move |_: &_, window: &mut Window, cx: &mut App| {
        if let Some(shell) = window.root::<Shell>().flatten() {
            shell.update(cx, |_, cx| cx.emit(ProviderWanted(id.clone())));
        }
    });
    pencil_button(named, press, window, cx)
}

fn pencil_button(
    (name, label): (Name, SharedString),
    press: Press,
    window: &Window,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let size = match is_compact(window) {
        true => px(32.),
        false => px(28.),
    };
    let bright = theme.colors.foreground;
    let pencil = Icon::Pencil.draw(icon::XS, Sizing::Pointer);
    let pencil = pencil
        .text_color(theme.colors.foreground_muted)
        .group_hover(name.as_str().to_owned(), move |pencil| {
            pencil.text_color(bright)
        });
    let button = div()
        .group(name.as_str().to_owned())
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .size(size)
        .rounded(radius::FULL)
        .flex()
        .items_center()
        .justify_center()
        // It can be in something else that can be pressed.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .active(|button| button.opacity(0.85))
        .child(pencil);
    Control::new(name, button, Ring::Around(radius::FULL)).on_click(Box::new(
        move |event, window, cx| {
            cx.stop_propagation();
            press(event, window, cx);
        },
    ))
}

/// With `act`, the user can go from here to all profiles, and with `own` to the settings of that
/// provider.
pub(super) fn draw_heading(
    heading: &Heading,
    act: Option<&Act>,
    own: Option<&Provider>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let (title, pencil): (SharedString, _) = match heading {
        Heading::Profiles => {
            let pencil = act.map(|act| draw_pencil(act, window, cx));
            ("Profiles".into(), pencil)
        }
        Heading::Models(Some(provider)) => {
            let pencil = own.map(|own| draw_provider_pencil(&own.id, &own.label, window, cx));
            (provider.clone().into(), pencil)
        }
        Heading::Models(None) => ("Models".into(), None),
    };
    let title = div()
        .flex_1()
        .min_w_0()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(title);
    div()
        .h(HEADING)
        .px_3()
        .when(is_compact(window), Styled::px_4)
        .flex()
        .items_center()
        .gap_2()
        .child(title)
        .children(pencil)
        .into_any_element()
}

/// Makes a profile of a model, or leads to those that there are.
struct Button {
    name: Name,
    label: String,
    sign: AnyElement,
    act: ProfileAct,
}

impl Button {
    /// `None` if a profile cannot have the model, if the daemon keeps none, or if there is one
    /// already and the app has no place to edit it.
    fn of(model: &Model, offer: &Offer, theme: &Theme) -> Option<Self> {
        if model.model.is_empty() || offer.profiles.is_none() {
            return None;
        }
        let named = |kind| names::model_profile(kind, &model.provider, &model.model);
        let profiles = offer.profiles_of(model);
        let Some(last) = profiles.last() else {
            return Some(Self {
                name: named("model-create-profile"),
                label: "Create profile from this model".into(),
                sign: sign(Icon::Plus, icon::XS, theme).into_any_element(),
                act: ProfileAct::Create(Seed {
                    provider: model.provider.clone(),
                    model: model.model.clone(),
                    name: model.label.clone(),
                }),
            });
        };
        if !offer.can_edit_profiles {
            return None;
        }
        let (name, label, act) = match profiles.len() {
            1 => {
                let label = format!("Edit {}", last.name);
                let act = ProfileAct::Edit(last.id.clone());
                (named("model-edit-profile"), label, act)
            }
            count => {
                let label = format!("Edit profiles ({count})");
                (named("model-edit-profiles"), label, ProfileAct::EditAll)
            }
        };
        Some(Self {
            name,
            label,
            sign: draw_look_of(last, icon::XS, theme).into_any_element(),
            act,
        })
    }

    /// It shows under a mouse on the row, whose name is `row`. A finger always sees it.
    fn draw(self, row: &Name, act: Act, cx: &App) -> Control {
        let colors = &cx.theme().colors;
        let (over, pressed) = (colors.surface2, colors.surface1);
        let button = div()
            .named(self.name.clone())
            .role(Role::Button)
            .aria_label(self.label.clone())
            .size_6()
            .rounded(radius::FULL)
            .flex()
            .items_center()
            .justify_center()
            // The row below it is not pressed too.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .hover(move |button| button.bg(over))
            .active(move |button| button.bg(pressed))
            .when(!Pointer::of(cx).is_finger(), |button| {
                let button = button.opacity(0.);
                button.group_hover(row.as_str().to_owned(), |button| button.opacity(1.))
            })
            .child(self.sign);
        let tooltip = Tooltip {
            delay: DELAY,
            ..Tooltip::new(self.label, Side::Top).small()
        };
        let does = self.act;
        Control::new(self.name, button, Ring::Around(radius::FULL))
            .tooltip(tooltip)
            .on_click(Box::new(move |_, window, cx| {
                act(does.clone(), window, cx);
            }))
    }
}

/// The row of a model, with its button for a profile over its end.
#[derive(IntoElement)]
pub(super) struct ModelRow {
    line: Line,
    button: Option<(Button, Act)>,
    is_active: bool,
    /// It fills the top of a card.
    is_first: bool,
    press: Press,
}

impl ModelRow {
    pub(super) fn new(
        mut line: Line,
        model: &Model,
        offer: &Offer,
        act: &Act,
        theme: &Theme,
        press: Press,
    ) -> Self {
        let button = Button::of(model, offer, theme);
        if button.is_some() {
            let room = div().flex_none().size_6().ml(px(-4.));
            line.after = Some(room.into_any_element());
        }
        Self {
            line,
            button: button.map(|button| (button, act.clone())),
            is_active: false,
            is_first: false,
            press,
        }
    }

    pub(super) const fn active(mut self, is_active: bool) -> Self {
        self.is_active = is_active;
        self
    }

    pub(super) const fn first(mut self, is_first: bool) -> Self {
        self.is_first = is_first;
        self
    }
}

impl RenderOnce for ModelRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let name = self.line.name.clone();
        let highlight = cx.theme().colors.surface_selected;
        let Some((button, act)) = self.button else {
            let row = self.line.draw(self.is_active, highlight, window, cx);
            let row = card::round(row, (self.is_first, false));
            return div().child(row.on_click(self.press));
        };
        let id = SharedString::from(Name::of(name.as_str(), "button").as_str().to_owned());
        // The mouse is on one of the two at a time.
        let is_on_button: Entity<bool> = window.use_keyed_state(id.clone(), cx, |_, _| false);
        let highlighted = !*is_on_button.read(cx);
        let line = self.line;
        let row = line.draw_with(self.is_active, highlighted, highlight, window, cx);
        let row = card::round(row, (self.is_first, false));
        let group = Name::of(name.as_str(), "group");
        let side = match is_compact(window) {
            true => px(16.),
            false => px(12.),
        };
        let button = div()
            .id(id)
            .on_hover(move |is_on, _, cx| {
                is_on_button.update(cx, |own, cx| {
                    *own = *is_on;
                    cx.notify();
                });
            })
            .child(button.draw(&group, act, cx));
        let place: Div = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(side)
            .flex()
            .items_center();
        div()
            .relative()
            .group(group.as_str().to_owned())
            .child(row.on_click(self.press))
            .child(place.child(button))
    }
}
