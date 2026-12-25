//! The scripts of a workspace as its clients see them.

use super::{Kind, Port, Run, Script, Stage, Work};
use crate::names::by_number;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub name: String,
    pub is_service: bool,
    pub port: Option<Port>,
    pub is_running: bool,
    /// Whether a service listens. `None` if nobody knows, or if it is no service.
    pub is_healthy: Option<bool>,
    pub code: Option<i64>,
    pub terminal: Option<String>,
}

/// What the project configures, and what still runs of what it configured before.
pub fn show(configured: &[(String, Script)], runs: &[(String, Run)]) -> Vec<Shown> {
    let run_of = |name: &str| {
        runs.iter()
            .find(|(other, _)| other == name)
            .map(|one| &one.1)
    };
    let known = configured
        .iter()
        .map(|(name, script)| one(name, script.kind, run_of(name)));
    let is_known = |name: &str| configured.iter().any(|(other, _)| other == name);
    let others = runs
        .iter()
        .filter(|(name, run)| run.is_running() && !is_known(name));
    let others = others.map(|(name, run)| {
        let kind = match run.is_service() {
            true => Kind::Service { port: None },
            false => Kind::Script,
        };
        one(name, kind, Some(run))
    });
    let mut all: Vec<_> = known.chain(others).collect();
    all.sort_by(|a, b| by_number(&a.name, &b.name));
    all
}

fn one(name: &str, kind: Kind, run: Option<&Run>) -> Shown {
    let (port, is_healthy) = match (kind, run.map(|run| &run.stage)) {
        (Kind::Script, _) => (None, None),
        (Kind::Service { .. }, Some(Stage::Running(Work::Service { port, health, .. }))) => {
            (Some(*port), health.is_good())
        }
        (Kind::Service { port }, _) => (port, None),
    };
    Shown {
        name: name.into(),
        is_service: matches!(kind, Kind::Service { .. }),
        port,
        is_running: run.is_some_and(Run::is_running),
        is_healthy,
        code: match run.map(|run| &run.stage) {
            Some(Stage::Stopped { code, .. }) => *code,
            _ => None,
        },
        terminal: run.map(|run| run.terminal.clone()),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::Health;
    use super::*;

    fn run(stage: Stage) -> Run {
        Run {
            terminal: "t".into(),
            stage,
        }
    }

    #[test]
    fn a_service_shows_its_own_port_only_while_it_runs() {
        let script = |kind| Script {
            command: "c".into(),
            kind,
        };
        let service = Kind::Service {
            port: Some(Port(1)),
        };
        let configured = [
            ("web10".to_owned(), script(service)),
            ("web9".to_owned(), script(service)),
            ("Test".to_owned(), script(Kind::Script)),
        ];
        let running = Stage::Running(Work::Service {
            port: Port(2),
            health: Health::Healthy(0),
            since: Instant::now(),
        });
        let stopped = |was_service| Stage::Stopped {
            was_service,
            code: Some(3),
        };
        let runs = [
            ("web10".to_owned(), run(running.clone())),
            ("gone".to_owned(), run(stopped(false))),
            ("old".to_owned(), run(running)),
            ("Test".to_owned(), run(stopped(false))),
        ];
        let shown = show(&configured, &runs);
        let brief: Vec<_> = shown
            .iter()
            .map(|one| (&*one.name, one.port.map(|port| port.0), one.is_running))
            .collect();
        let expected = [
            ("old", Some(2), true),
            ("Test", None, false),
            ("web9", Some(1), false),
            ("web10", Some(2), true),
        ];
        assert_eq!(brief, expected);
        assert!(shown[0].is_service && shown[0].is_healthy == Some(true));
        assert_eq!(
            (shown[1].code, shown[1].terminal.as_deref()),
            (Some(3), Some("t"))
        );
        assert_eq!((shown[2].code, &shown[2].terminal), (None, &None));
    }
}
