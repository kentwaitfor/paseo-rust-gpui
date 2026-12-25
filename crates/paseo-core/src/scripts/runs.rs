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
    pub terminal: String,
    pub port: Port,
}

/// The last start of every script since the daemon started, by workspace and name.
#[derive(Debug, Default)]
pub struct Runs(HashMap<String, Vec<(String, Run)>>);

impl Runs {
    pub fn get(&self, workspace: &str, script: &str) -> Option<&Run> {
        let mut all = self.of(workspace).iter();
        all.find(|(name, _)| name == script).map(|(_, run)| run)
    }

    fn get_mut(&mut self, workspace: &str, script: &str) -> Option<&mut Run> {
        let mut all = self.0.get_mut(workspace)?.iter_mut();
        all.find(|(name, _)| name == script).map(|(_, run)| run)
    }

    pub fn of(&self, workspace: &str) -> &[(String, Run)] {
        self.0.get(workspace).map_or(&[], Vec::as_slice)
    }

    pub fn set(&mut self, workspace: &str, script: &str, run: Run) {
        self.forget(workspace, script);
        let all = self.0.entry(workspace.into()).or_default();
        all.push((script.into(), run));
    }

    pub fn forget(&mut self, workspace: &str, script: &str) {
        if let Some(all) = self.0.get_mut(workspace) {
            all.retain(|(name, _)| name != script);
        }
    }

    pub fn forget_all_of(&mut self, workspace: &str) {
        self.0.remove(workspace);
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
        if let Some(run) = run {
            let was_service = run.is_service();
            run.stage = Stage::Stopped { was_service, code };
            return true;
        }
        false
    }

    /// The services that somebody has to look at now.
    pub fn to_probe(&self, now: Instant) -> Vec<Probe> {
        let all = self.0.iter();
        let all = all.flat_map(|(workspace, all)| all.iter().map(move |one| (workspace, one)));
        let due = all.filter_map(|(workspace, (service, run))| match run.stage {
            Stage::Running(Work::Service { port, since, .. })
                if port.0 > 0 && now.saturating_duration_since(since) >= GRACE =>
            {
                Some(Probe {
                    workspace: workspace.clone(),
                    service: service.clone(),
                    terminal: run.terminal.clone(),
                    port,
                })
            }
            _ => None,
        });
        due.collect()
    }

    /// Takes over what was found. Returns the workspaces in which it is not as before, each once.
    pub fn probed(&mut self, found: Vec<(Probe, bool)>) -> Vec<String> {
        let mut changed = vec![];
        for (probe, listens) in found {
            let run = self.get_mut(&probe.workspace, &probe.service);
            // It can have started again in the meantime.
            let run = run.filter(|run| run.terminal == probe.terminal);
            let Some(Stage::Running(Work::Service { health, .. })) = run.map(|run| &mut run.stage)
            else {
                continue;
            };
            let before = health.is_good();
            *health = health.after(listens);
            if health.is_good() != before && !changed.contains(&probe.workspace) {
                changed.push(probe.workspace);
            }
        }
        changed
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
}
