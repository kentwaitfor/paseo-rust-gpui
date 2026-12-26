//! Menus that open from a button, a right click or a finger that rests somewhere, with menus in them.
//!
//! ```ignore
//! let menu = cx.new(|cx| Menu::new(names::OPTIONS, Opens::BelowAtEnd, cx).width(px(240.)));
//! let split = Item::new(names::SPLIT, "Split diff", Action::Split).icon(Icon::…).chosen(true);
//! menu.update(cx, |menu, cx| menu.show(vec![split.into(), Entry::Separator, …], cx));
//! cx.subscribe(&menu, |own, _, event, cx| match event { MenuEvent::Chosen(action) => …, _ => … });
//! // To draw it. The button stays highlighted while `menu.read(cx).is_open()`.
//! button.relative().on_click(…menu.toggle(window, cx)…).child(menu.clone())
//! // For a right click or a finger that rests there, it can be anywhere in the window.
//! .on_menu(…menu.open_at(at, window, cx)…)
//! ```

mod entries;
mod opening;
mod row;

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, ClickEvent, Context, Div, Empty, Entity, EventEmitter, FontWeight,
    KeyDownEvent, Keystroke, MouseButton, Pixels, Point, Role, ScrollHandle, SharedString, Size,
    Stateful, Subscription, Task, Toggled, Window, div, px,
};

use self::entries::{Does, Front, Mark, Path, Status};
pub use self::entries::{Entry, Fact, Item};
pub use self::opening::AsksForMenu;
pub(crate) use self::opening::on_long_press;
pub use self::row::{Draw, Row};
use crate::clamped::clamped;
use crate::color::Color;
use crate::content::thumbnail;
use crate::control::{Tipped, Tooltip, asked_at};
use crate::floating::{Align, First, Side, Spot, beside_at, over};
use crate::font::{self, lines};
use crate::given_icon::given_icon;
use crate::host_icon::host_icon;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::spinner_of;
use crate::names::{Name, Named};
use crate::overlay::Covered;
use crate::pointer::{Pointer, sizing};
pub use crate::popup::Opens;
use crate::popup::{
    IS_NATIVE, MENU_LINE, MENU_MARGIN, Opening, backdrop, coming, focus_beside, is_compact,
    menu_frame, menu_spot, most_of_menu,
};
use crate::project_tile::project_tile;
use crate::sheet::{CloseSheet, Gone, Leave, Panel, Stops, TALL, panel};
use crate::theme::{ActiveTheme, Theme, icon, radius};
use crate::tight::tight;

pub const BACK: Name = Name::new("menu-sheet-back");

const LEAST_WIDTH: Pixels = px(180.);
/// How high the sheet of a phone is with the entries.
const LIST: Stops = Stops::Content(0.8);
/// The height of a label, whatever the font.
const LINE: Pixels = px(18.);
/// A submenu covers this much of the menu that it belongs to.
const OVERLAP: Pixels = px(-5.);
/// How long the mouse is on an item before its menu opens.
const OPEN_AFTER: Duration = Duration::from_millis(90);
/// How long it may be away from both before that closes.
const CLOSE_AFTER: Duration = Duration::from_millis(260);
/// iOS may still take the sheet away, and something else could not come up before that is over.
const ACT_AFTER: Duration = Duration::from_millis(250);
const TOOLTIP_DELAY: Duration = Duration::from_millis(250);
const TOOLTIP_DISTANCE: Pixels = px(10.);

/// A few small letters on a color, as after the name of a script that ended.
pub fn tag_of(text: impl Into<SharedString>, color: Color, theme: &Theme) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(2.))
        .bg(theme.colors.surface2)
        .text_size(px(10.))
        .line_height(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(text.into())
}

/// A disc in a color that can be chosen, or an empty one.
pub fn swatch(color: Option<Color>, theme: &Theme) -> Div {
    div()
        .flex_none()
        .size(icon::MD)
        .rounded_full()
        .border_1()
        .border_color(theme.colors.border)
        .when_some(color, |disc, color| disc.bg(color))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEvent<A> {
    Opened,
    Closed,
    /// It has closed right before this, unless the item keeps it open.
    Chosen(A),
}

/// The item that the keyboard is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Active {
    /// How many menus are before the one with the item.
    depth: usize,
    index: usize,
}

