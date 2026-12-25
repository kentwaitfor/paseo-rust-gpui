//! What runs in each workspace, and how the services do.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::Port;

/// A service may take this long before somebody looks whether it listens.
const GRACE: Duration = Duration::from_secs(5);
/// After so many looks in vain, a service does not do well.
const FAILURES: u32 = 2;

/// The last start of a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub terminal: String,
    pub stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Running(Work),
    Stopped {
        was_service: bool,
        /// `None` if nobody knows it.
        code: Option<i64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    Script,
    Service {
        port: Port,
        health: Health,
        since: Instant,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Nobody knows yet. Counts the looks in vain.
    Pending(u32),
    /// It listens, but for the last looks.
    Healthy(u32),
    Unhealthy,
}

impl Health {
    fn after(self, listens: bool) -> Self {
        match self {
            _ if listens => Self::Healthy(0),
            Self::Pending(failures) | Self::Healthy(failures) if failures + 1 >= FAILURES => {
                Self::Unhealthy
            }
            Self::Pending(failures) => Self::Pending(failures + 1),
            Self::Healthy(failures) => Self::Healthy(failures + 1),
            Self::Unhealthy => Self::Unhealthy,
        }
    }

    /// `None` if nobody knows it yet.
    pub fn is_good(self) -> Option<bool> {
        match self {
            Self::Pending(_) => None,
            Self::Healthy(_) => Some(true),
            Self::Unhealthy => Some(false),
        }
    }
}

impl Work {
    pub fn service(port: Port, since: Instant) -> Self {
        Self::Service {
            port,
            health: Health::Pending(0),
            since,
        }
    }
}

impl Run {
    pub fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Running(_))
    }

    pub fn is_service(&self) -> bool {
        match self.stage {
            Stage::Running(Work::Script) => false,
            Stage::Running(Work::Service { .. }) => true,
            Stage::Stopped { was_service, .. } => was_service,
        }
    }
}

/// A service to look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    pub workspace: String,
    pub service: String,
    pub port: Port,
}

/// What is known about a service that has just stopped.
#[derive(Debug)]
struct Kept {
    workspace: String,
    service: String,
    port: Port,
    health: Health,
    since: Instant,
}

/// The last start of every script since the daemon started, by workspace and name.
#[derive(Debug, Default)]
pub struct Runs {
    all: HashMap<String, Vec<(String, Run)>>,
    /// As in Paseo, a service that starts again on its port before the next look goes on as before.
    kept: Vec<Kept>,
    /// How the services of a workspace did when that was last told. As in Paseo, the same is not
    /// told twice, also if they were started again in between.
    told: HashMap<String, Vec<(String, Port, Option<bool>)>>,
}

impl Runs {
    pub fn get(&self, workspace: &str, script: &str) -> Option<&Run> {
        let mut all = self.of(workspace).iter();
        all.find(|(name, _)| name == script).map(|(_, run)| run)
    }

    fn get_mut(&mut self, workspace: &str, script: &str) -> Option<&mut Run> {
        let mut all = self.all.get_mut(workspace)?.iter_mut();
        all.find(|(name, _)| name == script).map(|(_, run)| run)
    }

    pub fn of(&self, workspace: &str) -> &[(String, Run)] {
        self.all.get(workspace).map_or(&[], Vec::as_slice)
    }

    pub fn set(&mut self, workspace: &str, script: &str, mut run: Run) {
        self.forget(workspace, script);
        let of_this = |kept: &Kept| kept.workspace == workspace && kept.service == script;
        if let Stage::Running(Work::Service {
            port,
            health,
            since,
        }) = &mut run.stage
            && let Some(at) = self.kept.iter().position(of_this)
        {
            let kept = self.kept.swap_remove(at);
            if kept.port == *port {
                (*health, *since) = (kept.health, kept.since);
            }
        }
        let all = self.all.entry(workspace.into()).or_default();
        all.push((script.into(), run));
    }

    pub fn forget(&mut self, workspace: &str, script: &str) {
        if let Some(all) = self.all.get_mut(workspace) {
            all.retain(|(name, _)| name != script);
        }
    }

