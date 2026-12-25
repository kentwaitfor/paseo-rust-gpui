//! Which service has which port. A service keeps its port while its workspace is there, so that the
//! others find it, and gets a new one when it starts again after a stop.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::Port;

/// How often Paseo asks for a port that nobody has.
pub const TRIES: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortError {
    #[error("Service '{service}' has a duplicate port {port}")]
    Twice { service: String, port: Port },
    #[error("Could not allocate a unique port for service '{0}' after {TRIES} attempts")]
    NoneFree(String),
    #[error("Workspace service port plan was released while being created for '{0}'")]
    Released(String),
}

/// The ports of all workspaces.
#[derive(Debug, Default)]
pub struct Ports {
    plans: HashMap<String, BTreeMap<String, Port>>,
    /// The ports that Paseo chose, with the workspace and the service that have them.
    chosen: HashMap<Port, (String, String)>,
    /// Workspaces with a [`Draft`], and whether they were put away since.
    drafts: HashMap<String, bool>,
}

/// New ports for a workspace. There may be only one at a time for each, and [`Ports::finish`] or
/// [`Ports::give_up`] has to end it.
#[derive(Debug)]
pub struct Draft {
    workspace: String,
    plan: BTreeMap<String, Port>,
    /// The services that need a port, the next one last.
    open: Vec<String>,
    /// The ports that the project chose.
    fixed: HashSet<Port>,
}

impl Draft {
    /// The next service that needs a port.
    pub fn next(&self) -> Option<&str> {
        self.open.last().map(String::as_str)
    }
}

impl Ports {
    pub fn of(&self, workspace: &str) -> BTreeMap<String, Port> {
        self.plans.get(workspace).cloned().unwrap_or_default()
    }

    /// Plans ports for the services that have none, and another one for `renewed`. A port that the
    /// project chose comes with its service.
    pub fn begin(
        &mut self,
        workspace: &str,
        services: &[(String, Option<Port>)],
        renewed: Option<&str>,
    ) -> Result<Draft, PortError> {
        let mut plan = self.of(workspace);
        if let Some(renewed) = renewed {
            plan.remove(renewed);
        }
        let mut fixed: HashSet<Port> = plan.values().copied().collect();
        let mut open = vec![];
        for (service, port) in services {
            if plan.contains_key(service) {
                continue;
            }
            let Some(port) = *port else {
                open.push(service.clone());
                continue;
            };
            if !fixed.insert(port) {
                let service = service.clone();
                return Err(PortError::Twice { service, port });
            }
            plan.insert(service.clone(), port);
        }
        open.reverse();
        self.drafts.insert(workspace.into(), false);
        Ok(Draft {
            workspace: workspace.into(),
            plan,
            open,
            fixed,
        })
    }

    /// The ports that the next service of a draft cannot have.
    pub fn unavailable(&self, draft: &Draft) -> HashSet<Port> {
        let others = self.chosen.iter();
        let others = others.filter(|(_, owner)| !is_next(draft, owner));
        let others = others.map(|(port, _)| *port);
        others.chain(draft.fixed.iter().copied()).collect()
    }

    /// Gives a port to the next service of a draft. `false` if another one has it.
    pub fn take(&mut self, draft: &mut Draft, port: Port) -> bool {
        if self.unavailable(draft).contains(&port) {
            return false;
        }
        if let Some(service) = draft.open.pop() {
            let owner = (draft.workspace.clone(), service.clone());
            self.chosen.insert(port, owner);
            draft.fixed.insert(port);
            draft.plan.insert(service, port);
        }
        true
    }

    /// Makes the ports of a draft those of its workspace, and returns all of them.
    pub fn finish(&mut self, draft: Draft) -> Result<BTreeMap<String, Port>, PortError> {
        let is_released = self.drafts.remove(&draft.workspace) == Some(true);
        if is_released {
            self.tidy(&draft.workspace);
            return Err(PortError::Released(draft.workspace));
        }
        let mut plan = self.of(&draft.workspace);
        plan.extend(draft.plan);
        self.plans.insert(draft.workspace.clone(), plan.clone());
        self.tidy(&draft.workspace);
        Ok(plan)
    }

    pub fn give_up(&mut self, draft: Draft) {
        self.drafts.remove(&draft.workspace);
        self.tidy(&draft.workspace);
    }

    /// The workspace is put away.
    pub fn release(&mut self, workspace: &str) {
        if let Some(is_released) = self.drafts.get_mut(workspace) {
            *is_released = true;
        }
        self.plans.remove(workspace);
        self.tidy(workspace);
    }

