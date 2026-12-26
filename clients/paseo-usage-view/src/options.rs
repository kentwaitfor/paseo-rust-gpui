//! What the user can set, in the menu of the dialog and of the page.

use gpui::prelude::*;
use gpui::{App, Context, Entity, Window, div};
use paseo_ui::alert;
use paseo_ui::card::{Room, Texts, row};
use paseo_ui::control::Press;
use paseo_ui::host_icon::Reach;
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item};
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::segments::{Segment, close_segments};
use paseo_ui::switch::switch;
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_usage::{DisplayAs, Preferences, Report, ReportId};

use crate::known::{Usage, UsageEvent};
use crate::names;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    Host(String),
    /// Whether the card with this ID is to see.
    Source(ReportId, bool),
}

/// What is in the menu for this `host`.
pub(crate) fn entries(
    usage: &Usage,
    host: Option<&str>,
    has_choice: bool,
    fields: &Entity<Fields>,
) -> Vec<Entry<Choice>> {
    let hosts = has_choice.then(|| {
        let each = usage.connected().into_iter().map(|own| {
            let id = &own.host.id;
            let choice = Choice::Host(id.clone());
            Item::new(names::host_choice(id), own.host.label.clone(), choice)
                .host(own.machine, Reach::Online)
                .chosen(Some(id.as_str()) == host)
                .into()
        });
        let label = host.map(|host| usage.label(host)).unwrap_or_default();
        let hosts = Item::submenu(names::OPTIONS_HOST, "Host", each.collect());
        hosts.value(label).into()
    });
    let preferences = usage.preferences();
    let reports = host.map(|host| usage.all(host)).unwrap_or_default();
    let reports = preferences.arranged(reports);
    let sources = (!reports.is_empty()).then(|| {
        let shown = reports.iter().filter(|own| preferences.shows(own)).count();
        let count = format!("{shown} of {}", reports.len());
        let each = reports.iter().map(|own| source(own, preferences).into());
        let sources = Item::submenu(names::OPTIONS_SOURCES, "Sources", each.collect());
        sources.value(count).into()
    });
    let fields = Entry::Content(fields.clone().into());
    hosts.into_iter().chain(sources).chain([fields]).collect()
}

fn source(report: &Report, preferences: &Preferences) -> Item<Choice> {
    let is_on = preferences.shows(report);
    let choice = Choice::Source(report.id.clone(), !is_on);
    let name = names::source_choice(&report.id);
    let item = Item::new(name, report.source_label.clone(), choice);
    let item = match &report.icon {
        Some(text) => item.drawing(text.clone(), icon::SM),
        None => item.icon_of(Icon::Gauge, icon::SM),
    };
    let account = report.account.as_deref().filter(|own| !own.is_empty());
    let is_inactive = !is_on && report.is_on == Some(false);
    let known = [account, is_inactive.then_some("Provider inactive")];
    let known: Vec<_> = known.into_iter().flatten().collect();
    let item = if known.is_empty() {
        item
    } else {
        item.description(known.join(" · "))
    };
    item.chosen(is_on).stays_open()
}

/// The rows below the menus of the hosts and the sources.
pub(crate) struct Fields {
    usage: Entity<Usage>,
    host: Option<String>,
    /// Whether there is something above them.
    has_line: bool,
    /// Why the setting of the host did not change.
    problem: Option<String>,
}

impl Fields {
    pub(crate) const fn new(usage: Entity<Usage>) -> Self {
        Self {
            usage,
            host: None,
            has_line: false,
            problem: None,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.problem = None;
    }

    pub(crate) fn show(&mut self, host: Option<String>, has_line: bool, cx: &mut Context<Self>) {
        self.host = host;
        self.has_line = has_line;
        cx.notify();
    }

    fn turn(&mut self, is_on: bool, cx: &mut Context<Self>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        self.problem = None;
        let (this, own) = (cx.weak_entity(), host.clone());
        let done = move |result: Result<(), String>, cx: &mut App| {
            // The menu may be gone by now.
            let _ = this.update(cx, |this, cx| {
                if this.host.as_ref() == Some(&own) {
                    this.problem = result.err();
                    cx.notify();
                }
            });
        };
        self.usage
            .update(cx, |usage, cx| usage.turn(&host, is_on, done, cx));
        cx.notify();
    }
}

impl Render for Fields {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = sizing(window, cx);
        let usage = self.usage.read(cx);
        let host = self.host.clone().unwrap_or_default();
        let (setting, label) = (usage.setting(&host), usage.label(&host));
        let (is_in_sidebar, display) = (usage.is_in_sidebar(), usage.preferences().display);
        let border = cx.theme().colors.border;

        let problem = self.problem.clone();
        let problem = problem.map(|why| {
            alert::error(names::CHECK_USAGE_TROUBLE, why, window, cx).into_any_element()
        });
        let check = setting.is_supported.then(|| {
            let is_on = setting.is_on == Some(true);
            let turn = cx.listener(move |fields, _, _, cx| fields.turn(!is_on, cx));
            let turn = setting.is_on.is_some().then(|| Box::new(turn) as Press);
            let name = names::CHECK_USAGE;
            let switch = switch(name, "Check usage", is_on, turn, sizing, window, cx);
            let hint = format!("Applies to {label} on every device");
            let control = (switch.into_any_element(), Room::Own);
            let texts = Texts::new("Check usage", hint);
            row(texts, control, sizing, cx.theme(), window)
        });

        let own = self.usage.clone();
        let turn: Press = Box::new(move |_, _, cx| {
            own.update(cx, |_, cx| {
                cx.emit(UsageEvent::ShowInSidebar(!is_in_sidebar));
            });
        });
        let title = "Summary in sidebar";
        let name = names::IN_SIDEBAR;
        let switch = switch(name, title, is_in_sidebar, Some(turn), sizing, window, cx);
        let control = (switch.into_any_element(), Room::Own);
        let texts = Texts::new(title, "Pinned windows show in the sidebar footer");
        let summary = row(texts, control, sizing, cx.theme(), window);

        let segment = |name: Name, label: &'static str, own: DisplayAs| {
            let usage = self.usage.clone();
            Segment {
                name,
                label: label.into(),
                icon: None,
                is_selected: display == own,
                why_not: None,
                tooltip: None,
                is_disabled: false,
                on_choose: Box::new(move |_, _, cx| {
                    usage.update(cx, |usage, cx| {
                        usage.change(|preferences| preferences.display = own, cx);
                    });
                }),
            }
        };
        let choices = [
            segment(names::DISPLAY_USED, "Used", DisplayAs::Used),
            segment(names::DISPLAY_REMAINING, "Remaining", DisplayAs::Remaining),
        ];
        let choices = close_segments(names::DISPLAY_AS, choices, sizing, window, cx);
        let control = (choices.into_any_element(), Room::Own);
        let texts = Texts::from(("Percentages".into(), None));
        let percentages = row(texts, control, sizing, cx.theme(), window);

        let has_check = check.is_some();
        let line = |row: gpui::Div| row.border_t_1().border_color(border);
        // Their texts begin where those of the other rows do.
        let inset = |row: gpui::Div| div().child(row.px(gpui::px(13.)));
        let summary = inset(summary);
        div()
            .named(names::OPTIONS_FIELDS)
            .when(self.has_line, |all| all.border_t_1().border_color(border))
            .children(problem)
            .children(check.map(inset))
            .child(if has_check { line(summary) } else { summary })
            .child(line(inset(percentages)))
    }
}