    pub fn forget_all_of(&mut self, workspace: &str) {
        self.all.remove(workspace);
        self.kept.retain(|kept| kept.workspace != workspace);
        self.told.remove(workspace);
    }

    /// Whether a script of the workspace has this terminal, also after it stopped.
    pub fn has_terminal(&self, workspace: &str, terminal: &str) -> bool {
        let mut all = self.of(workspace).iter();
        all.any(|(_, run)| run.terminal == terminal)
    }

    /// What ran in this terminal has ended. `false` if the script runs elsewhere, or not at all.
    pub fn stop(
        &mut self,
        workspace: &str,
        script: &str,
        terminal: &str,
        code: Option<i64>,
    ) -> bool {
        let run = self.get_mut(workspace, script);
        let run = run.filter(|run| run.terminal == terminal && run.is_running());
        let Some(run) = run else {
            return false;
        };
        let was_service = run.is_service();
        let before = std::mem::replace(&mut run.stage, Stage::Stopped { was_service, code });
        if let Stage::Running(Work::Service {
            port,
            health,
            since,
        }) = before
        {
            self.kept.push(Kept {
                workspace: workspace.into(),
                service: script.into(),
                port,
                health,
                since,
            });
        }
        true
    }

    /// Begins a look, and says which services it is about.
    pub fn to_probe(&mut self, now: Instant) -> Vec<Probe> {
        for gone in self.kept.drain(..) {
            self.told.remove(&gone.workspace);
        }
        let all = self.all.iter();
        let all = all.flat_map(|(workspace, all)| all.iter().map(move |one| (workspace, one)));
        let due = all.filter_map(|(workspace, (service, run))| match run.stage {
            Stage::Running(Work::Service { port, since, .. })
                if port.0 > 0 && now.saturating_duration_since(since) >= GRACE =>
            {
                Some(Probe {
                    workspace: workspace.clone(),
                    service: service.clone(),
                    port,
                })
            }
            _ => None,
        });
        due.collect()
    }

    /// Takes over what was found. Returns the workspaces about which there is news, each once.
    pub fn probed(&mut self, found: Vec<(Probe, bool)>) -> Vec<String> {
        let mut changed = vec![];
        for (probe, listens) in found {
            let run = self.get_mut(&probe.workspace, &probe.service);
            let Some(Stage::Running(Work::Service { port, health, .. })) =
                run.map(|run| &mut run.stage)
            else {
                continue;
            };
            // It can have started on another port in the meantime.
            if *port != probe.port {
                continue;
            }
            let before = health.is_good();
            *health = health.after(listens);
            if health.is_good() != before && !changed.contains(&probe.workspace) {
                changed.push(probe.workspace);
            }
        }
        changed.retain(|workspace| {
            let now = self.services(workspace);
            self.told.insert(workspace.clone(), now.clone()) != Some(now)
        });
        changed
    }

