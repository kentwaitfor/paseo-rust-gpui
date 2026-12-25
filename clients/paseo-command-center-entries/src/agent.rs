use std::rc::Rc;

use paseo_command_center::{Entry, Rank, Shown, SublistName};
use paseo_command_center_view::Glyph;
use paseo_composer::controls::{Controls, Shape, ToggleOption};
use paseo_composer::models::{Models, Provider};
use paseo_composer_view::{mode_icon, option_icon};
use paseo_ui::icon::Icon;

use crate::build::{Choice, Made, Section, action};
use crate::{Do, Paseo};

const AGENT: Section = Section {
    source: "agent",
    name: "agent",
    rank: Rank::tenths(-5),
    title: Some("Agent"),
};

const MODELS: Section = part("models", 0);
const THINKING: Section = part("thinking", 11);
const MODES: Section = part("modes", 12);
const PLAN: Section = part("plan-mode", 13);
const FAST: Section = part("fast-mode", 14);

const fn part(name: &'static str, tenths: i32) -> Section {
    Section {
        source: "agent",
        name,
        rank: Rank::tenths(tenths),
        title: None,
    }
}

/// What one can change about the agent whose message box is there.
pub fn agent(now: &Controls) -> Vec<Rc<Entry<Paseo>>> {
    let mut entries: Vec<_> = switch_model(now).into_iter().collect();
    entries.extend(thinking(now));
    entries.extend(modes(now));
    entries.extend(plan(now));
    entries.extend(fast(now));
    entries
}

/// `None` if there is no model to choose.
fn switch_model(now: &Controls) -> Option<Rc<Entry<Paseo>>> {
    let offer = &now.models;
    let mut value = None;
    // The agent's own provider is first.
    let is_own = |provider: &&Provider| provider.id == offer.provider;
    let own = offer.providers.iter().filter(is_own);
    let others = offer.providers.iter().filter(|other| !is_own(other));
    let rows = own
        .chain(others)
        .flat_map(|provider| match &provider.models {
            Models::Ready(rows) => &rows[..],
            Models::Loading | Models::Failed(_) => &[],
        });
    let rows = rows.filter(|row| !row.model.is_empty());
    let entries = (0..).zip(rows).map(|(rank, row)| {
        let is_chosen = row.provider == offer.provider && row.model == offer.model;
        if is_chosen {
            value = Some(row.label.clone());
        }
        let choice = Choice {
            id: format!("{}:{}", row.provider, row.model),
            path: vec![row.provider_label.clone(), row.label.clone()],
            icon: Glyph::Usual(Icon::of_provider(&row.provider)),
            is_chosen,
            does: Do::Model {
                provider: row.provider.clone(),
                model: row.model.clone(),
            },
        };
        let keywords = vec![row.model.clone()];
        let choice = unless_chosen(choice);
        MODELS.choice(Rank::from(rank), Shown::Always, keywords, choice)
    });
    let entries: Vec<_> = entries.collect();
    if entries.is_empty() {
        return None;
    }
    let icon = Glyph::Usual(match &*offer.provider {
        "" => Icon::Bot,
        provider => Icon::of_provider(provider),
    });
    let made = action(
        "switch-model",
        Rank::from(0),
        icon,
        "Switch model",
        "",
        Do::Nothing,
    )
    .always()
    .found_by(&["Model", "switch model change model set model select model"])
    .opens(SublistName::Models, "Search models...", entries);
    Some(AGENT.action(Made { value, ..made }))
}

/// Choosing what is chosen changes nothing.
fn unless_chosen(choice: Choice) -> Choice {
    Choice {
        does: if choice.is_chosen {
            Do::Nothing
        } else {
            choice.does
        },
        ..choice
    }
}

/// Values of one thing, such as "Mode › Build".
fn choices(
    section: &Section,
    label: &str,
    keywords: &str,
    choices: impl IntoIterator<Item = Choice>,
) -> Vec<Rc<Entry<Paseo>>> {
    let choices = (0..).zip(choices).map(|(rank, mut choice)| {
        choice.path.insert(0, label.into());
        let choice = unless_chosen(choice);
        section.choice(
            Rank::from(rank),
            Shown::WhenTyped,
            vec![keywords.into()],
            choice,
        )
    });
    choices.collect()
}

fn thinking(now: &Controls) -> Vec<Rc<Entry<Paseo>>> {
    let levels = &now.chosen.levels;
    // One alone is no choice.
    let levels = if levels.len() > 1 { &levels[..] } else { &[] };
    let levels = levels.iter().map(|level| Choice {
        id: level.id.clone(),
        path: vec![level.label.clone()],
        icon: Glyph::Usual(Icon::Brain),
        is_chosen: now.chosen.level.as_ref() == Some(&level.id),
        does: agent_does(paseo_client::directory::Choice::Thinking(level.id.clone())),
    });
    let keywords = "reasoning effort thinking think";
    choices(&THINKING, "Thinking", keywords, levels)
}

const fn agent_does(choice: paseo_client::directory::Choice) -> Do {
    Do::Agent(choice)
}

fn mode(id: &str) -> Do {
    agent_does(paseo_client::directory::Choice::Mode(id.into()))
}

/// Those that plan are in [`plan`].
fn modes(now: &Controls) -> Vec<Rc<Entry<Paseo>>> {
    let modes = now.modes.iter().filter(|mode| !mode.only_plans);
    let modes = modes.map(|own| Choice {
        id: own.id.clone(),
        path: vec![own.label.clone()],
        icon: Glyph::Usual(mode_icon(own.sign)),
        is_chosen: now.mode.as_ref() == Some(&own.id),
        does: mode(&own.id),
    });
    choices(&MODES, "Mode", "access permission approval mode", modes)
}

/// Something that is on or off, and what turns it on and off.
fn switch(icon: Icon, is_on: bool, on: Do, off: Do) -> [Choice; 2] {
    let state = |id: &str, label: &str, is_chosen, does| Choice {
        id: id.into(),
        path: vec![label.into()],
        icon: Glyph::Usual(icon),
        is_chosen,
        does,
    };
    [
        state("on", "On", is_on, on),
        state("off", "Off", !is_on, off),
    ]
}

fn toggle(option: &ToggleOption) -> [Choice; 2] {
    let set = |is_on: bool| {
        let choice = paseo_client::directory::Choice::Option(option.key.clone(), is_on.into());
        agent_does(choice)
    };
    let icon = option_icon(option.icon.as_deref());
    switch(icon, option.is_on, set(true), set(false))
}

fn option<'a>(now: &'a Controls, key: &str) -> Option<&'a ToggleOption> {
    now.options.iter().find_map(|option| match option {
        Shape::Toggle(option) if option.key == key => Some(option),
        _ => None,
    })
}

/// Some providers have an option for it, and others a mode.
fn plan(now: &Controls) -> Vec<Rc<Entry<Paseo>>> {
    let states = option(now, "plan_mode").map(toggle).or_else(|| {
        let (plan, back) = now.plan_mode()?;
        let is_on = now.mode.as_ref() == Some(&plan.id);
        Some(switch(
            Icon::ListTodo,
            is_on,
            mode(&plan.id),
            mode(&back.id),
        ))
    });
    let states = states.into_iter().flatten();
    choices(&PLAN, "Plan mode", "plan planning plan mode", states)
}

fn fast(now: &Controls) -> Vec<Rc<Entry<Paseo>>> {
    let states = option(now, "fast_mode").map(toggle);
    let states = states.into_iter().flatten();
    choices(&FAST, "Fast", "fast speed low latency", states)
}
