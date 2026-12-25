use std::rc::Rc;

use paseo_command_center::{Entry, Rank};
use paseo_command_center_view::Glyph;
use paseo_protocol::{AgentRewindMode, AgentSnapshotPayloadCapabilities};
use paseo_ui::icon::Icon;

use crate::build::{Made, Section, action};
use crate::{Do, Paseo};

const REWIND: Section = Section {
    source: "rewind",
    name: "rewind",
    rank: Rank::tenths(15),
    title: None,
};

/// What an agent can take back. Only for one that is idle and whose last message can be found.
pub fn rewind(agent: &AgentSnapshotPayloadCapabilities) -> Vec<Rc<Entry<Paseo>>> {
    let ways = [
        (
            agent.supports_rewind_conversation,
            "conversation",
            "Rewind conversation",
            AgentRewindMode::Conversation,
        ),
        (
            agent.supports_rewind_files,
            "files",
            "Rewind files",
            AgentRewindMode::Files,
        ),
        (
            agent.supports_rewind_both,
            "both",
            "Rewind conversation and files",
            AgentRewindMode::Both,
        ),
    ];
    let ways = ways.into_iter().filter(|way| way.0 == Some(true));
    let entries = (0..).zip(ways).map(|(rank, (_, id, title, mode))| {
        let icon = Glyph::Usual(Icon::Undo);
        let found_by: &[_] = match mode {
            AgentRewindMode::Files => &["rewind last turn"],
            _ => &["rewind last turn", "rewind chat"],
        };
        REWIND.action(Made {
            subtitle: Some("This action cannot be undone"),
            ..action(
                format!("rewind:{id}"),
                Rank::from(rank),
                icon,
                title,
                "",
                Do::Rewind(mode),
            )
            .found_by(found_by)
        })
    });
    entries.collect()
}