    fn services(&self, workspace: &str) -> Vec<(String, Port, Option<bool>)> {
        let all = self.of(workspace).iter();
        let services = all.filter_map(|(name, run)| match run.stage {
            Stage::Running(Work::Service { port, health, .. }) if port.0 > 0 => {
                Some((name.clone(), port, health.is_good()))
            }
            _ => None,
        });
        services.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(port: i64, since: Instant) -> Run {
        Run {
            terminal: format!("t{port}"),
            stage: Stage::Running(Work::service(Port(port), since)),
        }
    }

    #[test]
    fn only_what_runs_in_that_terminal_stops() {
        let mut runs = Runs::default();
        let run = Run {
            terminal: "t".into(),
            stage: Stage::Running(Work::Script),
        };
        runs.set("w", "test", run);
        assert!(!runs.stop("w", "test", "other", Some(1)));
        assert!(!runs.stop("w", "other", "t", Some(1)));
        assert!(runs.stop("w", "test", "t", Some(7)));
        assert!(!runs.stop("w", "test", "t", Some(0)), "it stopped before");
        let stopped = Stage::Stopped {
            was_service: false,
            code: Some(7),
        };
        assert_eq!(runs.get("w", "test").unwrap().stage, stopped);
        assert!(runs.has_terminal("w", "t") && !runs.has_terminal("v", "t"));
        runs.forget_all_of("w");
        assert!(runs.of("w").is_empty());
    }

    #[test]
    fn a_service_does_not_do_well_after_two_looks_in_vain() {
        let start = Instant::now();
        let mut runs = Runs::default();
        runs.set("w", "a", service(1, start));
        runs.set("w", "b", service(2, start));
        runs.set("v", "none", service(0, start));
        assert_eq!(runs.to_probe(start + GRACE / 2), []);
        let mut look = |listen: [bool; 2]| {
            let found = runs.to_probe(start + GRACE);
            assert_eq!(found.len(), 2);
            let changed = runs.probed(found.into_iter().zip(listen).collect());
            let health = ["a", "b"].map(|name| match runs.get("w", name).unwrap().stage {
                Stage::Running(Work::Service { health, .. }) => health.is_good(),
                _ => None,
            });
            (changed.len(), health)
        };
        assert_eq!(look([true, false]), (1, [Some(true), None]));
        assert_eq!(look([false, false]), (1, [Some(true), Some(false)]));
        assert_eq!(look([true, false]), (0, [Some(true), Some(false)]));
        assert_eq!(look([false, false]), (0, [Some(true), Some(false)]));
        assert_eq!(look([false, true]), (1, [Some(false), Some(true)]));
    }

    #[test]
    fn a_look_at_an_earlier_start_says_nothing() {
        let start = Instant::now();
        let mut runs = Runs::default();
        runs.set("w", "a", service(1, start));
        let found = runs.to_probe(start + GRACE);
        runs.set("w", "a", service(2, start));
        let found = found.into_iter().map(|probe| (probe, true)).collect();
        assert!(runs.probed(found).is_empty());
    }

    /// As in Paseo, where this is a fault.
    #[test]
    fn a_service_that_quickly_starts_again_on_its_port_goes_on_as_before() {
        let start = Instant::now();
        let later = start + GRACE;
        let look = |runs: &mut Runs, listens| {
            let found = runs.to_probe(later).into_iter();
            let found: Vec<_> = found.map(|probe| (probe, listens)).collect();
            (found.len(), runs.probed(found).len())
        };
        let health = |runs: &Runs| match runs.get("w", "a").unwrap().stage {
            Stage::Running(Work::Service { health, .. }) => health.is_good(),
            _ => None,
        };
        let mut runs = Runs::default();
        runs.set("w", "a", service(1, start));
        assert_eq!(look(&mut runs, true), (1, 1));

        assert!(runs.stop("w", "a", "t1", None));
        runs.set("w", "a", service(1, later));
        assert_eq!(health(&runs), Some(true));
        // Nobody waits until it had time to start.
        assert_eq!(look(&mut runs, false), (1, 0));
        assert_eq!(look(&mut runs, false), (1, 1));
        assert_eq!(health(&runs), Some(false));

        // Not on another port, and not after a look in between.
        assert!(runs.stop("w", "a", "t1", None));
        runs.set("w", "a", service(2, start));
        assert_eq!(health(&runs), None);
        assert_eq!(look(&mut runs, true), (1, 1));
        assert!(runs.stop("w", "a", "t2", None));
        assert_eq!(look(&mut runs, true), (0, 0));
        runs.set("w", "a", service(2, later));
        assert_eq!((health(&runs), look(&mut runs, true)), (None, (0, 0)));
        runs.set("w", "a", service(2, start));
        assert_eq!(look(&mut runs, true), (1, 1), "it is told again");
    }

    /// As in Paseo, where this is a fault.
    #[test]
    fn what_was_told_last_is_not_told_again() {
        let start = Instant::now();
        let mut runs = Runs::default();
        let look = |runs: &mut Runs| {
            let found = runs.to_probe(start + GRACE).into_iter();
            let found = found.map(|probe| (probe, true)).collect();
            runs.probed(found).len()
        };
        runs.set("w", "a", service(1, start));
        assert_eq!(look(&mut runs), 1);
        for port in [2, 1] {
            let terminal = runs.get("w", "a").unwrap().terminal.clone();
            assert!(runs.stop("w", "a", &terminal, None));
            runs.set("w", "a", service(port, start));
        }
        assert_eq!(look(&mut runs), 0);
    }
}
