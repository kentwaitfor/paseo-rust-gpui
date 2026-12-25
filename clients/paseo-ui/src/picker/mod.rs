//! Picks one of several things, such as a mode, from a list that opens from a button. Paseo calls
//! it a combobox.
//!
//! ```ignore
//! let picker = cx.new(|cx| {
//!     Picker::new(names::MODES, "Mode", Opens::Above, cx)
//!         .least_width(px(260.))
//!         .search("Search modes...", Finds::InOrder)
//! });
//! picker.update(cx, |picker, cx| picker.show(choices, Some(current), cx));
//! cx.subscribe(&picker, |own, _, event, cx| match event { PickerEvent::Picked(mode) => …, _ => … });
//! // To draw it. The button stays highlighted while `picker.read(cx).is_open()`.
//! button.relative().on_click(…picker.toggle(window, cx)…).child(picker.clone())
//! ```

mod choices;

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, App, Bounds, Context, Div, Empty, Entity, EventEmitter, Focusable,
    FontFeatures, FontWeight, KeyDownEvent, Keystroke, Pixels, Role, ScrollHandle, SharedString,
    Stateful, Subscription, Window, div, px,
};

pub use self::choices::{Choice, Finds};
use crate::control::{Control, Ring};
use crate::floating::over;
use crate::font::{lines, reach};
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::overlay::Covered;
use crate::pointer::sizing;
pub use crate::popup::Opens;
use crate::popup::{INNER_RADIUS, IS_NATIVE, Opening, backdrop, frame, is_compact};
use crate::sheet::{Gone, Leave, Panel, Stops, header, panel};
use crate::shortcut::Keyboard;
use crate::text_field::{Kind, TextField, TextFieldEvent};
use crate::theme::{ActiveTheme, Theme, icon};

/// Paseo's name for the box of every picker.
pub const PICKER: Name = Name::new("combobox-desktop-container");
pub const NOTHING_FOUND: Name = Name::new("combobox-empty-text");

/// The same in a narrow window.
pub const PICKER_SHEET: Name = Name::new("combobox-sheet");
const SHEET: Name = Name::new("combobox-sheet-frame");
const BACKDROP: Name = Name::new("combobox-backdrop");
const LINE: Name = Name::new("combobox-pinned-separator");
/// It is no wider than this unless its button is.
const MOST_WIDTH: Pixels = px(400.);
const MOST_HEIGHT: Pixels = px(400.);
/// As parts of the window, in a narrow one.
const STOPS: Stops = Stops::Two(0.6, 0.9);
/// The size of text for which a page asks no other.
const BROWSER_SIZE: Pixels = px(16.);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerEvent<T> {
    Opened,
    /// It closes right after this.
    Picked(T),
    Closed,
}

/// What a choice drawn with [`Picker::draw_with`] has to show of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub is_chosen: bool,
    /// Return picks it.
    pub is_active: bool,
}

type Draw<T> = Rc<dyn Fn(&Choice<T>, Look, &Window, &App) -> AnyElement>;

type DrawIcon<T> = Rc<dyn Fn(&Choice<T>, &Window, &App) -> Option<AnyElement>>;

/// Somebody typed this into the search of a [`Picker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Searched(pub String);

struct Search {
    placeholder: SharedString,
    finds: Finds,
}

/// The field while the picker is open. It starts empty each time.
struct Searching {
    field: Entity<TextField>,
    _changed: Subscription,
}

