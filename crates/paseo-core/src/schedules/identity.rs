//! When two schedules are the same one. An agent that registers its schedule again changes the one
//! it has, and does not get a second.

use super::{NewAgent, Schedule, Status, Target};

/// Whether a schedule has this name and does the same thing. What happens after a run doesn't
/// count.
pub fn same_name_and_target(schedule: &Schedule, name: &str, target: &Target) -> bool {
    let own_name = schedule.name.as_deref().map(str::trim);
    schedule.status != Status::Completed
        && own_name == Some(name.trim())
        && what_runs(&schedule.target) == what_runs(target)
}

fn what_runs(target: &Target) -> Target {
    match target {
        Target::Agent(agent) => Target::Agent(agent.clone()),
        Target::NewAgent(config) => Target::NewAgent(Box::new(NewAgent {
            archive_on_finish: None,
            ..*config.clone()
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::schedule;
    use super::*;

    fn new_agent(archive_on_finish: Option<bool>) -> Target {
        Target::NewAgent(Box::new(NewAgent {
            provider: "mock".into(),
            cwd: "/top".into(),
            mode: None,
            model: None,
            thinking: None,
            archive_on_finish,
            isolation: None,
            title: None,
            provider_options: None,
            feature_values: None,
            system_prompt: None,
            mcp_servers: None,
        }))
    }

    #[test]
    fn a_name_and_a_target_make_a_schedule() {
        let mut saved = schedule();
        saved.name = Some(" Daily ".into());
        saved.target = new_agent(Some(false));
        assert!(same_name_and_target(&saved, "Daily", &new_agent(None)));
        assert!(!same_name_and_target(&saved, "Weekly", &new_agent(None)));
        assert!(!same_name_and_target(
            &saved,
            "Daily",
            &Target::Agent("a".into())
        ));
        saved.status = Status::Completed;
        assert!(!same_name_and_target(&saved, "Daily", &new_agent(None)));
    }
}
