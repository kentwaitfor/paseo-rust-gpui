//! One program in a terminal, with the screen that it draws on.

use std::fmt;
use std::process::ExitStatus;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use paseo_screen::{Engine, Event, Lines as _, Palette, Rio, Saved, Screen, Size, line_text};
use rustix::process::{Pid, Signal, kill_process};
use serde::{Deserialize, Serialize};
use tokio::process::Child;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::activity::{Reported, Tracker};
use crate::decoder::Decoder;
use crate::exit::{Exit, Recent};
use crate::host::{Listed, Listener, News};
use crate::pty::Pty;
use crate::title::{chosen, is_space};
use crate::wire::SavedForm;

/// The most lines to keep above the screen.
const HISTORY: usize = 10_000;
/// Programs often change their title several times at once.
const TITLE_REST: Duration = Duration::from_millis(150);
/// How long to wait for the rest of the output after the program ended.
const LAST_OUTPUT: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Id(Arc<str>);

impl Id {
    pub fn new(id: &str) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Counts the changes of a terminal, so that a saved screen can be continued with the output after
/// it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Revision(u64);

impl Revision {
    fn advance(&mut self) {
        self.0 += 1;
    }
}

/// What does not change about a terminal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    pub id: Id,
    pub name: String,
    pub cwd: String,
    pub workspace: String,
    pub created: SystemTime,
    /// The program that was started, not what runs in it now.
    pub process: u32,
}

/// The screen and the history at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cut {
    #[serde(with = "SavedForm")]
    pub saved: Saved,
    /// Only output after this is new.
    pub revision: Revision,
}

/// Some lines as plain text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lines {
    pub lines: Vec<String>,
    /// How many there are with the history.
    pub total: usize,
}

pub struct Terminal {
    pub opened: Opened,
    pty: Pty,
    state: Mutex<State>,
    signals: mpsc::UnboundedSender<Signal>,
    /// Whether the program is gone.
    ended: watch::Sender<bool>,
}

/// What a [`Terminal`] needs while its program runs.
#[derive(Debug)]
pub struct Running {
    pub child: Child,
    signals: mpsc::UnboundedReceiver<Signal>,
}

struct State {
    screen: Screen<Rio>,
    revision: Revision,
    title: Title,
    activity: Tracker,
    recent: Recent,
    /// Set once nobody has to hear from the terminal any more.
    exit: Option<Exit>,
    /// `None` until the terminal is known.
    listener: Option<Listener>,
}

#[derive(Debug, Default)]
struct Title {
    shown: Option<String>,
    /// Somebody chose it, so the program cannot change it.
    is_chosen: bool,
    /// What the program wants to show, and from when.
    next: Option<(Instant, Option<String>)>,
}

impl State {
    fn tell(&self, news: News) {
        if let Some(listener) = &self.listener {
            listener(news);
        }
    }
}

impl Terminal {
    pub fn new(
        opened: Opened,
        pty: Pty,
        child: Child,
        size: Size,
        palette: Palette,
        (title, is_chosen): (Option<String>, bool),
    ) -> (Self, Running) {
        let (sender, signals) = mpsc::unbounded_channel();
        let state = State {
            screen: Screen::new(size, HISTORY, palette),
            revision: Revision::default(),
            title: Title {
                shown: title,
                is_chosen,
                next: None,
            },
            activity: Tracker::default(),
            recent: Recent::default(),
            exit: None,
            listener: None,
        };
        let terminal = Self {
            opened,
            pty,
            state: Mutex::new(state),
            signals: sender,
            ended: watch::Sender::new(false),
        };
        (terminal, Running { child, signals })
    }

    /// From now on `listener` hears about it. If it ended already, that comes right after. Returns
    /// the title.
    pub fn announce(&self, listener: Listener) -> Option<String> {
        let mut state = self.state();
        state.listener = Some(listener);
        state.tell(News::Opened {
            terminal: self.opened.clone(),
            title: state.title.shown.clone(),
            preamble: state.screen.input_modes().preamble(),
            has_written: state.revision > Revision::default(),
        });
        if let Some(exit) = &state.exit {
            state.tell(News::Exited(self.id(), exit.clone()));
        }
        state.title.shown.clone()
    }