/// Make it a child of its button, whose place it needs. The button has to be `relative`.
pub struct Picker<T> {
    name: Name,
    title: SharedString,
    opens: Opens,
    least_width: Option<Pixels>,
    search: Option<Search>,
    nothing_found: SharedString,
    draw_choice: Option<Draw<T>>,
    draw_icon: Option<DrawIcon<T>>,
    /// It is as high as this, whatever is in it.
    height: Option<Pixels>,
    /// Below the search.
    toolbar: Option<AnyView>,
    choices: Vec<Choice<T>>,
    chosen: Option<T>,
    /// The numbers of the choices that are in the list now.
    shown: Vec<usize>,
    /// The place in `shown` that Return picks.
    active: Option<usize>,
    searching: Option<Searching>,
    scroll: ScrollHandle,
    opening: Opening,
    /// In a narrow window it is in this.
    sheet: Entity<Panel>,
    has_header: bool,
    /// It stays open after a pick.
    stays_open: bool,
    /// Nothing can be picked meanwhile.
    is_busy: bool,
    /// The choices are still those of an earlier search.
    is_searching: bool,
    /// Below the list.
    footer: Option<AnyView>,
    _sheet: [Subscription; 2],
}

impl<T: 'static> EventEmitter<PickerEvent<T>> for Picker<T> {}
impl<T: 'static> EventEmitter<Searched> for Picker<T> {}