/// Make it a child of its button, whose place it needs. The button has to be `relative`.
pub struct Menu<A> {
    name: Name,
    opens: Opens,
    distance: Pixels,
    least_width: Pixels,
    width: Option<Pixels>,
    /// Beyond it, its text is cut off, and it scrolls.
    most: Option<Size<Pixels>>,
    /// In a narrow window it is a sheet, with this title.
    title: Option<Option<SharedString>>,
    /// It fills the sheet in place of the entries.
    page: Option<AnyView>,
    entries: Vec<Entry<A>>,
    path: Path,
    active: Option<Active>,
    /// Where it was opened, if not by its button.
    at: Option<Point<Pixels>>,
    /// What it changes can move its button.
    first: First,
    opening: Opening,
    is_held: bool,
    sheet: Entity<Panel>,
    opens_soon: Option<Task<()>>,
    closes_soon: Option<Task<()>>,
    _sheet: [Subscription; 2],
}

impl<A: 'static> EventEmitter<MenuEvent<A>> for Menu<A> {}

/// The item with this name opened its menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedSubmenu(pub Name);

impl<A: 'static> EventEmitter<OpenedSubmenu> for Menu<A> {}

impl<A: Clone + PartialEq + 'static> Menu<A> {
    pub fn new(name: Name, opens: Opens, cx: &mut Context<Self>) -> Self {
        let sheet = cx.new(|cx| Panel::new(LIST, cx));
        Self {
            _sheet: [
                cx.observe(&sheet, |_, _, cx| cx.notify()),
                cx.subscribe(&sheet, |menu, _, _: &Gone, cx| menu.show_page(None, cx)),
            ],
            sheet,
            name,
            opens,
            distance: px(4.),
            least_width: LEAST_WIDTH,
            width: None,
            most: None,
            title: None,
            page: None,
            entries: Vec::new(),
            path: Path::default(),
            active: None,
            at: None,
            first: First::default(),
            opening: Opening::new(cx),
            is_held: false,
            opens_soon: None,
            closes_soon: None,
        }
    }

    /// From its button.
    #[must_use]
    pub const fn distance(mut self, distance: Pixels) -> Self {
        self.distance = distance;
        self
    }

    #[must_use]
    pub const fn least_width(mut self, width: Pixels) -> Self {
        self.least_width = width;
        self
    }

    /// It is as wide as this, whatever is in it. Its submenus are not.
    #[must_use]
    pub const fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// It is as large as what is in it, up to this size. Its submenus and a sheet are not bound by it.
    #[must_use]
    pub const fn most(mut self, size: Size<Pixels>) -> Self {
        self.most = Some(size);
        self
    }

    /// In a narrow window it comes from the end of the window.
    #[must_use]
    pub fn sheet_on_phones(mut self, title: Option<SharedString>) -> Self {
        self.title = Some(title);
        self
    }

    /// For a menu that is about another row each time it opens.
    pub fn rename(&mut self, name: Name) {
        self.name = name;
    }

    /// What is in it. It can be called while it is open.
    pub fn show(&mut self, entries: Vec<Entry<A>>, cx: &mut Context<Self>) {
        if self.entries != entries {
            self.entries = entries;
            self.path.prune(&self.entries);
            if let Some(Active { depth, index }) = self.active
                && !self.can_be_active(depth, index)
            {
                self.active = None;
            }
            cx.notify();
        }
    }

    /// Fills the sheet of a phone with something that an item opened, or shows the entries again. It
    /// scrolls by itself, begins with a [`TabHeader`](crate::sheet::TabHeader), and is gone when the
    /// menu closes.
    pub fn show_page(&mut self, page: Option<AnyView>, cx: &mut Context<Self>) {
        let stops = if page.is_some() { TALL } else { LIST };
        self.sheet.update(cx, |sheet, _| sheet.set_stops(stops));
        self.page = page;
        self.active = None;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.opening.is_open()
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_from(None, window, cx);
    }

    /// Opens it at a point of the window, as after a right click. As in the original, the control that
    /// was clicked has the keyboard once it has closed. Otherwise nothing has it.
    pub fn open_at(&mut self, place: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // A browser tells where a mouse was pressed in whole points.
        let whole = place.map(|side| side.floor());
        if self.open_from(Some(whole), window, cx) {
            self.opening.give_back_to(asked_at(place, cx));
        }
    }

    /// False if it was open already.
    fn open_from(
        &mut self,
        place: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.opening.open(window, cx) {
            return false;
        }
        self.opening
            .closes_with(cx.observe_global_in::<Covered>(window, Self::close));
        self.at = place;
        self.show_page(None, cx);
        self.first.set(None);
        self.path = Path::default();
        self.active = None;
        if self.is_sheet(window) {
            self.sheet
                .update(cx, |sheet, cx| sheet.open(ScrollHandle::new(), cx));
        } else {
            self.go_to_first(0);
        }
        cx.emit(MenuEvent::Opened);
        cx.notify();
        true
    }

    /// Nothing closes it while something that it started is going on.
    pub fn hold(&mut self, is_held: bool) {
        self.is_held = is_held;
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_held || !self.opening.close(window, cx) {
            return;
        }
        self.opens_soon = None;
        self.closes_soon = None;
        if self.is_sheet(window) {
            self.sheet.update(cx, Panel::close);
        } else {
            self.sheet.update(cx, Panel::hide);
        }
        cx.emit(MenuEvent::Closed);
        cx.notify();
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.close(window, cx);
        } else {
            self.open(window, cx);
        }
    }

    fn is_sheet(&self, window: &Window) -> bool {
        self.title.is_some() && is_compact(window)
    }

    /// A row that does something.
    fn row(&self, depth: usize, index: usize) -> Option<&Row<A>> {
        match self.path.menu(depth, &self.entries)?.1.get(index)? {
            Entry::Row(row) if row.action.is_some() => Some(row),
            _ => None,
        }
    }

    fn item(&self, depth: usize, index: usize) -> Option<&Item<A>> {
        match self.path.menu(depth, &self.entries)?.1.get(index)? {
            Entry::Item(item) => Some(item),
            Entry::Row(_)
            | Entry::Label(_)
            | Entry::Separator
            | Entry::Hint(..)
            | Entry::Facts(_)
            | Entry::Problem(..)
            | Entry::Content(_) => None,
        }
    }

    fn can_be_active(&self, depth: usize, index: usize) -> bool {
        let is_ready = self.item(depth, index).is_some_and(Item::can_be_pressed);
        is_ready || self.row(depth, index).is_some()
    }

    /// The places of the items that the keyboard can reach.
    fn reachable(&self, depth: usize) -> Vec<usize> {
        let menu = self.path.menu(depth, &self.entries);
        let count = menu.map_or(0, |(_, entries)| entries.len());
        (0..count)
            .filter(|index| self.can_be_active(depth, *index))
            .collect()
    }

    fn go_to_first(&mut self, depth: usize) {
        if let Some(index) = self.reachable(depth).first() {
            self.active = Some(Active {
                depth,
                index: *index,
            });
        }
    }

    fn open_submenu(&mut self, depth: usize, name: Name, window: &Window, cx: &mut Context<Self>) {
        if self.path.open(depth, name.clone()) {
            let before = self.active.take();
            if !self.is_sheet(window) {
                self.go_to_first(depth + 1);
                // As in Paseo, it stays where it was if there is only something to read.
                self.active = self.active.or(before);
            }
            cx.emit(OpenedSubmenu(name));
            cx.notify();
        }
    }

    /// Closes the last submenu that is open, as after something was done in it.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(depth) = self.path.len().checked_sub(1) {
            self.close_submenu(depth, cx);
            self.opening.focus().focus(window, cx);
            if !self.is_sheet(window) {
                // As in Paseo, where the keyboard comes back to the first menu.
                self.go_to_first(0);
            }
        }
    }

    fn close_submenu(&mut self, depth: usize, cx: &mut Context<Self>) {
        self.path.close(depth);
        // As in Paseo, the keyboard is nowhere after that.
        self.active = self.active.filter(|active| active.depth <= depth);
        cx.notify();
    }

    fn press(&mut self, depth: usize, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.row(depth, index) {
            let stays_open = row.stays_open;
            if let Some(action) = row.action.clone() {
                self.act((depth, index), action, stays_open, window, cx);
            }
            return;
        }
        let Some(item) = self.item(depth, index).filter(|item| item.can_be_pressed()) else {
            return;
        };
        match &item.does {
            Does::Open { .. } => {
                let name = item.name.clone();
                self.active = Some(Active { depth, index });
                self.open_submenu(depth, name, window, cx);
            }
            Does::Act { action, stays_open } => {
                let (action, stays_open) = (action.clone(), *stays_open);
                self.act((depth, index), action, stays_open, window, cx);
            }
        }
    }

    fn act(
        &mut self,
        (depth, index): (usize, usize),
        action: A,
        stays_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if stays_open {
            self.active = Some(Active { depth, index });
            cx.emit(MenuEvent::Chosen(action));
            cx.notify();
            return;
        }
        self.close(window, cx);
        if !IS_NATIVE {
            cx.emit(MenuEvent::Chosen(action));
            return;
        }
        let wait = cx.background_executor().timer(ACT_AFTER);
        cx.spawn(async move |menu, cx| {
            wait.await;
            let _ = menu.update(cx, |_, cx| cx.emit(MenuEvent::Chosen(action)));
        })
        .detach();
    }

    /// The mouse is on an item with a menu now.
    fn come_to(&mut self, depth: usize, name: Name, cx: &mut Context<Self>) {
        self.closes_soon = None;
        let opens_on_hover = self
            .path
            .menu(depth, &self.entries)
            .is_some_and(|(_, entries)| {
                entries.iter().any(|entry| {
                    matches!(entry, Entry::Item(item) if item.name == name && matches!(item.does, Does::Open { on_hover: true, .. }))
                })
            });
        if !opens_on_hover {
            return;
        }
        let wait = cx.background_executor().timer(OPEN_AFTER);
        self.opens_soon = Some(cx.spawn(async move |menu, cx| {
            wait.await;
            let _ = menu.update(cx, |menu, cx| {
                if menu.is_open() && menu.path.open(depth, name.clone()) {
                    menu.active = None;
                    menu.go_to_first(depth + 1);
                    cx.emit(OpenedSubmenu(name));
                    cx.notify();
                }
            });
        }));
    }

    fn leave_soon(&mut self, depth: usize, cx: &mut Context<Self>) {
        self.opens_soon = None;
        // One that opened with a press does not close with the mouse.
        let is_held = (1..=self.path.len()).any(|depth| {
            let opener = self.path.menu(depth, &self.entries);
            let does = opener.and_then(|(item, _)| Some(&item?.does));
            matches!(
                does,
                Some(Does::Open {
                    on_hover: false,
                    ..
                })
            )
        });
        if is_held {
            return;
        }
        let wait = cx.background_executor().timer(CLOSE_AFTER);
        self.closes_soon = Some(cx.spawn(async move |menu, cx| {
            wait.await;
            let _ = menu.update(cx, |menu, cx| menu.close_submenu(depth, cx));
        }));
    }

    /// Something in an [`Entry::Content`] has the keyboard.
    fn is_in_content(&self, window: &Window) -> bool {
        !self.opening.focus().is_focused(window)
    }

    /// A key that was pressed in an [`Entry::Content`]. True if it was for the menu, so that nothing
    /// else should have it.
    pub fn hear_from_content(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let step = match key.key.as_str() {
            "escape" => {
                self.close(window, cx);
                return true;
            }
            "tab" => {
                let focus = self.opening.focus().clone();
                focus_beside(&focus, key.modifiers.shift, window, cx);
                return true;
            }
            _ if self.is_sheet(window) => return false,
            "down" | "home" => Step::First,
            "up" | "end" => Step::Last,
            _ => return false,
        };
        let depth = self.path.len();
        let reachable = self.reachable(depth);
        let Some(place) = step.from(None, reachable.len()) else {
            return false;
        };
        self.active = Some(Active {
            depth,
            index: reachable[place],
        });
        self.opening.focus().focus(window, cx);
        cx.notify();
        true
    }

    /// True if the key was for the menu.
    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_in_content(window) {
            return self.hear_from_content(key, window, cx);
        }
        let is_sheet = self.is_sheet(window);
        if is_sheet && self.page.is_some() && key.key != "escape" {
            return false;
        }
        let back = key.modifiers.shift;
        let step = match key.key.as_str() {
            "escape" => {
                self.close(window, cx);
                return true;
            }
            "enter" | "space" => {
                let Some(Active { depth, index }) = self.active else {
                    return false;
                };
                self.press(depth, index, window, cx);
                return true;
            }
            "tab" if back => Step::Back,
            "tab" => Step::On,
            // Only Tab goes through a sheet.
            _ if is_sheet => return false,
            "down" => Step::On,
            "up" => Step::Back,
            "home" => Step::First,
            "end" => Step::Last,
            _ => return false,
        };
        let depth = match self.active {
            Some(active) => active.depth,
            None if is_sheet => self.path.len(),
            None => return key.key == "tab",
        };
        let reachable = self.reachable(depth);
        let now = self
            .active
            .and_then(|active| reachable.iter().position(|index| *index == active.index));
        if let Some(place) = step.from(now, reachable.len()) {
            self.active = Some(Active {
                depth,
                index: reachable[place],
            });
            cx.notify();
        }
        true
    }

    fn hear_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.hear_key(&event.keystroke, window, cx) {
            cx.stop_propagation();
        }
    }

    /// The sheet that it is in would close instead.
    fn hear_escape(&mut self, _: &CloseSheet, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
    }

    fn draw_item(
        &self,
        item: &Item<A>,
        (depth, index): (usize, usize),
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let sizing = sizing(window, cx);
        let can_be_pressed = item.can_be_pressed();
        let is_open = self.path.is_open(depth, &item.name) && !self.is_sheet(window);
        let is_active = self.active == Some(Active { depth, index });
        let slot = || div().flex_none().w(icon::MD).flex().justify_center();
        let check = |color| Icon::Check.draw(icon::MD, sizing).text_color(color);
        let in_front = match &item.status {
            Status::Pending(_) => {
                let name = Name::of(item.name.as_str(), "spinner");
                Some(spinner_of(name, icon::MD, colors.foreground_muted).into_any_element())
            }
            Status::Done(_) => Some(
                Icon::CircleCheckBig
                    .draw(icon::MD, sizing)
                    .text_color(DONE)
                    .into_any_element(),
            ),
            Status::Idle => match item.front.clone() {
                Some(Front::Icon(icon, size, color)) => {
                    let usual = if item.has_bright_icon {
                        colors.foreground
                    } else {
                        colors.foreground_muted
                    };
                    let drawing = icon.draw(size, sizing);
                    let color = color.unwrap_or(usual);
                    Some(drawing.text_color(color).into_any_element())
                }
                Some(Front::Drawing(text, size)) => {
                    let color = colors.foreground_muted;
                    Some(given_icon(text, size, color).into_any_element())
                }
                Some(Front::Swatch(color)) => Some(swatch(color, theme).into_any_element()),
                Some(Front::Picture(picture)) => {
                    Some(thumbnail(picture, icon::MD, px(0.)).into_any_element())
                }
                Some(Front::Dot(color)) => {
                    let dot = div().size(px(10.)).rounded(radius::FULL).bg(color);
                    Some(dot.into_any_element())
                }
                Some(Front::Project(key, initial)) => {
                    let tile = project_tile(&key, initial, icon::SM)
                        .text_size(px(8.))
                        .line_height(px(10.));
                    Some(tile.into_any_element())
                }
                Some(Front::Host(machine, reach)) => {
                    let dot = reach.corner_dot(colors.surface1, theme);
                    let icon = host_icon(machine, dot, icon::SM, sizing, theme);
                    Some(icon.into_any_element())
                }
                None => item.has_room_for_icon.then(|| div().into_any_element()),
            },
        };
        let (label, is_idle) = match &item.status {
            Status::Pending(label) | Status::Done(label) => (label, false),
            Status::Idle => (&item.label, true),
        };
        let color = match &item.status {
            _ if item.is_muted && can_be_pressed => colors.foreground_muted,
            Status::Done(_) => DONE,
            _ if item.is_destructive => colors.destructive,
            _ => colors.foreground,
        };
        let description = item.description.clone().filter(|_| is_idle);
        let code = item.code.clone().filter(|_| is_idle);
        let spoken = match &code {
            Some(code) => format!("{label} {code}").into(),
            None => label.clone(),
        };
        // A space is between the two.
        let label = match &code {
            Some(_) => format!("{label} ").into(),
            None => label.clone(),
        };
        let text = div()
            .min_w_0()
            .when(code.is_some(), Styled::flex_1)
            .child(
                div()
                    .flex()
                    .text_size(theme.font_sizes.base)
                    .line_height(LINE)
                    .text_color(color)
                    .child(tight(label).shortens())
                    .children(code.map(|code| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            // Small letters stand on the same line as the others.
                            .relative()
                            .top(px(1.))
                            .font_family(font::code(cx))
                            .text_size(theme.font_sizes.sm)
                            .text_color(colors.foreground_muted)
                            .child(tight(code).shortens())
                    })),
            )
            .children(description.map(|description| {
                div()
                    .mt(px(2.))
                    .text_size(theme.font_sizes.sm)
                    .line_height(lines(window).1)
                    .text_color(colors.foreground_muted)
                    .child(clamped(description, 2))
            }));
        let at_end = match (&item.does, item.mark) {
            (Does::Open { value, has_dot, .. }, _) => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .children(value.clone().map(|value| {
                        div()
                            .text_size(theme.font_sizes.base)
                            .line_height(lines(window).0)
                            .text_color(colors.foreground_muted)
                            .child(value)
                    }))
                    .children(
                        has_dot.then(|| div().size(px(6.)).rounded(radius::FULL).bg(colors.accent)),
                    )
                    .child(
                        Icon::ChevronRight
                            .draw(icon::SM, sizing)
                            .text_color(colors.foreground_muted),
                    ),
            ),
            (Does::Act { .. }, _) if item.shortcut.is_some() => {
                let shortcut = item.shortcut.filter(|_| !IS_NATIVE);
                let small = lines(window).1;
                let keys = shortcut.and_then(|keys| keys.draw(small, cx));
                keys.map(|keys| div().child(keys))
            }
            (Does::Act { .. }, _) if item.hint.is_some() => item.hint.clone().map(|hint| {
                div()
                    .text_size(theme.font_sizes.sm)
                    .line_height(lines(window).1)
                    .text_color(colors.foreground_muted)
                    .child(hint)
            }),
            (Does::Act { .. }, _) if item.tag.is_some() || item.icon_at_end.is_some() => {
                let tag = item.tag.clone();
                let icon = item.icon_at_end.map(|icon| {
                    let icon = icon.draw(icon::SM, sizing);
                    icon.text_color(colors.foreground_muted)
                });
                let end = div().flex().items_center().gap(px(6.));
                let tag = tag.map(|(text, color)| tag_of(text, color, theme));
                Some(end.children(tag).children(icon))
            }
            (Does::Act { .. }, Mark::AtEnd(true)) => {
                Some(div().child(check(colors.foreground_muted)))
            }
            _ => None,
        };
        let stays_open = matches!(
            item.does,
            Does::Act {
                stays_open: true,
                ..
            }
        );
        let filled = colors.surface2;
        let tooltip = item.tooltip.clone().map(|text| {
            let tooltip = Tooltip {
                delay: TOOLTIP_DELAY,
                ..Tooltip::new(text, Side::Right)
            };
            Tipped::new(item.name.clone(), tooltip, TOOLTIP_DISTANCE)
        });
        div()
            .named(item.name.clone())
            .relative()
            .children(tooltip)
            .role(if stays_open && item.mark.is_set().is_some() {
                Role::CheckBox
            } else {
                Role::MenuItem
            })
            .aria_label(spoken)
            .when_some(item.mark.is_set(), |row, is_set| {
                row.aria_toggled(if is_set {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .when(matches!(item.does, Does::Open { .. }), |row| {
                row.aria_expanded(self.path.is_open(depth, &item.name))
            })
            .flex()
            .items_center()
            .min_h(match sizing {
                Sizing::Pointer => px(28.),
                Sizing::Touch => px(44.),
            })
            .gap_2()
            .mx_1()
            .px(px(9.))
            .py(px(5.))
            .rounded(radius::MD)
            .when(is_open || (is_active && can_be_pressed), |row| {
                row.bg(filled)
            })
            .when(
                is_active,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .map(|row| {
                if can_be_pressed {
                    row.cursor_pointer()
                        .hover(move |row| row.bg(filled))
                        .when(item.is_muted, |row| row.opacity(0.72))
                        .on_click(cx.listener(move |menu, _, window, cx| {
                            menu.press(depth, index, window, cx);
                        }))
                } else {
                    row.opacity(0.5)
                }
            })
            .children(match item.mark {
                Mark::InFront(is_set) => {
                    Some(slot().children(is_set.then(|| check(colors.foreground))))
                }
                Mark::None | Mark::AtEnd(_) => None,
            })
            .children(in_front.map(|drawing| slot().child(drawing)))
            .child(text)
            .children(at_end.map(|end| end.flex_none().ml_auto()))
    }

    /// The entries of the menu at `depth`, each with the menu that it opened.
    fn draw_entries(&self, depth: usize, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let small = || {
            div()
                .text_size(theme.font_sizes.sm)
                .line_height(lines(window).1)
                .text_color(theme.colors.foreground_muted)
        };
        let hint = |text: &SharedString, value: Option<&SharedString>| {
            let cut = |text: &SharedString| div().min_w_0().truncate().child(text.clone());
            small()
                .px_3()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(cut(text))
                .children(value.map(cut))
        };
        let menu = self.path.menu(depth, &self.entries);
        let entries = menu.map(|(_, entries)| entries).unwrap_or_default();
        let is_sheet = self.is_sheet(window);
        let rows = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| match entry {
                Entry::Label(text) => small().px_3().pt_2().pb_1().child(text.clone()).into_any(),
                Entry::Separator => div()
                    .h(px(1.))
                    .my_1()
                    .bg(theme.colors.border_accent)
                    .into_any(),
                Entry::Hint(text, value) => hint(text, value.as_ref()).py_2().into_any(),
                Entry::Facts(facts) => div()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(facts.iter().map(|fact| {
                        let text = format!("{} {}", fact.label, fact.value);
                        hint(&fact.label, Some(&fact.value))
                            .named(fact.name.clone())
                            .role(Role::Label)
                            .aria_label(text)
                    }))
                    .into_any(),
                Entry::Row(row) => {
                    let is_active = self.active == Some(Active { depth, index });
                    let press = cx.listener(move |menu, _: &ClickEvent, window, cx| {
                        menu.press(depth, index, window, cx);
                    });
                    row.draw(is_active, window, cx).on_click(press).into_any()
                }
                Entry::Problem(name, text) => small()
                    .named(name.clone())
                    .role(Role::Label)
                    .aria_label(text.clone())
                    .px_3()
                    .py_2()
                    .child(div().truncate().child(text.clone()))
                    .into_any(),
                Entry::Content(content) => content.clone().into_any_element(),
                Entry::Item(item) => {
                    let row = self.draw_item(item, (depth, index), window, cx);
                    if is_sheet || matches!(item.does, Does::Act { .. }) {
                        return row.into_any();
                    }
                    let is_open = self.path.is_open(depth, &item.name);
                    let name = item.name.clone();
                    let tracks_mouse = item.can_be_pressed() && !Pointer::of(cx).is_finger();
                    div()
                        .named(Name::of(item.name.as_str(), "opener"))
                        .relative()
                        .when(tracks_mouse, |opener| {
                            opener.on_hover(cx.listener(move |menu, is_on: &bool, _, cx| {
                                if !*is_on {
                                    return menu.leave_soon(depth, cx);
                                }
                                let name = name.clone();
                                after_leaving(cx, move |menu, cx| menu.come_to(depth, name, cx));
                            }))
                        })
                        .child(row)
                        .children(is_open.then(|| {
                            let name = Name::of(self.name.as_str(), item.name.as_str());
                            beside_at(SUBMENU, self.draw_submenu(name, depth, window, cx))
                        }))
                        .into_any()
                }
            });
        div().flex().flex_col().children(rows)
    }

    fn draw_submenu(
        &self,
        name: Name,
        depth: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<A> {
        let content = self.draw_entries(depth + 1, window, cx);
        let tracks_mouse = !Pointer::of(cx).is_finger();
        let menu =
            self.surface(name, (None, None), content, window, cx)
                .when(tracks_mouse, |menu| {
                    menu.on_hover(cx.listener(move |menu, is_on: &bool, _, cx| match is_on {
                        true => after_leaving(cx, |menu, _| menu.closes_soon = None),
                        false => menu.leave_soon(depth, cx),
                    }))
                });
        coming(menu)
    }

    fn surface(
        &self,
        name: Name,
        (width, most): (Option<Pixels>, Option<Size<Pixels>>),
        content: Div,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let room = most_of_menu(window);
        let most = most.map_or(room, |most| most.min(&room));
        let menu = menu_frame(name, content, theme).max_h(most.height);
        match width {
            Some(width) => menu.w(width.min(most.width)),
            None => menu
                .min_w(self.least_width.min(most.width))
                .max_w(most.width),
        }
    }

    fn draw_in_sheet(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        if let Some(page) = &self.page {
            return div()
                .named(self.name.clone())
                .track_focus(self.opening.focus())
                .on_key_down(cx.listener(Self::hear_key_down))
                .on_action(cx.listener(Self::hear_escape))
                .size_full()
                .child(page.clone())
                .into_any_element();
        }
        let theme = cx.theme();
        let depth = self.path.len();
        let opener = self.path.menu(depth, &self.entries);
        let opener = opener.and_then(|(item, _)| item);
        let title = match opener {
            Some(item) => Some(item.label.clone()),
            None => self.title.clone().flatten(),
        };
        let back = opener.map(|_| {
            div()
                .named(BACK)
                .role(Role::Button)
                .aria_label("Back")
                .size(px(24.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(move |menu, _, _, cx| {
                    menu.active = None;
                    menu.close_submenu(depth - 1, cx);
                }))
                .child(
                    Icon::ChevronLeft
                        .draw(px(18.), Sizing::Touch)
                        .text_color(theme.colors.foreground_muted),
                )
        });
        let title = title.map(|title| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .pt_1()
                .pb_3()
                .children(back)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme.font_sizes.base)
                        .line_height(lines(window).0)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.colors.foreground)
                        .child(title),
                )
        });
        let below = window.insets().safe_area.bottom + px(4.);
        div()
            .named(self.name.clone())
            .role(Role::Menu)
            .track_focus(self.opening.focus())
            .on_key_down(cx.listener(Self::hear_key_down))
            .on_action(cx.listener(Self::hear_escape))
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(self.sheet.read(cx).scroll())
            .child(
                div()
                    .flex_none()
                    .pb(below)
                    .children(title)
                    .child(self.draw_entries(depth, window, cx).py_1()),
            )
            .into_any_element()
    }

    fn draw(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let content = self.draw_entries(0, window, cx);
        let (name, sizes) = (self.name.clone(), (self.width, self.most));
        let menu = self
            .surface(name, sizes, content, window, cx)
            .track_focus(self.opening.focus())
            .on_key_down(cx.listener(Self::hear_key_down))
            .on_action(cx.listener(Self::hear_escape));
        coming(menu).into_any_element()
    }
}