    /// `None` once its end was told.
    pub fn listed(&self) -> Option<Listed> {
        let state = self.state();
        state.exit.is_none().then(|| Listed {
            terminal: self.opened.clone(),
            title: state.title.shown.clone(),
            activity: state.activity.activity(),
            preamble: state.screen.input_modes().preamble(),
        })
    }

    /// Whether its end was told, even if the program is still there.
    pub fn is_closed(&self) -> bool {
        self.state().exit.is_some()
    }

    /// Follows the program until it is gone.
    pub async fn run(&self, mut running: Running) {
        let mut decoder = Decoder::default();
        let mut buffer = vec![0; 64 * 1024];
        let mut is_open = true;
        let mut end: Option<(Option<ExitStatus>, Instant)> = None;
        let mut writing = std::pin::pin!(self.pty.write_waiting());
        while end.is_none() || is_open {
            let title = self.state().title.next.as_ref().map(|(from, _)| *from);
            let limit = end.as_ref().map(|(_, limit)| *limit);
            tokio::select! {
                length = self.pty.read(&mut buffer), if is_open => match length {
                    0 => is_open = false,
                    length => self.take(&decoder.take(&buffer[..length])),
                },
                status = running.child.wait(), if end.is_none() => {
                    let status = status.inspect_err(|error| {
                        tracing::warn!(%error, "the end of a terminal's program is unknown");
                    });
                    end = Some((status.ok(), Instant::now() + LAST_OUTPUT));
                }
                Some(signal) = running.signals.recv() => send(signal, &running.child),
                () = sleep_until(title) => self.show_title(),
                () = sleep_until(limit) => is_open = false,
                () = &mut writing => {}
            }
        }
        self.close(end.and_then(|(status, _)| status));
        self.ended.send_replace(true);
    }

    fn take(&self, output: &str) {
        let mut state = self.state();
        if output.is_empty() || state.exit.is_some() {
            return;
        }
        state.recent.add(output);
        for event in state.screen.write(output.as_bytes()) {
            match event {
                Event::Reply(reply) => self.pty.write(reply.as_bytes()),
                Event::Title(_) if state.title.is_chosen => {}
                Event::Title(title) => {
                    let title = Some(title).filter(|title| chosen(title).is_some());
                    state.title.next = Some((Instant::now() + TITLE_REST, title));
                }
                Event::CommandFinished(code) => {
                    state.tell(News::CommandFinished(self.id(), code));
                }
            }
        }
        state.revision.advance();
        state.tell(News::Output {
            terminal: self.id(),
            text: output.to_owned(),
            revision: state.revision,
            preamble: state.screen.input_modes().preamble(),
        });
    }

    fn show_title(&self) {
        let mut state = self.state();
        if let Some((_, title)) = state.title.next.take() {
            self.change_title(&mut state, title);
        }
    }

    fn change_title(&self, state: &mut State, title: Option<String>) {
        if state.exit.is_none() && state.title.shown != title {
            state.title.shown.clone_from(&title);
            state.tell(News::Title(self.id(), title));
        }
    }

    /// The program cannot change it afterwards. Nothing happens without any text.
    pub fn choose_title(&self, title: &str) {
        let Some(title) = chosen(title) else { return };
        let mut state = self.state();
        state.title.is_chosen = true;
        state.title.next = None;
        self.change_title(&mut state, Some(title.to_owned()));
    }

    pub fn input(&self, text: &str) {
        let mut state = self.state();
        if state.exit.is_some() {
            return;
        }
        if matches!(text, "\x03" | "\x1b") {
            self.change_activity(&mut state, Tracker::interrupt);
        }
        self.pty.write(text.as_bytes());
    }

    /// The program hears nothing if the size stays the same.
    pub fn resize(&self, size: Size) {
        let mut state = self.state();
        if state.exit.is_some() || state.screen.engine().size() == size {
            return;
        }
        state.screen.resize(size);
        if let Err(error) = self.pty.resize(size) {
            tracing::warn!(%error, "a terminal cannot be resized");
        }
        state.revision.advance();
    }