impl<T: Clone + PartialEq + 'static> Picker<T> {
    /// `title` is what a screen reader calls it, and what is above the list on a phone.
    pub fn new(
        name: Name,
        title: impl Into<SharedString>,
        opens: Opens,
        cx: &mut Context<Self>,
    ) -> Self {
        let sheet = cx.new(|cx| Panel::new(STOPS, cx));
        Self {
            _sheet: [
                cx.observe(&sheet, |_, _, cx| cx.notify()),
                cx.subscribe(&sheet, |own, _, _: &Gone, _| {
                    if !own.is_open() {
                        own.searching = None;
                    }
                }),
            ],
            sheet,
            has_header: false,
            stays_open: false,
            is_busy: false,
            is_searching: false,
            footer: None,
            name,
            title: title.into(),
            opens,
            least_width: None,
            search: None,
            nothing_found: "No options match your search.".into(),
            draw_choice: None,
            draw_icon: None,
            height: None,
            toolbar: None,
            choices: Vec::new(),
            chosen: None,
            shown: Vec::new(),
            active: None,
            searching: None,
            scroll: ScrollHandle::new(),
            opening: Opening::new(cx),
        }
    }

    /// It is at least as wide as its button in any case.
    #[must_use]
    pub fn least_width(mut self, width: Pixels) -> Self {
        self.least_width = Some(width);
        self
    }

    #[must_use]
    pub fn search(mut self, placeholder: impl Into<SharedString>, finds: Finds) -> Self {
        self.search = Some(Search {
            placeholder: placeholder.into(),
            finds,
        });
        self
    }

    /// What it says when a search finds nothing.
    #[must_use]
    pub fn nothing_found(mut self, text: impl Into<SharedString>) -> Self {
        self.nothing_found = text.into();
        self
    }

    /// Draws the choices in another way, with all of their space. The picker only listens to them.
    #[must_use]
    pub fn draw_with(
        mut self,
        draw: impl Fn(&Choice<T>, Look, &Window, &App) -> AnyElement + 'static,
    ) -> Self {
        self.draw_choice = Some(Rc::new(draw));
        self
    }

    /// Draws the icons of choices that need more than an [`Icon`].
    #[must_use]
    pub fn draw_icons_with(
        mut self,
        draw: impl Fn(&Choice<T>, &Window, &App) -> Option<AnyElement> + 'static,
    ) -> Self {
        self.draw_icon = Some(Rc::new(draw));
        self
    }

    /// It keeps this height where the window has room for it, but not in a sheet.
    #[must_use]
    pub const fn height(mut self, height: Pixels) -> Self {
        self.height = Some(height);
        self
    }

    /// Something between the search and the list, such as a choice between two lists.
    #[must_use]
    pub fn toolbar(mut self, toolbar: impl Into<AnyView>) -> Self {
        self.toolbar = Some(toolbar.into());
        self
    }

    /// In a narrow window, its title gets the header of a settings page: with a button that closes
    /// it, and without a search that is [`Finds::BestFirst`].
    #[must_use]
    pub const fn with_header(mut self) -> Self {
        self.has_header = true;
        self
    }

    /// Whoever hears of a pick closes it.
    #[must_use]
    pub const fn stays_open(mut self) -> Self {
        self.stays_open = true;
        self
    }

    /// While something happens with what was picked, nothing else can be.
    pub fn set_busy(&mut self, is_busy: bool, cx: &mut Context<Self>) {
        self.is_busy = is_busy;
        cx.notify();
    }

    /// While somebody else searches, Return picks nothing by itself.
    pub fn set_searching(&mut self, is_searching: bool, cx: &mut Context<Self>) {
        if self.is_searching != is_searching {
            self.is_searching = is_searching;
            self.find(cx);
        }
    }

    pub fn set_nothing_found(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.nothing_found = text.into();
        cx.notify();
    }

    /// Something below the list, behind a line.
    pub fn set_footer(&mut self, footer: Option<AnyView>, cx: &mut Context<Self>) {
        self.footer = footer;
        cx.notify();
    }

    /// Calls it something else.
    pub fn set_title(&mut self, title: impl Into<SharedString>) {
        self.title = title.into();
    }

    /// Adds or removes the search the next time it opens, for a list that can be short.
    pub fn set_search(&mut self, search: Option<(SharedString, Finds)>) {
        self.search = search.map(|(placeholder, finds)| Search { placeholder, finds });
    }

    /// Also while it is open.
    pub fn set_placeholder(&mut self, placeholder: &'static str, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.placeholder = placeholder.into();
        }
        if let Some(searching) = &self.searching {
            let show = |field: &mut TextField, cx: &mut Context<TextField>| {
                field.set_placeholder(placeholder, cx);
            };
            searching.field.update(cx, show);
        }
    }

    /// What can be picked, and what is picked now. It can be called while the list is open.
    pub fn show(&mut self, choices: Vec<Choice<T>>, chosen: Option<T>, cx: &mut Context<Self>) {
        if self.choices != choices || self.chosen != chosen {
            self.choices = choices;
            self.chosen = chosen;
            self.find(cx);
        }
    }

    pub fn is_open(&self) -> bool {
        self.opening.is_open()
    }

    pub fn chosen(&self) -> Option<&Choice<T>> {
        let chosen = self.chosen.as_ref()?;
        self.choices.iter().find(|choice| choice.value == *chosen)
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.opening.open(window, cx) {
            return;
        }
        self.opening
            .closes_with(cx.observe_global_in::<Covered>(window, Self::close));
        self.scroll = ScrollHandle::new();
        self.searching = self.search.as_ref().map(|search| {
            let own = cx.weak_entity();
            let name = Name::of(self.name.as_str(), "search");
            let placeholder = search.placeholder.clone();
            let field = cx.new(|cx| {
                let label = placeholder.clone();
                let field = TextField::new(name, label, Kind::Line, window, cx);
                let mut field = field.clear_placeholder();
                field.set_placeholder(placeholder, cx);
                field.on_key(move |key, window, cx| {
                    let hear = own.update(cx, |own, cx| own.hear_key(key, window, cx));
                    hear.unwrap_or(false)
                })
            });
            // It would bring up the keyboard of a phone.
            if !is_compact(window) {
                field.read(cx).focus_handle(cx).focus(window, cx);
            }
            Searching {
                _changed: cx.subscribe(&field, |own, _, event, cx| {
                    if *event == TextFieldEvent::Changed {
                        own.find(cx);
                        if let Some(searching) = &own.searching {
                            cx.emit(Searched(searching.field.read(cx).text().to_owned()));
                        }
                    }
                }),
                field,
            }
        });
        self.find(cx);
        if IS_NATIVE && is_compact(window) {
            self.active = None;
        }
        let scroll = self.scroll.clone();
        self.sheet.update(cx, |sheet, cx| sheet.open(scroll, cx));
        cx.emit(PickerEvent::Opened);
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opening.close(window, cx) {
            if is_compact(window) {
                self.sheet.update(cx, Panel::close);
            } else {
                self.sheet.update(cx, Panel::hide);
                self.searching = None;
            }
            cx.emit(PickerEvent::Closed);
            cx.notify();
        }
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.close(window, cx);
        } else {
            self.open(window, cx);
        }
    }

    /// Fills the list again.
    fn find(&mut self, cx: &mut Context<Self>) {
        let text = match &self.searching {
            Some(searching) => searching.field.read(cx).text(),
            None => "",
        };
        let finds = self
            .search
            .as_ref()
            .map_or(Finds::InOrder, |search| search.finds);
        self.shown = finds.among(&self.choices, text);
        let is_ranked = finds != Finds::InOrder && !text.trim().is_empty();
        let chosen = self.shown.iter().position(|index| self.is_chosen(*index));
        let first = (!self.shown.is_empty()).then_some(0);
        let active = chosen.filter(|_| !is_ranked).or(first);
        self.go(active.filter(|_| !self.is_searching));
        cx.notify();
    }

    fn is_chosen(&self, index: usize) -> bool {
        Some(&self.choices[index].value) == self.chosen.as_ref()
    }

    fn go(&mut self, to: Option<usize>) {
        self.active = to;
        if let Some(place) = to {
            // The line is in the list too.
            let line = self.line_at().is_some_and(|line| line <= place);
            self.scroll.scroll_to_item(place + usize::from(line));
        }
    }

    /// The place of the first choice that is not pinned, if there is a line above it.
    fn line_at(&self) -> Option<usize> {
        let is_pinned = |index: usize| self.choices[index].is_pinned;
        let mut pairs = self.shown.windows(2);
        let last_above = pairs.position(|pair| is_pinned(pair[0]) != is_pinned(pair[1]))?;
        Some(last_above + 1)
    }

    fn pick(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        if let Some(index) = self.shown.get(place) {
            cx.emit(PickerEvent::Picked(self.choices[*index].value.clone()));
            if !self.stays_open {
                self.close(window, cx);
            }
        }
    }

    /// True if the key was for the list.
    fn hear_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let count = self.shown.len();
        match key.key.as_str() {
            "escape" => self.close(window, cx),
            // Nothing else in the list can have the keyboard.
            "tab" => {}
            "up" | "down" if count == 0 => {}
            "down" => self.go(Some(self.active.map_or(0, |place| (place + 1) % count))),
            "up" => {
                let place = self.active.unwrap_or(0);
                self.go(Some((place + count - 1) % count));
            }
            "enter" => match self.active {
                Some(place) => self.pick(place, window, cx),
                None => return false,
            },
            _ => return false,
        }
        cx.notify();
        true
    }

    fn draw_search(&self, window: &Window, cx: &App) -> Option<Div> {
        let field = self.searching.as_ref()?.field.clone();
        let theme = cx.theme();
        let glyph = match sizing(window, cx) {
            Sizing::Pointer => icon::MD,
            Sizing::Touch => icon::TOUCH_MD,
        };
        // Paseo has two of them.
        let row = match self.search.as_ref()?.finds {
            Finds::BestFirst | Finds::Elsewhere => div()
                .px_3()
                .bg(theme.colors.surface1)
                .child(search_field(field, glyph, px(12.), window, cx)),
            Finds::InOrder => {
                div()
                    .px_3()
                    .py_2()
                    .child(search_field(field, icon::SM, px(8.), window, cx))
            }
        };
        let row = row.flex_none().border_b_1();
        Some(row.border_color(theme.colors.border))
    }

    /// What is above the list in a sheet.
    fn draw_title(&self, leave: Leave, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let (line, _) = lines(window);
        let title = div()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(line)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.colors.foreground)
            .child(self.title.clone());
        let finds = self.search.as_ref().map(|search| search.finds);
        if !self.has_header && finds != Some(Finds::InOrder) {
            let search = self.draw_search(window, cx);
            return div()
                .flex_none()
                .child(div().px_6().pb_2().child(title))
                .children(search.map(|search| search.when(IS_NATIVE, |row| row.mx_1())));
        }
        let field = self
            .searching
            .as_ref()
            .map(|searching| searching.field.clone());
        let search = field
            .filter(|_| finds == Some(Finds::InOrder))
            .map(|field| {
                div()
                    .px_6()
                    .pb_3()
                    .child(search_field(field, icon::MD, px(8.), window, cx))
            });
        let close = Box::new(
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                leave(window, cx);
            },
        );
        header(
            self.title.clone(),
            None,
            close,
            sizing(window, cx),
            window,
            cx,
        )
        .children(search)
    }

    fn draw_choice(&self, place: usize, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let colors = &theme.colors;
        let index = self.shown[place];
        let choice = &self.choices[index];
        let is_chosen = self.is_chosen(index);
        let is_marked = is_chosen || choice.is_checked;
        let is_active = self.active == Some(place);
        let own_name = || Name::of(self.name.as_str(), format!("option-{index}"));
        let row = div()
            .named(choice.name.clone().unwrap_or_else(own_name))
            .role(Role::ListBoxOption)
            .aria_label(choice.spoken.as_ref().unwrap_or(&choice.label).clone())
            .aria_selected(is_marked)
            .when(is_active, |row| row.aria_active_descendant())
            .flex_none()
            .cursor_pointer()
            .on_click(cx.listener(move |own, _, window, cx| own.pick(place, window, cx)));
        if let Some(draw) = &self.draw_choice {
            let look = Look {
                is_chosen,
                is_active,
            };
            return row.child(draw(choice, look, window, cx));
        }
        let (hovered, pressed) = (colors.surface_hover, colors.surface_selected);
        let row = around(row, sizing).map(|row| {
            if is_active {
                row.bg(pressed)
            } else {
                row.hover(move |row| row.bg(hovered))
                    .active(move |row| row.bg(pressed))
            }
        });
        let draw_icon = self.draw_icon.as_ref();
        let icon = draw_icon.and_then(|draw| draw(choice, window, cx));
        row.when(self.is_busy, |row| row.opacity(0.55))
            .children(content(choice, icon, is_marked, sizing, window, cx))
    }

    fn draw_list(&self, in_sheet: bool, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let line_at = self.line_at();
        let list = div()
            .named(Name::of(self.name.as_str(), "list"))
            .min_h_0()
            .flex()
            .flex_col()
            .map(|list| {
                if in_sheet && !IS_NATIVE {
                    // There, the original's page has no space around them.
                    list.flex_1()
                } else if in_sheet {
                    list.flex_1().pt_1().px_2().pb_8()
                } else {
                    list.py_1()
                }
            })
            .overflow_y_scroll()
            .track_scroll(&self.scroll);
        if self.shown.is_empty() {
            // Below a search, Paseo's page puts this into a line of its own larger size, and what is
            // around the text takes no room.
            let size = theme.font_sizes.base;
            let (own_above, _) = reach(size, window);
            let (above, below) = reach(BROWSER_SIZE, window);
            let nothing = div()
                .named(NOTHING_FOUND)
                .px_3()
                .map(|text| {
                    if self.searching.is_some() {
                        text.h(above + below).pt(above - own_above)
                    } else {
                        text.py_2()
                    }
                })
                .text_size(size)
                .line_height(lines(window).0)
                .text_color(theme.colors.foreground_muted)
                .child(self.nothing_found.clone());
            return list.child(nothing);
        }
        (0..self.shown.len()).fold(list, |list, place| {
            let line = (line_at == Some(place)).then(|| {
                div()
                    .named(LINE)
                    .flex_none()
                    .h(px(1.))
                    .my_1()
                    .bg(theme.colors.border_accent)
            });
            list.children(line)
                .child(self.draw_choice(place, window, cx))
        })
    }

    fn draw_toolbar(&self, theme: &Theme) -> Option<Div> {
        let toolbar = div()
            .flex_none()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(theme.colors.border)
            .when(IS_NATIVE, |row| row.mx_1());
        Some(toolbar.child(self.toolbar.clone()?))
    }

    fn draw_footer(&self, theme: &Theme) -> Option<Div> {
        let footer = div().flex_none().border_t_1();
        let footer = footer.border_color(theme.colors.border);
        Some(footer.child(self.footer.clone()?))
    }

    fn draw_in_sheet(&self, leave: Leave, window: &Window, cx: &Context<Self>) -> AnyElement {
        let below = window.insets().safe_area.bottom - window.insets().ime.bottom;
        div()
            .named(PICKER_SHEET)
            .role(Role::ListBox)
            .aria_label(self.title.clone())
            .track_focus(self.opening.focus())
            .size_full()
            .pb(below.max(px(0.)))
            .flex()
            .flex_col()
            .on_key_down(cx.listener(Self::hear_key_down))
            .child(self.draw_title(leave, window, cx))
            .children(self.draw_toolbar(cx.theme()))
            .child(self.draw_list(true, window, cx))
            .children(self.draw_footer(cx.theme()))
            .into_any_element()
    }

    fn hear_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.hear_key(&event.keystroke, window, cx) {
            cx.stop_propagation();
        }
    }

    fn draw(&self, button: Bounds<Pixels>, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let room = self.opens.spot().room(button, window.viewport_size());
        let search = self.draw_search(window, cx);
        let search = search.map(|row| row.rounded_t(INNER_RADIUS));
        let least = self.least_width.unwrap_or_default().max(button.size.width);
        frame(PICKER, theme.colors.surface0, theme)
            .role(Role::ListBox)
            .aria_label(self.title.clone())
            .track_focus(self.opening.focus())
            .min_w(least)
            .max_w(least.max(MOST_WIDTH))
            .max_h(room.min(self.height.unwrap_or(MOST_HEIGHT)))
            .when_some(self.height, |frame, height| frame.h(room.min(height)))
            .on_key_down(cx.listener(Self::hear_key_down))
            .children(search)
            .children(self.draw_toolbar(theme))
            .child(self.draw_list(false, window, cx))
            .children(self.draw_footer(theme))
            .into_any_element()
    }
}

