//! The daemon that a new project goes to, where there are several.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Window, div, px};
use paseo_ui::control::{Control, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::picker::{Choice, Opens, Picker, PickerEvent};
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::HostId;
use paseo_workspaces::adding::{Known, Target};

use super::AddProject;
use crate::names;
use crate::new_workspace::field::Field;
use crate::new_workspace::hosts::{self, Daemon, Pick};
use crate::new_workspace::{group, opened_by};

/// A daemon that a project can go to, with what is known of the projects there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    pub target: Target,
    /// How it looks in the list of them.
    pub machine: Daemon,
    /// The folders of the projects that there are.
    pub projects: Vec<String>,
    /// Where the last new one went.
    pub last_location: Option<String>,
}

pub(super) fn targets(homes: &[Home]) -> Vec<Target> {
    homes.iter().map(|home| home.target.clone()).collect()
}

pub(super) fn known<'a>(homes: &'a [Home], target: Option<&Target>) -> Known<'a> {
    let own = target.and_then(|target| homes.iter().find(|home| home.target.id == target.id));
    Known {
        projects: own.map_or(&[], |own| &own.projects),
        last_location: own.and_then(|own| own.last_location.as_deref()),
    }
}

pub(super) struct Hosts {
    picker: Entity<Picker<Pick>>,
    _heard: [Subscription; 2],
}

impl Hosts {
    pub(super) fn new(window: &Window, cx: &mut Context<AddProject>) -> Self {
        let sheet = cx.weak_entity();
        let picker = cx.new(|cx| {
            Picker::new(names::ADDING_HOSTS, "Host", Opens::BelowAtEnd, cx)
                .least_width(px(240.))
                .draw_with(move |choice, look, window, cx: &App| {
                    let Some(sheet) = sheet.upgrade() else {
                        return div().into_any_element();
                    };
                    let homes = sheet.read(cx).homes.iter();
                    let machines: Vec<_> = homes.map(|home| home.machine.clone()).collect();
                    hosts::draw(choice, look, &machines, window, cx)
                })
        });
        Self {
            _heard: [
                cx.observe(&picker, |_, _, cx| cx.notify()),
                cx.subscribe_in(&picker, window, AddProject::hear_hosts),
            ],
            picker,
        }
    }

    pub(super) fn is_open(&self, cx: &App) -> bool {
        self.picker.read(cx).is_open()
    }

    /// False if it was not open.
    pub(super) fn close(&self, window: &mut Window, cx: &mut Context<AddProject>) -> bool {
        let is_open = self.is_open(cx);
        if is_open {
            self.picker
                .update(cx, |picker, cx| picker.close(window, cx));
        }
        is_open
    }
}

impl AddProject {
    fn hear_hosts(
        &mut self,
        _: &Entity<Picker<Pick>>,
        event: &PickerEvent<Pick>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let PickerEvent::Picked(Pick::Host(id)) = event {
            self.adding.choose_target(&HostId(id.clone()));
            self.changed(window, cx);
        }
    }

    pub(super) fn follow_hosts(&self, window: &mut Window, cx: &mut Context<Self>) {
        let machine = |target: &Target| {
            let own = self.homes.iter().find(|home| home.target.id == target.id)?;
            Some(own.machine.clone())
        };
        let machines: Vec<_> = self.adding.targets().filter_map(machine).collect();
        if self.adding.is_running() || machines.len() < 2 {
            self.hosts.close(window, cx);
        }
        let choices = machines.into_iter().map(|host| {
            let name = names::adding_host(&host.id);
            Choice::new(Pick::Host(host.id), host.label).named(name)
        });
        let choices = choices.collect();
        let chosen = self.adding.target();
        let chosen = chosen.map(|target| Pick::Host(target.id.0.clone()));
        self.hosts
            .picker
            .update(cx, |picker, cx| picker.show(choices, chosen, cx));
    }

    /// The button for it. `None` if there is nothing to choose.
    pub(super) fn draw_host(&self, window: &Window, cx: &App) -> Option<Control> {
        let chosen = self.adding.target()?;
        let own = self.homes.iter().find(|home| home.target.id == chosen.id)?;
        if self.adding.targets().count() < 2 {
            return None;
        }
        let name = names::ADDING_HOST;
        let mark = hosts::mark(&own.machine, group(&name), false, cx.theme());
        let field = Field {
            label: "Host",
            spoken: Some("Project host"),
            hint: Tooltip::new("Host", Side::Top),
            icon: mark.into_any_element(),
            before: None,
            value: own.machine.label.clone(),
            after: None,
            is_disabled: self.adding.is_running(),
            name,
        };
        let group = group(&field.name);
        let field = field.draw(group, false, window, cx);
        Some(opened_by(field, &self.hosts.picker))
    }
}
