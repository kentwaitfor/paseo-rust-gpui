//! What a menu holds.

use std::sync::Arc;

use gpui::{AnyView, Pixels, SharedString};

use crate::color::Color;
use crate::content::Bitmap;
use crate::host_icon::Reach;
use crate::icon::Icon;
use crate::menu::row::Row;
use crate::names::Name;
use crate::shortcuts::KeyHint;
use crate::theme::icon;

/// `A` is what a person can choose, such as one of the actions of a screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry<A> {
    Item(Box<Item<A>>),
    /// One that draws itself.
    Row(Row<A>),
    /// Above the items that belong together.
    Label(SharedString),
    Separator,
    /// Something to read, with a value at the end of its line if there is one.
    Hint(SharedString, Option<SharedString>),
    /// Lines like hints, close to each other.
    Facts(Vec<Fact>),
    /// Why something did not work.
    Problem(Name, SharedString),
    /// Something of its own, such as a field to write in. It has the keyboard first, so tell the
    /// menu what it does not need: see [`Menu::hear_from_content`](super::Menu::hear_from_content).
    Content(AnyView),
}

/// What something is called, and what is known of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    pub name: Name,
    pub label: SharedString,
    pub value: SharedString,
}

impl<A> From<Item<A>> for Entry<A> {
    fn from(item: Item<A>) -> Self {
        Self::Item(Box::new(item))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item<A> {
    pub(super) name: Name,
    pub(super) label: SharedString,
    pub(super) code: Option<SharedString>,
    pub(super) does: Does<A>,
    pub(super) description: Option<SharedString>,
    pub(super) front: Option<Front>,
    pub(super) has_room_for_icon: bool,
    pub(super) has_bright_icon: bool,
    pub(super) mark: Mark,
    pub(super) shortcut: Option<KeyHint>,
    pub(super) hint: Option<SharedString>,
    pub(super) tooltip: Option<SharedString>,
    pub(super) tag: Option<(SharedString, Color)>,
    pub(super) icon_at_end: Option<Icon>,
    /// What its submenu holds if it is still open after the item stopped having one.
    pub(super) left_open: Option<Vec<Entry<A>>>,
    pub(super) status: Status,
    pub(super) is_disabled: bool,
    pub(super) is_muted: bool,
    pub(super) is_destructive: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Does<A> {
    Act {
        action: A,
        stays_open: bool,
    },
    Open {
        entries: Vec<Entry<A>>,
        value: Option<SharedString>,
        has_dot: bool,
        on_hover: bool,
    },
}

/// What stands before the label.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Front {
    /// Muted, if it has no color.
    Icon(Icon, Pixels, Option<Color>),
    /// The text of an SVG.
    Drawing(SharedString, Pixels),
    Swatch(Option<Color>),
    /// By its key and letter.
    Project(String, Option<String>),
    /// As large as an icon.
    Picture(Arc<Bitmap>),
    Dot(Color),
    Host(Icon, Reach),
}

/// Whether an item is chosen, for one that can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    None,
    AtEnd(bool),
    InFront(bool),
}

impl Mark {
    pub(super) const fn is_set(self) -> Option<bool> {
        match self {
            Self::None => None,
            Self::AtEnd(is_set) | Self::InFront(is_set) => Some(is_set),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum Status {
    #[default]
    Idle,
    Pending(SharedString),
    Done(SharedString),
}

impl<A> Item<A> {
    pub fn new(name: Name, label: impl Into<SharedString>, action: A) -> Self {
        let does = Does::Act {
            action,
            stays_open: false,
        };
        Self::with(name, label.into(), does)
    }

    /// Opens another menu beside this one, or in its place in a sheet.
    pub fn submenu(name: Name, label: impl Into<SharedString>, entries: Vec<Entry<A>>) -> Self {
        let does = Does::Open {
            entries,
            value: None,
            has_dot: false,
            on_hover: true,
        };
        Self::with(name, label.into(), does)
    }

    const fn with(name: Name, label: SharedString, does: Does<A>) -> Self {
        Self {
            name,
            label,
            code: None,
            does,
            description: None,
            front: None,
            has_room_for_icon: false,
            has_bright_icon: false,
            mark: Mark::None,
            shortcut: None,
            hint: None,
            tooltip: None,
            tag: None,
            icon_at_end: None,
            left_open: None,
            status: Status::Idle,
            is_disabled: false,
            is_muted: false,
            is_destructive: false,
        }
    }

    #[must_use]
    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// A command, right after the label on the same line.
    #[must_use]
    pub fn code(mut self, text: impl Into<SharedString>) -> Self {
        self.code = Some(text.into());
        self
    }

    #[must_use]
    pub fn icon(self, icon: Icon) -> Self {
        self.icon_of(icon, icon::MD)
    }

    /// A dot of this color in place of an icon, for what is known by its color.
    #[must_use]
    pub fn colored(mut self, color: Color) -> Self {
        self.front = Some(Front::Dot(color));
        self
    }

    /// Paseo draws some of them smaller than others.
    #[must_use]
    pub fn icon_of(mut self, icon: Icon, size: Pixels) -> Self {
        self.front = Some(Front::Icon(icon, size, None));
        self
    }

    /// An icon that has a color of its own.
    #[must_use]
    pub fn colored_icon(mut self, icon: Icon, size: Pixels, color: Color) -> Self {
        self.front = Some(Front::Icon(icon, size, Some(color)));
        self
    }

    /// In place of an icon, the text of an SVG that keeps its own colors.
    #[must_use]
    pub fn drawing(mut self, text: impl Into<SharedString>, size: Pixels) -> Self {
        self.front = Some(Front::Drawing(text.into(), size));
        self
    }

    /// A disc in this color, or an empty one.
    #[must_use]
    pub fn swatch(mut self, color: Option<Color>) -> Self {
        self.front = Some(Front::Swatch(color));
        self
    }

    /// The picture of a project, as in [`project_tile`](crate::project_tile::project_tile).
    #[must_use]
    pub fn project(mut self, key: &str, initial: Option<String>) -> Self {
        self.front = Some(Front::Project(key.into(), initial));
        self
    }

    /// In place of an icon, such as a logo in its own colors.
    #[must_use]
    pub fn picture(mut self, picture: Arc<Bitmap>) -> Self {
        self.front = Some(Front::Picture(picture));
        self
    }

    /// The machine of a daemon, with a dot that tells whether it can be reached.
    #[must_use]
    pub fn host(mut self, machine: Icon, reach: Reach) -> Self {
        self.front = Some(Front::Host(machine, reach));
        self
    }

    /// The icon has the color of the text, and not a paler one.
    #[must_use]
    pub const fn bright_icon(mut self) -> Self {
        self.has_bright_icon = true;
        self
    }

    /// Its label starts where that of an item with an icon does.
    #[must_use]
    pub const fn room_for_icon(mut self) -> Self {
        self.has_room_for_icon = true;
        self
    }

    /// A check mark at the end if it is chosen.
    #[must_use]
    pub const fn chosen(mut self, is_chosen: bool) -> Self {
        self.mark = Mark::AtEnd(is_chosen);
        self
    }

    /// A check mark in front if it is chosen, and room for one if it is not.
    #[must_use]
    pub const fn chosen_in_front(mut self, is_chosen: bool) -> Self {
        self.mark = Mark::InFront(is_chosen);
        self
    }

    /// The keys that do the same, at the end in place of a check mark.
    #[must_use]
    pub fn shortcut(mut self, shortcut: impl Into<KeyHint>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// A few small letters at the end, such as the start of an ID.
    #[must_use]
    pub fn hint(mut self, text: impl Into<SharedString>) -> Self {
        self.hint = Some(text.into());
        self
    }

    /// What it does, in more words. It comes beside the menu once the mouse rests on it for a moment.
    #[must_use]
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// A small label at the end, such as how a program ended.
    #[must_use]
    pub fn tag(mut self, text: impl Into<SharedString>, color: Color) -> Self {
        self.tag = Some((text.into(), color));
        self
    }

    /// Shows what a press does, after everything else.
    #[must_use]
    pub const fn icon_at_end(mut self, icon: Icon) -> Self {
        self.icon_at_end = Some(icon);
        self
    }

    /// For an item that had a submenu before. This takes the place of it if it is open.
    #[must_use]
    pub fn left_open(mut self, entries: Vec<Entry<A>>) -> Self {
        self.left_open = Some(entries);
        self
    }

    /// The menu stays open after it, as for something that can be on or off.
    #[must_use]
    pub fn stays_open(mut self) -> Self {
        if let Does::Act { stays_open, .. } = &mut self.does {
            *stays_open = true;
        }
        self
    }

    /// What a submenu is about is this now.
    #[must_use]
    pub fn value(mut self, text: impl Into<SharedString>) -> Self {
        if let Does::Open { value, .. } = &mut self.does {
            *value = Some(text.into());
        }
        self
    }

    /// A dot tells that something in the submenu is not as usual.
    #[must_use]
    pub fn dot(mut self, shows: bool) -> Self {
        if let Does::Open { has_dot, .. } = &mut self.does {
            *has_dot = shows;
        }
        self
    }

    /// The submenu opens and closes only with a press, for one in which a person writes.
    #[must_use]
    pub fn only_by_press(mut self) -> Self {
        if let Does::Open { on_hover, .. } = &mut self.does {
            *on_hover = false;
        }
        self
    }

    #[must_use]
    pub const fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    #[must_use]
    pub const fn muted(mut self) -> Self {
        self.is_muted = true;
        self
    }

    /// It takes something away for good.
    #[must_use]
    pub const fn destructive(mut self) -> Self {
        self.is_destructive = true;
        self
    }

    /// It is being done, and says this meanwhile.
    #[must_use]
    pub fn pending(mut self, label: impl Into<SharedString>) -> Self {
        self.status = Status::Pending(label.into());
        self
    }

    /// It has just been done, and says this.
    #[must_use]
    pub fn done(mut self, label: impl Into<SharedString>) -> Self {
        self.status = Status::Done(label.into());
        self
    }

    #[cfg(test)]
    pub(crate) fn action(&self) -> Option<&A> {
        match &self.does {
            Does::Act { action, .. } => Some(action),
            Does::Open { .. } => None,
        }
    }

    pub(super) fn can_be_pressed(&self) -> bool {
        !self.is_disabled && self.status == Status::Idle
    }
}

/// The item that opened a menu, if it is not the first one, and what is in it.
pub(super) type Opened<'a, A> = (Option<&'a Item<A>>, &'a [Entry<A>]);

/// The menus that are open, from the first one on. Each is a submenu of the one before.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Path(Vec<Name>);

impl Path {
    pub(super) const fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn is_open(&self, depth: usize, name: &Name) -> bool {
        self.0.get(depth) == Some(name)
    }

    /// Opens a submenu of the menu at `depth`, in place of another one. False if it was open.
    pub(super) fn open(&mut self, depth: usize, name: Name) -> bool {
        if self.is_open(depth, &name) {
            return false;
        }
        self.close(depth);
        self.0.push(name);
        true
    }

    /// Closes the submenu of the menu at `depth`, and all that it opened.
    pub(super) fn close(&mut self, depth: usize) {
        self.0.truncate(depth);
    }

    /// What the menu at `depth` holds, and the item that opened it.
    pub(super) fn menu<'a, A>(
        &self,
        depth: usize,
        entries: &'a [Entry<A>],
    ) -> Option<Opened<'a, A>> {
        let mut menu = (None, entries);
        for name in self.0.get(..depth)? {
            menu = menu.1.iter().find_map(|entry| match entry {
                Entry::Item(item) if item.name == *name => match &item.does {
                    Does::Open { entries, .. } => Some((Some(&**item), entries.as_slice())),
                    Does::Act { .. } => {
                        let entries = item.left_open.as_deref();
                        entries.map(|entries| (Some(&**item), entries))
                    }
                },
                _ => None,
            })?;
        }
        Some(menu)
    }

    /// Closes what is not in the menu any more.
    pub(super) fn prune<A>(&mut self, entries: &[Entry<A>]) {
        while self.menu(self.len(), entries).is_none() {
            self.0.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: Name = Name::new("first");
    const SECOND: Name = Name::new("second");
    const DEEP: Name = Name::new("deep");

    fn entries() -> Vec<Entry<u8>> {
        let deep = Item::submenu(
            DEEP,
            "Deep",
            vec![Item::new(Name::new("end"), "End", 1).into()],
        );
        vec![
            Item::submenu(FIRST, "First", vec![deep.into()]).into(),
            Entry::Separator,
            Item::submenu(SECOND, "Second", vec![]).into(),
        ]
    }

    #[test]
    fn a_submenu_takes_the_place_of_its_neighbor() {
        let mut path = Path::default();
        assert!(path.open(0, FIRST));
        assert!(path.open(1, DEEP));
        assert!(!path.open(0, FIRST), "it stays as it is");
        assert_eq!(path.len(), 2);
        assert!(path.open(0, SECOND));
        assert_eq!(path.len(), 1);
        path.close(3);
        assert_eq!(path.len(), 1);
    }

    #[test]
    fn what_is_gone_closes_with_all_that_it_opened() {
        let mut entries = entries();
        let mut path = Path::default();
        path.open(0, FIRST);
        path.open(1, DEEP);
        let (opener, held) = path.menu(2, &entries).expect("it is there");
        assert_eq!(opener.map(|item| &item.name), Some(&DEEP));
        assert_eq!(held.len(), 1);
        path.prune(&entries);
        assert_eq!(path.len(), 2);
        entries.remove(0);
        path.prune(&entries);
        assert_eq!(path.len(), 0);
    }
}
