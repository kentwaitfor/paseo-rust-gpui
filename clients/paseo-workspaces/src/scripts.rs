//! The scripts of a workspace, which its `paseo.json` names. Some are services, such as a web
//! server, and run until somebody stops them.

use std::collections::{BTreeMap, BTreeSet};

use paseo_client::terminals;
use paseo_protocol::{
    WorkspaceScriptHealth, WorkspaceScriptLifecycle, WorkspaceScriptPayload,
    WorkspaceScriptPayloadType,
};

use crate::key::WorkspaceKey;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub name: String,
    pub is_service: bool,
    pub stage: Stage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Stopped {
        /// `None` if it did not run yet.
        exit_code: Option<i64>,
    },
    Running {
        /// As a service says it of itself.
        is_healthy: Option<bool>,
        /// The terminal that it runs in, as long as that is there.
        terminal: Option<String>,
        /// Where a service can be reached.
        link: Option<Link>,
    },
}

/// How a script is, in one color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Idle,
    Running,
    Healthy,
    Unhealthy,
}

/// The page of a service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub label: String,
    pub url: String,
}

impl Script {
    /// All of a workspace. `host` is the machine of its daemon as a URL has it, if the app reaches
    /// that directly.
    pub fn all(
        said: &[WorkspaceScriptPayload],
        terminals: &terminals::List,
        host: Option<&str>,
    ) -> Vec<Self> {
        let read = |said: &WorkspaceScriptPayload| Self::read(said, terminals, host);
        said.iter().map(read).collect()
    }

    fn read(
        said: &WorkspaceScriptPayload,
        terminals: &terminals::List,
        host: Option<&str>,
    ) -> Self {
        let is_service = said.r#type != Some(WorkspaceScriptPayloadType::Script);
        let terminal = said.terminal_id.clone().flatten();
        let stage = match said.lifecycle {
            WorkspaceScriptLifecycle::Running => Stage::Running {
                is_healthy: said.health.map(|health| match health {
                    WorkspaceScriptHealth::Healthy => true,
                    WorkspaceScriptHealth::Unhealthy => false,
                }),
                terminal: terminal.filter(|id| terminals.get(id).is_some()),
                link: said
                    .port
                    .filter(|_| is_service)
                    .map(|port| Link::to(host, port)),
            },
            WorkspaceScriptLifecycle::Stopped => Stage::Stopped {
                exit_code: said.exit_code.flatten().map(|code| code.0 as i64),
            },
        };
        Self {
            name: said.script_name.clone(),
            is_service,
            stage,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Running { .. })
    }

    pub fn tone(&self) -> Tone {
        match self.stage {
            Stage::Stopped { .. } => Tone::Idle,
            Stage::Running { is_healthy, .. } => match is_healthy.filter(|_| self.is_service) {
                None => Tone::Running,
                Some(true) => Tone::Healthy,
                Some(false) => Tone::Unhealthy,
            },
        }
    }
}

impl Tone {
    /// Of all scripts together. One service that is not well counts for all of them, and they are
    /// well only if every one of those that run says so.
    pub fn of_all(scripts: &[Script]) -> Self {
        let running = || scripts.iter().filter(|script| script.is_running());
        if running().next().is_none() {
            return Self::Idle;
        }
        let services = running().filter(|script| script.is_service);
        let services: Vec<_> = services.map(Script::tone).collect();
        if services.contains(&Self::Unhealthy) {
            Self::Unhealthy
        } else if !services.is_empty() && services.iter().all(|tone| *tone == Self::Healthy) {
            Self::Healthy
        } else {
            Self::Running
        }
    }
}

impl Link {
    fn to(host: Option<&str>, port: i64) -> Self {
        let host = match host {
            None | Some("127.0.0.1" | "[::1]") => "localhost",
            Some(host) => host,
        };
        let label = format!("{host}:{port}");
        Self {
            url: format!("http://{label}"),
            label,
        }
    }
}

/// The scripts that stop only to start again. Each one starts once the daemon says that it has
/// stopped.
#[derive(Debug, Default)]
pub struct Restarts(BTreeMap<WorkspaceKey, BTreeSet<String>>);

impl Restarts {
    /// Somebody has to stop it now.
    pub fn begin(&mut self, workspace: &WorkspaceKey, script: &str) {
        let scripts = self.0.entry(workspace.clone()).or_default();
        scripts.insert(script.into());
    }

