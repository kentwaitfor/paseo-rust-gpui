//! The button in the header of a workspace, and the menu beside it.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, EventEmitter, MouseButton, Role, SharedString, Stateful};
use gpui::{Subscription, Window, div, px, size};
use paseo_ui::button::Place;
use paseo_ui::control::{Control, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::menu::{Item, Menu, MenuEvent, Opens as At};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};

use crate::drawing::Logos;
use crate::names;
use crate::targets::{Opens, Shown, Targets};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenEvent {
    /// Say with [`OpenButton::set_opening`] while it takes time.
    Open(Opens),
    /// Keep this ID as what the person wants for the project. Nothing opens.
    Prefer(String),
}

pub struct OpenButton {
    shown: Shown,
    targets: Targets,
    logos: Logos,
    is_opening: bool,
    menu: Entity<Menu<String>>,
    _menu: Subscription,
}

impl EventEmitter<OpenEvent> for OpenButton {}

impl OpenButton {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| {
            Menu::new(names::MENU, At::BelowAtEnd, cx)
                .least_width(px(148.))
                .most(size(px(176.), px(f32::MAX)))
        });
        Self {
            shown: Shown::default(),
            targets: Targets::default(),
            logos: Logos::default(),
            is_opening: false,
            _menu: cx.subscribe(&menu, |_, _, event: &MenuEvent<String>, cx| match event {
                MenuEvent::Chosen(id) => cx.emit(OpenEvent::Prefer(id.clone())),
                MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
            }),
            menu,
        }
    }

    /// What is known now. It can be called at every change.
    pub fn show(&mut self, shown: Shown, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.targets = Targets::of(&shown);
        self.shown = shown;
        let mut entries = vec![];
        for (index, target) in self.targets.all.iter().enumerate() {
            self.logos.read(&target.drawing, cx);
            let id = target.id.clone();
            let item = Item::new(names::item(&id), target.label.clone(), id);
            let item = self.logos.before(&target.drawing, item);
            entries.push(item.chosen(index == self.targets.first).into());
        }
        self.menu.update(cx, |menu, cx| menu.show(entries, cx));
        cx.notify();
    }

    /// Whether something is on its way. The button can't be pressed then.
    pub fn set_opening(&mut self, is_opening: bool, cx: &mut Context<Self>) {
        if self.is_opening != is_opening {
            self.is_opening = is_opening;
            cx.notify();
        }
    }

    fn first(&self, sizing: Sizing, cx: &Context<Self>) -> Option<Control> {
        let theme = cx.theme();
        let first = self.targets.first()?;
        let label = match &self.shown.file {
            Some(file) => format!("Open {file} in {}", first.label),
            None => format!("Open workspace in {}", first.label),
        };
        let content = if self.is_opening {
            // The ring is smaller than its place.
            spinner_of(names::OPENING, px(16.), theme.colors.foreground).into_any_element()
        } else {
            self.logos.draw(&first.drawing, sizing, theme)
        };
        let button = part(names::FIRST, label.into(), sizing, theme)
            .map(|button| match self.targets.all.len() {
                1 => button.rounded(radius::MD),
                _ => button.rounded_l(radius::MD),
            })
            .when(self.is_opening, |button| button.opacity(0.6))
            .child(content);
        let press = cx.listener(|button, _, _, cx| {
            if let Some(first) = button.targets.first() {
                cx.emit(OpenEvent::Open(first.opens.clone()));
            }
        });
        let button = Control::new(names::FIRST, button, Ring::Missing);
        Some(button.inert(self.is_opening).on_click(Box::new(press)))
    }

    fn arrow(&self, sizing: Sizing, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let is_open = self.menu.read(cx).is_open();
        let arrow = Icon::ChevronDown.draw(icon::MD, sizing);
        let arrow = part(names::ARROW, "Choose editor".into(), sizing, theme)
            .rounded_r(radius::MD)
            .border_l_1()
            .border_color(theme.colors.border_accent)
            .aria_expanded(is_open)
            .when(is_open, |button| button.bg(theme.colors.surface2))
            .child(arrow.text_color(theme.colors.foreground_extra_muted));
        let menu = self.menu.clone();
        Control::new(names::ARROW, arrow, Ring::Missing)
            .on_click(Box::new(move |_, window, cx| {
                menu.update(cx, |menu, cx| menu.toggle(window, cx));
            }))
            .child(div().absolute().inset_0().child(self.menu.clone()))
    }
}

/// Paseo gives a control with a frame in a header the size of a small one for a finger.
fn height(sizing: Sizing) -> gpui::Pixels {
    match sizing {
        Sizing::Pointer => Place::Header.size(sizing),
        Sizing::Touch => px(32.),
    }
}

/// Something to press in the frame of the button.
fn part(name: Name, label: SharedString, sizing: Sizing, theme: &Theme) -> Stateful<Div> {
    let ground = theme.colors.surface2;
    div()
        .named(name)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .w(height(sizing))
        .flex()
        .items_center()
        .justify_center()
        // Otherwise pressing it would also move the window.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .hover(move |part| part.bg(ground))
        .active(move |part| part.bg(ground))
}

impl Render for OpenButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = sizing(window, cx);
        let button = self.first(sizing, cx).map(|first| {
            div()
                .h(height(sizing))
                .flex_none()
                .flex()
                .rounded(radius::MD)
                .border_1()
                .border_color(cx.theme().colors.border_accent)
                .child(first)
                .when(self.targets.all.len() > 1, |button| {
                    button.child(self.arrow(sizing, cx))
                })
        });
        div().flex_none().children(button)
    }
}