    pub fn set_palette(&self, palette: Palette) {
        let mut state = self.state();
        if state.exit.is_none()
            && let Some(report) = state.screen.set_palette(palette)
        {
            self.pty.write(report.as_bytes());
        }
    }

    pub fn report(&self, reported: Reported) {
        self.change_activity(&mut self.state(), |tracker| tracker.report(reported));
    }

    /// Returns whether there was anything that the user had not seen.
    pub fn clear_attention(&self) -> bool {
        self.change_activity(&mut self.state(), Tracker::clear_attention)
    }

    fn change_activity(
        &self,
        state: &mut State,
        change: impl FnOnce(&mut Tracker) -> bool,
    ) -> bool {
        let before = state.activity.activity();
        let changed = state.exit.is_none() && change(&mut state.activity);
        if changed {
            state.tell(News::Activity {
                terminal: self.id(),
                before,
                now: state.activity.activity(),
            });
        }
        changed
    }

    /// With at most this many lines of the history.
    pub fn cut(&self, history: Option<usize>) -> Cut {
        let mut state = self.state();
        Cut {
            saved: state.screen.save(history),
            revision: state.revision,
        }
    }

    /// The lines from `start` to `end`, with both of them. Negative numbers count from the end.
    pub fn lines(&self, start: Option<i64>, end: Option<i64>) -> Lines {
        let state = self.state();
        let lines = state.screen.engine().lines();
        let total = lines.count();
        let place = |line: i64| {
            let from_start = usize::try_from(line);
            let from_end = || total.saturating_sub(line.unsigned_abs().try_into().unwrap_or(total));
            from_start.unwrap_or_else(|_| from_end()).min(total - 1)
        };
        let (start, end) = (start.map_or(0, place), end.map_or(total - 1, place));
        let text = |line| {
            line_text(&lines, line)
                .trim_end_matches(is_space)
                .to_owned()
        };
        Lines {
            lines: (start..=end).map(text).collect(),
            total,
        }
    }

    pub fn has_output(&self) -> bool {
        let state = self.state();
        let lines = state.screen.engine().lines();
        (0..lines.count()).any(|line| chosen(&line_text(&lines, line)).is_some())
    }

    /// Ends the terminal at once for everybody. Its program is asked to end, and may not do it.
    pub fn kill(&self) {
        self.signal(Signal::HUP);
        self.close(None);
    }

    /// Asks the program to end, and ends it by force after `limit`.
    pub async fn end(&self, limit: Duration, limit_of_force: Duration) {
        self.signal(Signal::HUP);
        if !self.has_ended_in(limit).await {
            self.signal(Signal::KILL);
            self.has_ended_in(limit_of_force).await;
        }
        self.close(None);
    }

    async fn has_ended_in(&self, limit: Duration) -> bool {
        let mut ended = self.ended.subscribe();
        let ended = ended.wait_for(|ended| *ended);
        tokio::time::timeout(limit, ended).await.is_ok()
    }

    pub fn has_ended(&self) -> bool {
        *self.ended.borrow()
    }

    /// Only the first end counts.
    fn close(&self, status: Option<ExitStatus>) {
        let mut state = self.state();
        if state.exit.is_some() {
            return;
        }
        let exit = Exit::new(status, &state.screen.engine().lines(), &state.recent);
        state.tell(News::Exited(self.id(), exit.clone()));
        state.exit = Some(exit);
    }

    fn signal(&self, signal: Signal) {
        // Nobody takes it once the program is gone.
        let _ = self.signals.send(signal);
    }

    fn id(&self) -> Id {
        self.opened.id.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The id is still the program's, because whoever waits for the program is the caller.
fn send(signal: Signal, child: &Child) {
    let id = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
    if let Some(Err(error)) = id.map(|id| kill_process(id, signal)) {
        tracing::debug!(%error, "a terminal's program ended by itself");
    }
}

/// Never returns without a time.
async fn sleep_until(time: Option<Instant>) {
    match time {
        // A new timer only fires when the runtime has nothing else to do, so output without a pause
        // would keep it waiting.
        Some(time) if time <= Instant::now() => {}
        Some(time) => tokio::time::sleep_until(time).await,
        None => std::future::pending().await,
    }
}