    /// Lets go of the ports that are not in the plan of the workspace.
    fn tidy(&mut self, workspace: &str) {
        let plan = self.plans.get(workspace);
        self.chosen.retain(|port, (owner, service)| {
            let has = |plan: &BTreeMap<_, _>| plan.get(service) == Some(port);
            owner != workspace || plan.is_some_and(has)
        });
    }
}

fn is_next(draft: &Draft, (workspace, service): &(String, String)) -> bool {
    *workspace == draft.workspace && draft.next() == Some(service)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn services(all: &[(&str, Option<i64>)]) -> Vec<(String, Option<Port>)> {
        let all = all.iter();
        all.map(|(name, port)| ((*name).into(), port.map(Port)))
            .collect()
    }

    /// Plans with these ports, one after the other.
    fn plan(
        ports: &mut Ports,
        workspace: &str,
        all: &[(&str, Option<i64>)],
        renewed: Option<&str>,
        offered: &[i64],
    ) -> Result<Vec<(String, i64)>, PortError> {
        let mut draft = ports.begin(workspace, &services(all), renewed)?;
        let mut offered = offered.iter();
        while draft.next().is_some() {
            let Some(port) = offered.next() else {
                ports.give_up(draft);
                return Err(PortError::NoneFree("none left".into()));
            };
            ports.take(&mut draft, Port(*port));
        }
        assert_eq!(offered.next(), None);
        let plan = ports.finish(draft)?.into_iter();
        Ok(plan.map(|(name, port)| (name, port.0)).collect())
    }

    fn expect(all: &[(&str, i64)]) -> Result<Vec<(String, i64)>, PortError> {
        let all = all.iter();
        Ok(all.map(|(name, port)| ((*name).into(), *port)).collect())
    }

    #[test]
    fn a_workspace_keeps_its_ports_and_gets_more_for_new_services() {
        let mut ports = Ports::default();
        let two = [("api", None), ("web", None)];
        let planned = plan(&mut ports, "w", &two, None, &[1, 1, 2]);
        assert_eq!(planned, expect(&[("api", 1), ("web", 2)]));
        let three = [("api", None), ("web", None), ("docs", Some(9))];
        let planned = plan(&mut ports, "w", &three, None, &[]);
        assert_eq!(planned, expect(&[("api", 1), ("docs", 9), ("web", 2)]));
        // Only the one that starts again gets another port, and its old one is free then.
        let again = [("api", None)];
        let planned = plan(&mut ports, "w", &again, Some("api"), &[2, 9, 3]);
        assert_eq!(planned, expect(&[("api", 3), ("docs", 9), ("web", 2)]));
        assert_eq!(
            plan(&mut ports, "v", &[("x", None)], None, &[3, 1]),
            expect(&[("x", 1)])
        );
    }

    #[test]
    fn a_port_of_the_project_is_kept_for_its_service() {
        let mut ports = Ports::default();
        let all = [("api", None), ("web", Some(5))];
        assert_eq!(
            plan(&mut ports, "w", &all, None, &[5, 6]),
            expect(&[("api", 6), ("web", 5)])
        );
        let twice = ports.begin("w", &services(&[("docs", Some(6))]), None);
        let error = twice.unwrap_err().to_string();
        assert_eq!(error, "Service 'docs' has a duplicate port 6");
        // The project may choose the port of another workspace.
        let same = [("web", Some(6))];
        assert_eq!(
            plan(&mut ports, "v", &same, None, &[]),
            expect(&[("web", 6)])
        );
    }

    #[test]
    fn nothing_is_left_of_a_plan_that_failed() {
        let mut ports = Ports::default();
        plan(&mut ports, "w", &[("api", None)], None, &[1]).unwrap();
        let two = [("web", None), ("docs", None)];
        plan(&mut ports, "w", &two, None, &[2]).unwrap_err();
        plan(&mut ports, "w", &[("api", None)], Some("api"), &[]).unwrap_err();
        assert_eq!(
            plan(&mut ports, "v", &[("x", None)], None, &[1, 2]),
            expect(&[("x", 2)])
        );
    }

    #[test]
    fn a_workspace_that_is_put_away_gives_its_ports_back() {
        let mut ports = Ports::default();
        plan(&mut ports, "w", &[("api", None)], None, &[1]).unwrap();
        ports.release("w");
        plan(&mut ports, "v", &[("api", None)], None, &[1]).unwrap();

        let mut draft = ports.begin("w", &services(&[("api", None)]), None).unwrap();
        ports.release("w");
        assert!(ports.take(&mut draft, Port(2)));
        assert_eq!(ports.finish(draft), Err(PortError::Released("w".into())));
        plan(&mut ports, "v", &[("web", None)], None, &[2]).unwrap();
    }
}
