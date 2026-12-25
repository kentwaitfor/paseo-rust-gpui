//! One terminal on the screen, and what the daemon has to know of it.
//!
//! It is told what happened, and says what to do about it.

use paseo_protocol::{
    SessionInboundMessage, SubscribeTerminalRequest, SubscribeTerminalResponsePayload,
    TerminalDefaultColors, TerminalStreamExitPayload,
};

use crate::attachment::{Attachment, State, TerminalId};
use crate::claims::{ColorClaim, Presence, SizeClaim};
use crate::size::{Resize, Size};
use crate::stream::Event;

/// What is to be done, in this order.
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    Tell(SessionInboundMessage),
    /// The answer goes to [`Session::answered`] or [`Session::failed`].
    Attach(SubscribeTerminalRequest),
    /// Nothing more is wanted of the last [`Order::Attach`].
    Detach,
    /// Tell the size again, as the one that counts.
    ClaimSize,
    Clear,
}

/// Where the user is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    /// The workspace of the terminal is open. Its terminals are followed even behind other tabs.
    pub open: bool,
    /// The user can see the terminal, and the app is in front.
    pub shown: bool,
    /// Its pane is the one in use.
    pub focused: bool,
}

/// What a connected daemon knows to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Abilities {
    /// It sends the screen and as much of the history as is wanted.
    pub restores: bool,
    /// It knows whose size counts.
    pub owns_sizes: bool,
    /// It knows whose colors count.
    pub owns_colors: bool,
}

pub struct Session {
    terminal: TerminalId,
    colors: TerminalDefaultColors,
    /// How many lines of the history to ask for.
    history: u32,
    place: Place,
    daemon: Option<Abilities>,
    measured: Option<Size>,
    attachment: Option<Attachment>,
    size_claim: SizeClaim,
    color_claim: ColorClaim<TerminalDefaultColors>,
}

impl Session {
    pub fn new(terminal: TerminalId, colors: TerminalDefaultColors, history: u32) -> Self {
        Self {
            terminal,
            colors,
            history,
            place: Place::default(),
            daemon: None,
            measured: None,
            attachment: None,
            size_claim: SizeClaim::default(),
            color_claim: ColorClaim::default(),
        }
    }

    pub fn terminal(&self) -> &TerminalId {
        &self.terminal
    }

    /// `None` while it does not follow the terminal.
    pub fn state(&self) -> Option<&State> {
        self.attachment.as_ref().map(Attachment::state)
    }

    pub fn is_connected(&self) -> bool {
        self.daemon.is_some()
    }

    /// The user went somewhere.
    pub fn moved(&mut self, place: Place) -> Vec<Order> {
        self.place = place;
        self.follow()
    }

    /// `None` when the connection is lost. The terminal is drawn anew for the next one, so
    /// [`Self::measured`] has to follow.
    pub fn connected(&mut self, daemon: Option<Abilities>) -> Vec<Order> {
        let mut orders = vec![];
        if daemon.is_none() {
            // What was asked for over the old connection is gone with it, and so is what was drawn.
            orders.extend(self.attachment.take().map(|_| Order::Detach));
            self.measured = None;
        }
        self.daemon = daemon;
        orders.extend(self.follow());
        orders
    }

    /// It was drawn with this many cells. Unlike [`Self::resized`], this is told at once.
    pub fn measured(&mut self, size: Size) -> Vec<Order> {
        self.measured = Some(size);
        self.follow()
    }

    /// Its size settled.
    pub fn resized(&mut self, resize: Resize) -> Vec<Order> {
        let owns = self.daemon.is_some_and(|daemon| daemon.owns_sizes);
        let intent = self.size_claim.resized(resize, self.presence(), owns);
        let tell = intent.map(|intent| Order::Tell(self.terminal.resize(resize.size, intent)));
        tell.into_iter().collect()
    }

    /// The user went into it.
    pub fn used(&mut self) -> Vec<Order> {
        self.size_claim.used();
        let mut orders: Vec<_> = self.sync_colors(true).into_iter().collect();
        orders.push(Order::ClaimSize);
        orders
    }

    pub fn set_colors(&mut self, colors: TerminalDefaultColors) -> Vec<Order> {
        self.colors = colors;
        self.sync_colors(false).into_iter().collect()
    }

    /// Counts from the next time that it attaches.
    pub fn set_history(&mut self, history: u32) {
        self.history = history;
    }