/// The frame of a row with a choice.
fn around<R: Styled + FluentBuilder>(row: R, sizing: Sizing) -> R {
    row.flex()
        .items_center()
        .min_h(match sizing {
            Sizing::Pointer => px(36.),
            Sizing::Touch => px(44.),
        })
        .gap_2()
        .px_3()
        .py_2()
        .when(IS_NATIVE, |row| row.mx_1().mb_1())
}

/// What is in a row: the icon, the texts and the mark of the choice that is taken. `drawn` is an icon
/// in place of its own.
fn content<T>(
    choice: &Choice<T>,
    drawn: Option<AnyElement>,
    is_chosen: bool,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = cx.theme();
    let colors = &theme.colors;
    let (line, small_line) = lines(window);
    let glyph = match sizing {
        Sizing::Pointer => icon::MD,
        Sizing::Touch => icon::TOUCH_MD,
    };
    let slot = || div().flex_none().w(glyph).flex().justify_center();
    let slot_of = |icon: Icon, size, color| {
        let icon = icon.draw(size, sizing).text_color(color);
        slot().child(icon).into_any_element()
    };
    let numbers = || FontFeatures(Arc::new(vec![("tnum".into(), 1)]));
    let prefix = choice.prefix.clone().map(|prefix| {
        div()
            .flex_none()
            .text_size(theme.font_sizes.base)
            .line_height(line)
            .font_features(numbers())
            .text_color(colors.foreground_muted)
            .child(prefix)
    });
    let has_prefix = prefix.is_some();
    let label = div()
        .map(|label| {
            if has_prefix {
                label.min_w_0()
            } else {
                label.flex_none().max_w_full()
            }
        })
        .truncate()
        .text_size(theme.font_sizes.base)
        .line_height(line)
        .text_color(colors.foreground)
        .child(choice.label.clone());
    let description = choice.description.clone().map(|description| {
        div()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.sm)
            .line_height(small_line)
            .text_color(colors.foreground_muted)
            .child(description)
    });
    let is_in_line = has_prefix || description.is_some();
    let texts = div()
        .flex_1()
        .min_w_0()
        .when(is_in_line, |row| row.flex().items_baseline().gap_2())
        .children(prefix)
        .child(label)
        .children(description);
    let (size, color) = if choice.has_quiet_icon {
        (icon::SM, colors.foreground_muted)
    } else if choice.has_muted_icon {
        (glyph, colors.foreground_muted)
    } else {
        (glyph, colors.foreground)
    };
    let drawn = drawn.map(|icon| slot().child(icon).into_any_element());
    let icon = drawn.or_else(|| choice.icon.map(|icon| slot_of(icon, size, color)));
    let mark = is_chosen.then(|| slot_of(Icon::Check, glyph, colors.foreground_muted));
    let note = choice.note.clone().map(|note| {
        div()
            .text_size(theme.font_sizes.sm)
            .line_height(small_line)
            .font_features(numbers())
            .text_color(colors.foreground_muted)
            .child(note)
    });
    let keys = choice.shortcut;
    let keys = keys.map(|keys| keys.badge(Keyboard::of(cx), small_line, theme));
    let mark = if note.is_some() || keys.is_some() {
        // The mark has its place there also if there is none.
        let mark = mark.unwrap_or_else(|| slot().into_any_element());
        let end = div().flex_none().flex().items_center().gap_1().child(mark);
        Some(end.children(note).children(keys).into_any_element())
    } else {
        mark
    };
    let texts = texts.into_any_element();
    icon.into_iter().chain([texts]).chain(mark).collect()
}