/// One movement of the mouse can leave something and come to something else, and GPUI may tell of
/// the latter first. This does what comes with it after all that comes with leaving.
fn after_leaving<A: 'static>(
    cx: &mut Context<Menu<A>>,
    act: impl FnOnce(&mut Menu<A>, &mut Context<Menu<A>>) + 'static,
) {
    let menu = cx.weak_entity();
    cx.defer(move |cx| {
        let _ = menu.update(cx, act);
    });
}

/// In every theme.
const DONE: Color = Color::hex(0x22_c5_5e);

/// Where a submenu goes, from the item that opens it.
const SUBMENU: Spot = Spot {
    side: Side::Right,
    align: Align::Start,
    distance: OVERLAP,
    margin: MENU_MARGIN,
    turns: true,
    uncounted: MENU_LINE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    On,
    Back,
    First,
    Last,
}

impl Step {
    /// The place after it, of `count` that go round in a ring.
    const fn from(self, now: Option<usize>, count: usize) -> Option<usize> {
        if count == 0 {
            return None;
        }
        Some(match (self, now) {
            (Self::First, _) | (Self::On, None) => 0,
            (Self::Last, _) | (Self::Back, None) => count - 1,
            (Self::On, Some(place)) => (place + 1) % count,
            (Self::Back, Some(place)) => (place + count - 1) % count,
        })
    }
}