    /// Something for the program. Without a connection, it is lost.
    pub fn input(&self, data: String) -> Option<Order> {
        self.daemon?;
        Some(Order::Tell(self.terminal.input(data)))
    }

    pub fn answered(&mut self, answer: &SubscribeTerminalResponsePayload) -> Vec<Order> {
        self.change(|attachment| attachment.answered(answer))
    }

    /// There is no answer, for this reason.
    pub fn failed(&mut self, reason: String) -> Vec<Order> {
        self.change(|attachment| attachment.failed(reason))
    }

    pub fn ended(&mut self, exit: &TerminalStreamExitPayload) -> Vec<Order> {
        self.change(|attachment| attachment.ended(exit))
    }

    /// What a frame says about this terminal.
    pub fn read<'a>(&self, frame: &'a [u8]) -> Vec<Event<'a>> {
        let attachment = self.attachment.as_ref();
        attachment.map_or(vec![], |attachment| attachment.read(frame))
    }

    fn presence(&self) -> Presence {
        Presence {
            shown: self.place.shown,
            focused: self.place.focused,
            connected: self.daemon.is_some(),
            measured: self.measured.is_some(),
        }
    }

    fn follow(&mut self) -> Vec<Order> {
        let mut orders = vec![];
        if self.size_claim.presence_changed(self.presence()) {
            orders.push(Order::ClaimSize);
        }
        orders.extend(self.sync_colors(false));
        let is_wanted = self.place.open && self.measured.is_some();
        match self.daemon.filter(|_| is_wanted) {
            // One that ended or failed stays so until the user or the connection comes back.
            Some(daemon) if self.attachment.is_none() => orders.extend(self.attach(daemon)),
            None => orders.extend(self.attachment.take().map(|_| Order::Detach)),
            Some(_) => {}
        }
        orders
    }

    fn attach(&mut self, daemon: Abilities) -> Vec<Order> {
        let claims = self.measured.filter(|_| self.presence().may_claim());
        let (mut attachment, claim, request) =
            Attachment::begin(self.terminal.clone(), self.history, claims);
        if !daemon.restores {
            attachment.failed(Attachment::TOO_OLD.into());
            self.attachment = Some(attachment);
            return vec![];
        }
        self.attachment = Some(attachment);
        let claim = claim.map(Order::Tell);
        claim.into_iter().chain([Order::Attach(request)]).collect()
    }

    fn sync_colors(&mut self, used: bool) -> Option<Order> {
        let owns = self.daemon.is_some_and(|daemon| daemon.owns_colors);
        let (colors, presence) = (self.colors.clone(), self.presence());
        let intent = self.color_claim.sync(colors, presence, used, owns)?;
        Some(Order::Tell(
            self.terminal.colors(self.colors.clone(), intent),
        ))
    }

    fn change(&mut self, act: impl FnOnce(&mut Attachment)) -> Vec<Order> {
        let is_live = |state: &State| matches!(state, State::Attaching | State::Attached(_));
        let Some(attachment) = self.attachment.as_mut() else {
            return vec![];
        };
        if !is_live(attachment.state()) {
            return vec![];
        }
        act(attachment);
        match attachment.state() {
            State::Attaching | State::Attached(_) => vec![],
            State::Failed(_) => vec![Order::Detach],
            State::Exited => vec![Order::Detach, Order::Clear],
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const ALL: Abilities = Abilities {
        restores: true,
        owns_sizes: true,
        owns_colors: true,
    };
    const IN_USE: Place = Place {
        open: true,
        shown: true,
        focused: true,
    };
    const BEHIND: Place = Place {
        open: true,
        shown: false,
        focused: true,
    };

    fn colors(background: &str) -> TerminalDefaultColors {
        let colors = json!({ "foreground": "#ffffff", "background": background });
        serde_json::from_value(colors).unwrap()
    }

    fn session() -> Session {
        Session::new(TerminalId("one".into()), colors("#000000"), 500)
    }

    fn size() -> Size {
        Size::new(24, 80).unwrap()
    }

    /// Each order in short, such as `resize claim`.
    fn told(orders: &[Order]) -> Vec<String> {
        let one = |order: &Order| match order {
            Order::Tell(message) => {
                let message = &serde_json::to_value(message).unwrap()["message"];
                let text = |key: &str| message[key].as_str().unwrap_or_default().to_owned();
                format!("{} {}", text("type"), text("intent"))
            }
            Order::Attach(request) => {
                let restore = serde_json::to_value(&request.restore).unwrap();
                format!("attach {}", restore["size"]["rows"])
            }
            Order::Detach => "detach".into(),
            Order::ClaimSize => "claim size".into(),
            Order::Clear => "clear".into(),
        };
        orders.iter().map(one).collect()
    }

    fn answer(value: Value) -> SubscribeTerminalResponsePayload {
        serde_json::from_value(value).unwrap()
    }

    fn granted() -> SubscribeTerminalResponsePayload {
        answer(json!({ "terminalId": "one", "slot": 3, "error": null, "requestId": "" }))
    }

    fn exit() -> TerminalStreamExitPayload {
        serde_json::from_value(json!({ "terminalId": "one" })).unwrap()
    }

    fn attached() -> Session {
        let mut session = session();
        session.moved(IN_USE);
        session.connected(Some(ALL));
        session.measured(size());
        session.answered(&granted());
        assert!(matches!(session.state(), Some(State::Attached(_))));
        session
    }

    #[test]
    fn it_attaches_once_it_was_drawn_and_is_connected() {
        let mut session = session();
        assert_eq!(told(&session.moved(IN_USE)), [""; 0]);
        assert_eq!(told(&session.connected(Some(ALL))), ["palette claim"]);
        assert_eq!(session.state(), None);
        let orders = session.measured(size());
        assert_eq!(told(&orders), ["claim size", "resize claim", "attach 24"]);
        assert_eq!(session.state(), Some(&State::Attaching));
        assert_eq!(told(&session.measured(size())), [""; 0]);
        session.answered(&granted());
        assert_eq!(session.read(&[1, 3, b'x']), [Event::Output(b"x")]);
    }

    #[test]
    fn it_follows_behind_other_tabs_without_a_claim() {
        let mut session = session();
        session.moved(BEHIND);
        session.connected(Some(ALL));
        assert_eq!(told(&session.measured(size())), ["attach null"]);
        // It comes to the front.
        let orders = told(&session.moved(IN_USE));
        assert_eq!(orders, ["claim size", "palette claim"]);
        let resize = Resize {
            size: size(),
            claims: true,
            forced: true,
        };
        assert_eq!(told(&session.resized(resize)), ["resize claim"]);
        // Another workspace is open.
        assert_eq!(told(&session.moved(Place::default())), ["detach"]);
        assert_eq!(session.state(), None);
    }

    #[test]
    fn it_attaches_again_after_a_lost_connection() {
        let mut session = attached();
        assert_eq!(told(&session.connected(None)), ["detach"]);
        assert_eq!(session.input("x".into()), None);
        // It has to be drawn again first.
        assert_eq!(told(&session.connected(Some(ALL))), ["palette claim"]);
        let orders = told(&session.measured(size()));
        assert_eq!(orders, ["claim size", "resize claim", "attach 24"]);
        assert!(session.input("x".into()).is_some());
    }

    #[test]
    fn an_end_empties_it_and_a_failure_does_not() {
        let mut session = attached();
        assert_eq!(told(&session.ended(&exit())), ["detach", "clear"]);
        assert_eq!(session.state(), Some(&State::Exited));
        // It does not begin again by itself.
        assert_eq!(told(&session.moved(BEHIND)), [""; 0]);
        assert_eq!(told(&session.failed("late".into())), [""; 0]);

        let mut session = attached();
        assert_eq!(told(&session.failed("lost".into())), ["detach"]);
        assert_eq!(session.state(), Some(&State::Failed("lost".into())));
    }

    #[test]
    fn an_old_daemon_is_not_asked() {
        let old = Abilities {
            restores: false,
            owns_sizes: false,
            owns_colors: false,
        };
        let mut session = session();
        session.moved(IN_USE);
        session.connected(Some(old));
        assert_eq!(told(&session.measured(size())), ["claim size"]);
        let failed = State::Failed(Attachment::TOO_OLD.into());
        assert_eq!(session.state(), Some(&failed));
    }

    #[test]
    fn who_uses_it_claims_it_again() {
        let mut session = attached();
        assert_eq!(told(&session.used()), ["palette claim", "claim size"]);
        assert_eq!(told(&session.set_colors(colors("#000000"))), [""; 0]);
        assert_eq!(
            told(&session.set_colors(colors("#ffffff"))),
            ["palette claim"]
        );
    }
}
