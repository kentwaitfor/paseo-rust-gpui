//! A made-up daemon of the desktop app.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{App as Gpui, Task};
use paseo_hosts::ServerId;
use paseo_settings_view::{Found, LocalDaemon, Log, NoStart, Process, Stage};

use super::known;

#[derive(Debug, Clone, PartialEq)]
pub enum Did {
    Start,
    Stop,
    StopSeen(Process),
}

pub struct Fake {
    pub host: ServerId,
    pub found: RefCell<Found>,
    pub did: RefCell<Vec<Did>>,
    pub fails: Cell<bool>,
    pub start_fails: Cell<Option<NoStart>>,
}

impl Fake {
    pub fn new(is_own: bool) -> Rc<Self> {
        let process = Process {
            pid: 4711,
            started_at: "2026-01-02T03:04:05.000Z".into(),
        };
        let found = Found {
            stage: Stage::Running,
            process: Some(process),
            home: "/made/up".into(),
            version: Some(format!("v{}", env!("CARGO_PKG_VERSION"))),
            is_own,
            log: Log {
                path: "/made/up/daemon.log".into(),
                text: "one\ntwo".into(),
            },
        };
        Rc::new(Self {
            host: known()[0].id.clone(),
            found: found.into(),
            did: RefCell::default(),
            fails: Cell::default(),
            start_fails: Cell::default(),
        })
    }

    fn end(&self, did: Did) -> Task<Result<(), String>> {
        self.did.borrow_mut().push(did);
        if self.fails.get() {
            return Task::ready(Err("it goes on".into()));
        }
        let mut found = self.found.borrow_mut();
        found.stage = Stage::Stopped;
        found.process = None;
        found.is_own = false;
        Task::ready(Ok(()))
    }
}

impl LocalDaemon for Fake {
    fn look(&self, _: &Gpui) -> Task<Result<Found, String>> {
        Task::ready(Ok(self.found.borrow().clone()))
    }

    fn start(&self, _: &Gpui) -> Task<Result<ServerId, NoStart>> {
        self.did.borrow_mut().push(Did::Start);
        Task::ready(self.start_fails.get().map_or(Ok(self.host.clone()), Err))
    }

    fn stop(&self, _: &Gpui) -> Task<Result<(), String>> {
        self.end(Did::Stop)
    }

    fn stop_seen(&self, seen: Process, _: &Gpui) -> Task<Result<(), String>> {
        self.end(Did::StopSeen(seen))
    }

    fn status(&self, _: &Gpui) -> Task<Result<String, String>> {
        Task::ready(Err("no such program".into()))
    }
}