impl<A: Clone + PartialEq + 'static> Render for Menu<A> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_sheet = self.is_sheet(window);
        if !self.is_open() && !(is_sheet && self.sheet.read(cx).is_shown()) {
            return Empty.into_any_element();
        }
        let own = cx.entity();
        let closing = own.clone();
        let close: Leave = Rc::new(move |window, cx| {
            closing.update(cx, |menu, cx| {
                menu.close(window, cx);
                !menu.is_open()
            })
        });
        if is_sheet {
            let name = Name::of(self.name.as_str(), "sheet");
            return panel(self.sheet.clone(), name, close, move |window, cx| {
                own.update(cx, |menu, cx| menu.draw_in_sheet(window, cx))
            })
            .into_any_element();
        }
        let by_right = close.clone();
        let name = Name::of(self.name.as_str(), "backdrop");
        let behind = backdrop(name, move |window, cx| {
            close(window, cx);
        });
        let behind = behind.on_mouse_down(MouseButton::Right, move |_, window, cx| {
            by_right(window, cx);
        });
        // From a point it always goes down and to the right.
        let opens = self.at.map_or(self.opens, |_| Opens::Below);
        let spot = menu_spot(opens, self.distance);
        over(spot, behind, move |_, window, cx| {
            own.update(cx, |menu, cx| menu.draw(window, cx))
        })
        .opened_at(self.at)
        .stays_at(self.first.clone())
        .into_any_element()
    }
}
