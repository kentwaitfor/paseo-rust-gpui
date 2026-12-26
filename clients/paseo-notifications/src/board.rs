//! Shows notices through the system, and hears of clicks.

use std::collections::HashMap;
use std::num::NonZeroUsize;

use crate::destination::Destination;
use crate::notice::Notice;
use crate::text::trimmed;

/// Whether the system lets the app show notices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Granted,
    Denied,
    /// Nobody asked the person yet, or they gave no answer.
    Open,
    /// There is nothing here that could show one.
    Unsupported,
}

impl Permission {
    /// What the page "Notifications" of the settings says about it.
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Granted => "Desktop notifications are supported.",
            Self::Denied => "Notifications are denied in system settings.",
            Self::Open => "Notifications have not been granted yet.",
            Self::Unsupported => "Desktop notifications are not supported on this platform.",
        }
    }
}

/// Names a notice that was shown, until the app ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NoticeId(pub u64);

/// A notice as the system gets it, next to the app's own picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub title: String,
    pub body: Option<String>,
    /// The system plays no sound for it. In a browser it's always the system's choice.
    pub is_silent: bool,
}

/// What macOS, a Linux desktop or a browser does for the board. Each has an adapter.
///
/// Tell the board of the person's answer with [`Board::answered`], of a click with
/// [`Board::clicked`], and of a notice that went away with [`Board::closed`].
pub trait System {
    fn permission(&self) -> Permission;

    /// Asks the person, only while the permission is [`Permission::Open`].
    fn ask(&mut self);

    fn show(&mut self, id: NoticeId, notice: Shown);

    /// Shows the app and gives it the focus. `false` if it has no window.
    fn bring_to_front(&mut self) -> bool;

    /// Puts the number on the app's icon, or takes it away. Paseo does so only in the Dock of macOS,
    /// so the adapters of other systems do nothing.
    fn count(&mut self, number: Option<NonZeroUsize>);
}

impl<S: System + ?Sized> System for Box<S> {
    fn permission(&self) -> Permission {
        (**self).permission()
    }

    fn ask(&mut self) {
        (**self).ask();
    }

    fn show(&mut self, id: NoticeId, notice: Shown) {
        (**self).show(id, notice);
    }

    fn bring_to_front(&mut self) -> bool {
        (**self).bring_to_front()
    }

    fn count(&mut self, number: Option<NonZeroUsize>) {
        (**self).count(number);
    }
}

/// Where the app runs. The two treat texts and sound differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Desktop {
        /// What the person chose in the settings. It is on at first.
        plays_sound: bool,
    },
    Browser,
}

impl Place {
    /// `None` if there is nothing to show.
    fn fit(self, notice: &Notice) -> Option<Shown> {
        let Notice { title, body, .. } = notice;
        Some(match self {
            Self::Desktop { plays_sound } => Shown {
                title: trimmed(title)?.into(),
                body: trimmed(body).map(str::to_owned),
                is_silent: !plays_sound,
            },
            Self::Browser => Shown {
                title: title.clone(),
                body: Some(body.clone()),
                is_silent: false,
            },
        })
    }
}

/// What became of a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Sent {
    Shown,
    /// For the person's answer to whether the app may show any.
    Waits,
    NotShown,
}

impl Sent {
    /// What the settings say after a try, if it did not work.
    pub const fn failure(self) -> Option<&'static str> {
        match self {
            Self::NotShown => {
                Some("Notification was not delivered. Check System Settings > Notifications.")
            }
            Self::Shown | Self::Waits => None,
        }
    }
}

pub struct Board<S> {
    system: S,
    pub place: Place,
    next: u64,
    /// What a click on each opens.
    shown: HashMap<NoticeId, Option<Destination>>,
    /// Somebody asked the person, and these wait for the answer.
    asked: Option<Vec<Notice>>,
    /// The app is still starting, so what was clicked opens later.
    opens_later: Option<Vec<Destination>>,
    number: Option<NonZeroUsize>,
}

impl<S: System> Board<S> {
    /// A desktop app asks for the permission right away. A browser gets the question with the first
    /// notice.
    pub fn new(system: S, place: Place) -> Self {
        let mut board = Self {
            system,
            place,
            next: 0,
            shown: HashMap::new(),
            asked: None,
            opens_later: Some(Vec::new()),
            number: None,
        };
        if place != Place::Browser && board.system.permission() == Permission::Open {
            board.wait_for_answer(None);
        }
        board
    }

    pub const fn system(&self) -> &S {
        &self.system
    }

    pub const fn system_mut(&mut self) -> &mut S {
        &mut self.system
    }

    pub fn tell(&mut self, notice: Notice) -> Sent {
        match self.system.permission() {
            Permission::Granted => self.show(notice),
            Permission::Open => {
                self.wait_for_answer(Some(notice));
                Sent::Waits
            }
            Permission::Denied | Permission::Unsupported => Sent::NotShown,
        }
    }

    fn wait_for_answer(&mut self, notice: Option<Notice>) {
        let system = &mut self.system;
        let waiting = self.asked.get_or_insert_with(|| {
            system.ask();
            Vec::new()
        });
        waiting.extend(notice);
    }

    fn show(&mut self, notice: Notice) -> Sent {
        let Some(fitted) = self.place.fit(&notice) else {
            return Sent::NotShown;
        };
        let id = NoticeId(self.next);
        self.next += 1;
        self.shown.insert(id, notice.opens);
        self.system.show(id, fitted);
        Sent::Shown
    }

    /// The person answered whether the app may show notices.
    pub fn answered(&mut self, is_granted: bool) {
        for notice in self.asked.take().into_iter().flatten() {
            if is_granted {
                let _ = self.show(notice);
            }
        }
    }

    /// Returns what to open now. A notice that stays can be clicked again.
    #[must_use]
    pub fn clicked(&mut self, id: NoticeId) -> Option<Destination> {
        if !self.system.bring_to_front() {
            return None;
        }
        let opens = self.shown.get(&id).cloned().flatten()?;
        match &mut self.opens_later {
            Some(later) => {
                later.push(opens);
                None
            }
            None => Some(opens),
        }
    }

    /// The system no longer shows it.
    pub fn closed(&mut self, id: NoticeId) {
        self.shown.remove(&id);
    }

    /// The app can go to any screen, once it knows its hosts and the workspace that was open last, and no
    /// startup screen is there. Returns what to open now, in this order.
    #[must_use]
    pub fn can_open(&mut self) -> Vec<Destination> {
        self.opens_later.take().unwrap_or_default()
    }

    /// The app shows a startup screen again.
    pub fn cannot_open(&mut self) {
        self.opens_later.get_or_insert_default();
    }

    /// How many workspaces wait for the person: see [`waiting`](crate::waiting).
    pub fn count(&mut self, number: Option<NonZeroUsize>) {
        if number != self.number {
            self.number = number;
            self.system.count(number);
        }
    }
}
