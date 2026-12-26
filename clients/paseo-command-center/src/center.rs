use std::rc::Rc;

use crate::{App, Chooser, Direction, Entry, Move, Page, Row, ShowAll, SublistName, Tab};

/// The command center from when it opens until it closes.
#[derive(Debug, Clone, PartialEq)]
pub struct Center<T: App> {
    tab: Tab,
    sublist: Option<Opened>,
    shows_all_archived_agents: bool,
    pub chooser: Chooser<T>,
}

/// A list of its own that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Opened {
    name: SublistName,
    /// The command center opened with it, and Escape closes both.
    directly: bool,
}

/// A key that the command center knows while its field has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Escape,
    Tab,
    ShiftTab,
    Backspace,
    Enter,
    Up,
    Down,
}

/// What a key or a click did.
#[derive(Debug, Clone, PartialEq)]
pub enum Did<T: App> {
    /// The key is for the field.
    Nothing,
    /// Another row is marked. The list has to be scrolled there, if there is a place.
    Marked(Option<f32>),
    /// The [`List`](crate::List) has to be made again at once. What the field shows can be another
    /// text now. The list has to be scrolled there, if there is a place.
    Turned(Option<f32>),
    Closes,
    /// The command center closes, and this row is run.
    Takes(Row<T>),
}

impl<T: App> From<Tab> for Center<T> {
    fn from(tab: Tab) -> Self {
        Self {
            tab,
            sublist: None,
            shows_all_archived_agents: false,
            chooser: Chooser::default(),
        }
    }
}

impl<T: App> From<SublistName> for Center<T> {
    fn from(name: SublistName) -> Self {
        let mut center = Self::from(Tab::All);
        let directly = true;
        center.sublist = Some(Opened { name, directly });
        center
    }
}

impl<T: App> Center<T> {
    /// With all archived agents of the open workspace.
    pub fn with_archived_agents() -> Self {
        Self {
            shows_all_archived_agents: true,
            ..Tab::Archived.into()
        }
    }

    pub const fn tab(&self) -> Tab {
        self.tab
    }

    pub const fn shows_all_archived_agents(&self) -> bool {
        self.shows_all_archived_agents
    }

    /// What is open now. A list that nobody offers any more closes.
    pub fn page<'a>(&mut self, entries: &'a [Rc<Entry<T>>]) -> Page<'a, T> {
        if let Some(Opened { name, .. }) = self.sublist {
            let mut lists = entries.iter().filter_map(|entry| entry.opens());
            if let Some(list) = lists.find(|list| list.name == name) {
                return Page::Sublist(list);
            }
            self.sublist = None;
            self.chooser.turn();
        }
        Page::Tab(self.tab)
    }

    /// A key opens this tab while the command center is already open.
    pub fn show_tab(&mut self, tab: Tab) -> Did<T> {
        let changes = self.sublist.take().is_some() || self.tab != tab;
        self.tab = tab;
        Did::Turned(changes.then(|| self.chooser.turn()).flatten())
    }

    /// The same for a list of its own.
    pub fn show_sublist(&mut self, name: SublistName) -> Did<T> {
        let changes = self.sublist.is_none_or(|opened| opened.name != name);
        let directly = true;
        *self = Self {
            sublist: Some(Opened { name, directly }),
            chooser: std::mem::take(&mut self.chooser),
            ..Tab::All.into()
        };
        Did::Turned(changes.then(|| self.chooser.turn()).flatten())
    }

    /// Goes back from a list of its own to the tabs.
    pub fn go_back(&mut self) -> Did<T> {
        self.sublist = None;
        self.clear()
    }

    fn clear(&mut self) -> Did<T> {
        self.chooser.type_text("");
        Did::Turned(self.chooser.turn())
    }

    pub fn press(&mut self, key: Key, direction: Direction) -> Did<T> {
        let step = match (key, direction) {
            (Key::Down, Direction::Down) | (Key::Up, Direction::Up) => Move::Next,
            (Key::Up, Direction::Down) | (Key::Down, Direction::Up) => Move::Previous,
            (Key::Escape, _) => {
                return match self.sublist {
                    Some(Opened {
                        directly: false, ..
                    }) => self.go_back(),
                    _ => Did::Closes,
                };
            }
            (Key::Tab | Key::ShiftTab, _) if self.sublist.is_some() => return Did::Nothing,
            (Key::Tab, _) => return self.show_tab(self.tab.beside(Move::Next)),
            (Key::ShiftTab, _) => return self.show_tab(self.tab.beside(Move::Previous)),
            (Key::Backspace, _) => {
                return match (self.chooser.typed(), self.sublist, self.tab) {
                    ("", Some(_), _) => self.go_back(),
                    ("", None, Tab::Workspaces | Tab::Archived | Tab::Actions) => {
                        self.show_tab(Tab::All)
                    }
                    _ => Did::Nothing,
                };
            }
            (Key::Enter, _) => {
                let row = self.chooser.confirm();
                return row.map_or(Did::Nothing, |row| self.take(row));
            }
        };
        match self.chooser.step(step) {
            (true, to) => Did::Marked(to),
            (false, _) => Did::Nothing,
        }
    }

    /// Somebody chose the row, or Enter was waiting for it.
    pub fn take(&mut self, row: Row<T>) -> Did<T> {
        if let Some(name) = row.opens() {
            let directly = false;
            self.sublist = Some(Opened { name, directly });
            return self.clear();
        }
        match row {
            Row::ShowAll(ShowAll::Workspaces) => self.show_tab(Tab::Archived),
            Row::ShowAll(ShowAll::Agents) => {
                self.shows_all_archived_agents = true;
                Did::Turned(None)
            }
            row => Did::Takes(row),
        }
    }
}