    /// It could not be stopped.
    pub fn give_up(&mut self, workspace: &WorkspaceKey, script: &str) {
        if let Some(scripts) = self.0.get_mut(workspace) {
            scripts.remove(script);
        }
    }

    /// The workspaces with such scripts.
    pub fn workspaces(&self) -> impl Iterator<Item = &WorkspaceKey> {
        let some = |(key, scripts): (_, &BTreeSet<String>)| (!scripts.is_empty()).then_some(key);
        self.0.iter().filter_map(some)
    }

    /// Gives those that have stopped by now, and forgets them.
    pub fn due(
        &mut self,
        workspace: &WorkspaceKey,
        said: &[WorkspaceScriptPayload],
    ) -> Vec<String> {
        let Some(waiting) = self.0.get_mut(workspace) else {
            return Vec::new();
        };
        let stopped = said
            .iter()
            .filter(|script| script.lifecycle != WorkspaceScriptLifecycle::Running);
        let names = stopped.map(|script| &script.script_name);
        names
            .filter(|name| waiting.remove(*name))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::key::HostId;

    fn said(name: &str, lifecycle: &str, more: &Value) -> WorkspaceScriptPayload {
        let mut said = json!({
            "scriptName": name, "type": "service", "hostname": "h", "port": 3000,
            "lifecycle": lifecycle, "health": null, "terminalId": "t",
        });
        let own = said.as_object_mut().unwrap();
        own.extend(more.as_object().unwrap().clone());
        serde_json::from_value(said).unwrap()
    }

    fn read(said: &WorkspaceScriptPayload, host: Option<&str>) -> Script {
        let list = terminals::List::default();
        Script::all(std::slice::from_ref(said), &list, host).remove(0)
    }

    #[test]
    fn only_a_running_service_tells_how_healthy_it_is() {
        for (lifecycle, more, tone) in [
            ("stopped", json!({ "health": "healthy" }), Tone::Idle),
            ("running", json!({}), Tone::Running),
            ("running", json!({ "health": "healthy" }), Tone::Healthy),
            ("running", json!({ "health": "unhealthy" }), Tone::Unhealthy),
            (
                "running",
                json!({ "health": "unhealthy", "type": "script" }),
                Tone::Running,
            ),
        ] {
            let script = read(&said("web", lifecycle, &more), None);
            assert_eq!(script.tone(), tone, "{lifecycle} {more}");
        }
    }

    #[test]
    fn a_running_service_has_a_link_to_the_machine_of_its_daemon() {
        let link = |more: &Value, host| match read(&said("web", "running", more), host).stage {
            Stage::Running { link, .. } => link.map(|link| link.url),
            Stage::Stopped { .. } => None,
        };
        for (host, url) in [
            (None, "http://localhost:3000"),
            (Some("127.0.0.1"), "http://localhost:3000"),
            (Some("[::1]"), "http://localhost:3000"),
            (Some("dev.example.com"), "http://dev.example.com:3000"),
            (Some("[fd00::2]"), "http://[fd00::2]:3000"),
        ] {
            assert_eq!(link(&json!({}), host).as_deref(), Some(url));
        }
        assert_eq!(link(&json!({ "port": null }), None), None);
        assert_eq!(link(&json!({ "type": "script" }), None), None);
    }

    #[test]
    fn a_script_starts_again_once_it_has_stopped() {
        let key = |id: &str| WorkspaceKey {
            host: HostId("host".into()),
            id: id.into(),
        };
        let (own, other) = (key("own"), key("other"));
        let (runs, stopped) = (
            said("web", "running", &json!({})),
            said("web", "stopped", &json!({})),
        );
        let mut restarts = Restarts::default();
        restarts.begin(&own, "web");
        assert_eq!(restarts.workspaces().collect::<Vec<_>>(), [&own]);
        assert!(restarts.due(&own, &[runs]).is_empty());
        assert!(
            restarts
                .due(&other, std::slice::from_ref(&stopped))
                .is_empty()
        );
        assert_eq!(restarts.due(&own, std::slice::from_ref(&stopped)), ["web"]);
        assert!(
            restarts
                .due(&own, std::slice::from_ref(&stopped))
                .is_empty()
        );

        restarts.begin(&own, "web");
        restarts.give_up(&own, "web");
        assert_eq!(restarts.workspaces().count(), 0);
        assert!(restarts.due(&own, &[stopped]).is_empty());
    }
}
