//! The options that a provider has for its agents, such as a fast mode.

use paseo_protocol::{
    AgentOptionChoice, AgentOptionControl, AgentOptionSelectControl,
    AgentOptionSelectControlDesktopTrigger, AgentOptionToggleControl, AgentSnapshotPayload,
};
use serde_json::Value;

use super::room::Width;

/// An option, and what is chosen.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Toggle(ToggleOption),
    Select(SelectOption),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToggleOption {
    pub key: String,
    pub label: String,
    pub icon: Option<String>,
    /// What Paseo says of it when the mouse is over it.
    pub tooltip: String,
    pub is_on: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption {
    pub key: String,
    pub label: String,
    pub icon: Option<String>,
    pub tooltip: String,
    pub chosen: Option<String>,
    pub choices: Vec<AgentOptionChoice>,
    /// The button has no name.
    pub is_icon: bool,
    /// Something else than usual is chosen.
    pub is_changed: bool,
}

/// The color of an option that is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Highlight {
    Blue,
    Green,
    Purple,
    Yellow,
}

pub fn highlight(key: &str) -> Option<Highlight> {
    Some(match key {
        "fast_mode" | "service_tier" => Highlight::Yellow,
        "auto_accept" => Highlight::Green,
        "ultracode" => Highlight::Purple,
        "plan_mode" => Highlight::Blue,
        _ => return None,
    })
}

/// The options of an agent.
pub fn options(agent: &AgentSnapshotPayload) -> Vec<Shape> {
    let controls = agent.controls.as_deref().unwrap_or_default();
    shapes(controls, |key| {
        agent.options.as_ref().and_then(|all| all.get(key))
    })
}

/// `value` finds what is chosen, by the key of the option.
pub(crate) fn shapes<'a>(
    controls: &[AgentOptionControl],
    value: impl Fn(&str) -> Option<&'a Value>,
) -> Vec<Shape> {
    controls
        .iter()
        .map(|control| match control {
            AgentOptionControl::Toggle(control) => {
                Shape::Toggle(toggle(control, value(&control.key)))
            }
            AgentOptionControl::Select(control) => {
                Shape::Select(select(control, value(&control.key)))
            }
        })
        .collect()
}

fn toggle(control: &AgentOptionToggleControl, value: Option<&Value>) -> ToggleOption {
    let is_on = value.and_then(Value::as_bool);
    let is_on = is_on.or(control.default_value).unwrap_or_default();
    let state = if is_on { "On" } else { "Off" };
    let tooltip = control.tooltip.clone();
    ToggleOption {
        key: control.key.clone(),
        label: control.label.clone(),
        icon: control.icon.clone(),
        tooltip: tooltip.unwrap_or_else(|| format!("{}: {state}", control.label)),
        is_on,
    }
}

fn select(control: &AgentOptionSelectControl, value: Option<&Value>) -> SelectOption {
    let is_choice = |value: &&str| control.choices.iter().any(|one| one.value == **value);
    let chosen = value.and_then(Value::as_str).filter(is_choice);
    let usual = control.default_value.as_deref();
    let chosen = chosen.or(usual);
    let is_icon = control.desktop_trigger == Some(AgentOptionSelectControlDesktopTrigger::Icon);
    let mut option = SelectOption {
        key: control.key.clone(),
        label: control.label.clone(),
        icon: control.icon.clone(),
        tooltip: String::new(),
        chosen: chosen.map(Into::into),
        choices: control.choices.clone(),
        is_icon,
        is_changed: chosen.is_some() && chosen != usual,
    };
    option.tooltip = if is_icon {
        format!("{}: {}", option.label, option.name())
    } else {
        let tooltip = control.tooltip.as_ref();
        tooltip.unwrap_or(&control.label).clone()
    };
    option
}

impl SelectOption {
    /// What is chosen, for people.
    pub fn name(&self) -> &str {
        let chosen = self.chosen.as_deref();
        let choice = self.choices.iter().find(|one| Some(&*one.value) == chosen);
        choice.map_or(&self.label, |choice| &choice.label)
    }
}

impl Shape {
    pub fn key(&self) -> &str {
        match self {
            Self::Toggle(option) => &option.key,
            Self::Select(option) => &option.key,
        }
    }

    pub fn width(&self) -> Width {
        match self {
            Self::Select(option) if !option.is_icon => Width::Name(option.name().chars().count()),
            Self::Toggle(_) | Self::Select(_) => Width::Icon,
        }
    }

    /// The color of its icon, if it has one now.
    pub fn highlight(&self) -> Option<Highlight> {
        let is_active = match self {
            Self::Toggle(option) => option.is_on,
            Self::Select(option) => option.is_changed,
        };
        highlight(self.key()).filter(|_| is_active)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn shape(control: Value, value: Option<Value>) -> Shape {
        match serde_json::from_value(control).unwrap() {
            AgentOptionControl::Toggle(control) => Shape::Toggle(toggle(&control, value.as_ref())),
            AgentOptionControl::Select(control) => Shape::Select(select(&control, value.as_ref())),
        }
    }

    #[test]
    fn a_toggle_is_what_the_daemon_says_or_else_its_usual_value() {
        let shown = |value, usual: Option<bool>| {
            let mut control = json!({ "type": "toggle", "key": "fast_mode", "label": "Fast" });
            if let Some(usual) = usual {
                control["defaultValue"] = usual.into();
            }
            let Shape::Toggle(option) = shape(control, value) else {
                panic!("not a toggle");
            };
            let color = Shape::Toggle(option.clone()).highlight();
            (option.is_on, option.tooltip, color)
        };
        let on = (true, "Fast: On".into(), Some(Highlight::Yellow));
        let off = (false, "Fast: Off".into(), None);
        assert_eq!(shown(Some(json!(true)), None), on);
        assert_eq!(shown(None, Some(true)), on);
        assert_eq!(shown(Some(json!("yes")), None), off);
        assert_eq!(shown(Some(json!(false)), Some(true)), off);
    }

    #[test]
    fn a_choice_that_does_not_exist_does_not_count() {
        let shown = |value: &str, trigger: &str| {
            let control = json!({
                "type": "select",
                "key": "service_tier",
                "label": "Speed",
                "tooltip": "How fast",
                "desktopTrigger": trigger,
                "defaultValue": "default",
                "choices": [
                    { "value": "default", "label": "Standard" },
                    { "value": "fast", "label": "Priority" },
                ],
            });
            let shape = shape(control, Some(json!(value)));
            let Shape::Select(option) = &shape else {
                panic!("nothing to choose");
            };
            let color = shape.highlight().is_some();
            (
                option.name().to_owned(),
                option.tooltip.clone(),
                shape.width(),
                color,
            )
        };
        let icon = |name: &str, color| (name.into(), format!("Speed: {name}"), Width::Icon, color);
        assert_eq!(shown("fast", "icon"), icon("Priority", true));
        assert_eq!(shown("gone", "icon"), icon("Standard", false));
        let named = ("Priority".into(), "How fast".into(), Width::Name(8), true);
        assert_eq!(shown("fast", "label"), named);
    }
}
