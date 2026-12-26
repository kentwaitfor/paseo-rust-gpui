//! The options of the provider in a sheet, for a row that has room for all but them.

use std::collections::BTreeMap;

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, Role, SharedString, Subscription, WeakEntity, Window, div, px,
    relative,
};
use paseo_client::directory::Choice;
use paseo_composer::controls::{Controls, Shape};
use paseo_ui::card;
use paseo_ui::control::{Control, Ring};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::picker::{self, Opens, Picker, PickerEvent};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use super::button::{highlighted, option_icon};
use super::{List, Row, RowEvent, choices_of};
use crate::names;

const ON: &str = "true";
const OFF: &str = "false";

pub(super) struct Gathered {
    options: Vec<Shape>,
    is_connected: bool,
    row: WeakEntity<Row>,
    /// By the keys of the options.
    lists: BTreeMap<String, (List, Subscription)>,
    _row: Subscription,
}

impl EventEmitter<Done> for Gathered {}

impl Gathered {
    pub(super) fn new(controls: &Controls, row: &Entity<Row>, cx: &mut Context<Self>) -> Self {
        let mut own = Self {
            options: Vec::new(),
            is_connected: true,
            row: row.downgrade(),
            lists: BTreeMap::new(),
            _row: cx.observe_release(row, |_, _, cx| cx.emit(Done)),
        };
        own.show(controls, true, cx);
        own
    }

    pub(super) fn show(&mut self, controls: &Controls, is_connected: bool, cx: &mut Context<Self>) {
        self.is_connected = is_connected;
        self.options.clone_from(&controls.options);
        let options = &self.options;
        self.lists
            .retain(|key, _| options.iter().any(|option| option.key() == key));
        for option in options {
            let (choices, chosen) = match option {
                Shape::Toggle(toggle) => {
                    let on = picker::Choice::new(ON.to_owned(), "On");
                    let off = picker::Choice::new(OFF.to_owned(), "Off");
                    let chosen = if toggle.is_on { ON } else { OFF };
                    (vec![on, off], Some(chosen.to_owned()))
                }
                Shape::Select(select) => (choices_of(select), select.chosen.clone()),
            };
            let key = option.key();
            if !self.lists.contains_key(key) {
                self.lists.insert(key.to_owned(), new_list(option, cx));
            }
            self.lists[key]
                .0
                .update(cx, |list, cx| list.show(choices, chosen, cx));
        }
        if options.is_empty() {
            cx.emit(Done);
        }
        cx.notify();
    }

    fn choose(&self, key: &str, id: String, cx: &mut Context<Self>) {
        let is_toggle = |option: &Shape| option.key() == key && matches!(option, Shape::Toggle(_));
        let choice = if self.options.iter().any(is_toggle) {
            Choice::Option(key.to_owned(), (id == ON).into())
        } else {
            Choice::Option(key.to_owned(), id.into())
        };
        // It closes together with the row.
        let _ = self
            .row
            .update(cx, |_, cx| cx.emit(RowEvent::Choose(choice)));
    }

    fn draw_option(&self, option: &Shape, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let colors = &theme.colors;
        let (label, value, sign, spoken): (&str, SharedString, _, _) = match option {
            Shape::Toggle(toggle) => {
                let value = if toggle.is_on { "On" } else { "Off" };
                (&toggle.label, value.into(), &toggle.icon, &toggle.tooltip)
            }
            Shape::Select(select) => {
                // Beside an icon alone, the tooltip tells what is chosen. Here that is to see.
                let spoken = if select.is_icon {
                    &select.label
                } else {
                    &select.tooltip
                };
                let value = select.name().to_owned().into();
                (&select.label, value, &select.icon, spoken)
            }
        };
        let name = names::option(option.key());
        let list = &self.lists[option.key()].0;
        let size = theme.font_sizes.base;
        let line = card::line(size, window);
        let text = || div().min_w_0().truncate().text_size(size).line_height(line);
        let shade = option
            .highlight()
            .map_or(colors.foreground_muted, highlighted);
        let sign = option_icon(sign.as_deref()).draw(icon::MD, Sizing::Pointer);
        let over = colors.surface2;
        let row = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(spoken.clone())
            .relative()
            .mx(px(-4.))
            .min_h(px(44.))
            .px_4()
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::XL2)
            .bg(if list.read(cx).is_open() {
                over
            } else {
                colors.surface1
            })
            .hover(move |row| row.bg(over))
            .active(move |row| row.bg(over))
            .child(
                div()
                    .flex_none()
                    .size_5()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(sign.text_color(shade)),
            )
            .child(
                text()
                    .flex_1()
                    .text_color(colors.foreground)
                    .child(label.to_owned()),
            )
            .child(
                text()
                    .max_w(relative(0.45))
                    .text_color(colors.foreground_muted)
                    .child(value),
            )
            .child(list.clone());
        let list = list.clone();
        Control::new(name, row, Ring::Around(radius::XL2))
            .disabled(!self.is_connected)
            .on_click(Box::new(move |_, window, cx| {
                list.update(cx, |list, cx| list.toggle(window, cx));
            }))
    }
}

fn new_list(option: &Shape, cx: &mut Context<Gathered>) -> (List, Subscription) {
    let (key, label) = match option {
        Shape::Toggle(option) => (&option.key, &option.label),
        Shape::Select(option) => (&option.key, &option.label),
    };
    let name = Name::of(names::OPTION_CHOICES.as_str(), key);
    let list: List = cx.new(|cx| Picker::new(name, label.clone(), Opens::Below, cx));
    let key = key.clone();
    let hear = cx.subscribe(&list, move |own, _, event, cx| {
        if let PickerEvent::Picked(id) = event {
            own.choose(&key, id.clone(), cx);
        }
        cx.notify();
    });
    (list, hear)
}

impl Filling for Gathered {
    const GOES_WITH_PAGE: bool = true;

    fn title(&self) -> SharedString {
        "Features".into()
    }

    fn body(&mut self, _: Sizing, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let options = self.options.iter();
        let rows = options.map(|option| self.draw_option(option, window, cx));
        div().flex().flex_col().gap_4().children(rows)
    }

    fn has_footer(&self) -> bool {
        false
    }

    /// It closes the list that is open, if there is one.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut lists = self.lists.values().map(|(list, _)| list);
        let Some(open) = lists.find(|list| list.read(cx).is_open()) else {
            return false;
        };
        open.update(cx, |list, cx| list.close(window, cx));
        true
    }

    fn left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.escape(window, cx);
        let _ = self.row.update(cx, |row, cx| row.gathered_left(cx));
    }
}