/// The row of a choice outside of a picker, that looks as in one.
pub fn choice_button<T>(
    name: Name,
    choice: &Choice<T>,
    is_chosen: bool,
    window: &Window,
    cx: &App,
) -> Control {
    let sizing = sizing(window, cx);
    let colors = &cx.theme().colors;
    let (hovered, pressed) = (colors.surface_hover, colors.surface_selected);
    let row = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(choice.label.clone());
    let row = around(row, sizing)
        .hover(move |row| row.bg(hovered))
        .active(move |row| row.bg(pressed))
        .children(content(
            choice,
            None,
            is_chosen || choice.is_checked,
            sizing,
            window,
            cx,
        ));
    Control::new(name, row, Ring::Inside(px(0.)))
}

/// The icon and the text of a search.
fn search_field(
    field: Entity<TextField>,
    glyph: Pixels,
    above: Pixels,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            Icon::Search
                .draw(glyph, sizing(window, cx))
                .text_color(theme.colors.foreground_muted),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .py(above)
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.foreground)
                .child(field),
        )
}

impl<T: Clone + PartialEq + 'static> Render for Picker<T> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_compact = is_compact(window);
        if !self.is_open() && !(is_compact && self.sheet.read(cx).is_shown()) {
            return Empty.into_any_element();
        }
        let own = cx.entity();
        let closing = own.clone();
        let close = move |window: &mut Window, cx: &mut App| {
            closing.update(cx, |own, cx| own.close(window, cx));
        };
        if is_compact {
            let leave: Leave = Rc::new(move |window, cx| {
                close(window, cx);
                true
            });
            let from_button = leave.clone();
            return panel(self.sheet.clone(), SHEET, leave, move |window, cx| {
                own.update(cx, |own, cx| {
                    own.draw_in_sheet(from_button.clone(), window, cx)
                })
            })
            .into_any_element();
        }
        let behind = backdrop(BACKDROP, close);
        over(self.opens.spot(), behind, move |button, window, cx| {
            own.update(cx, |own, cx| own.draw(button, window, cx))
        })
        .into_any_element()
    }
}
