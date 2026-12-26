//! What the dialog and the page of the settings share: the cards of a host, the buttons beside the
//! title and the menu that one of them opens.

use std::collections::HashMap;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, CursorStyle, Div, Entity, Role, SharedString, Subscription, Task,
    Window, div, px,
};
use jiff::Zoned;
use paseo_ui::alert::{self, Alert, Kind, Size};
use paseo_ui::button::{Place, busy_button, icon_button};
use paseo_ui::card::{self, line};
use paseo_ui::control::{Control, Press, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Menu, MenuEvent, Opens};
use paseo_ui::names::{Name, Named};
use paseo_ui::reorder::{Reorder, Reordered, grip_button, reorderable_by_grip};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon};
use paseo_usage::card::Card;
use paseo_usage::{Drop, Pin, Report, ReportId, text};

use crate::card::{Around, Presses, Refresh, draw};
use crate::known::{Usage, View};
use crate::names;
use crate::options::{Choice, Fields};

const MINUTE: Duration = Duration::from_secs(60);

/// Whose usage it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Whose {
    /// Of one host, or of none yet.
    Fixed(Option<String>),
    /// Of the host that the user chose, who can choose another.
    Chosen,
}

pub(crate) struct Surface {
    usage: Entity<Usage>,
    whose: Whose,
    /// The host it shows, and whether that can be asked.
    shown: Option<(String, bool)>,
    /// Of all reports.
    refresh: Refresh,
    /// Of each.
    refreshes: HashMap<ReportId, Refresh>,
    /// Why the host was not turned on.
    problem: Option<String>,
    menu: Entity<Menu<Choice>>,
    fields: Entity<Fields>,
    order: Entity<Reorder>,
    /// What is told of times gets old.
    _clock: Task<()>,
    _heard: [Subscription; 3],
}

impl Surface {
    /// It asks its host at once.
    pub(crate) fn new(usage: Entity<Usage>, whose: Whose, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| {
            Menu::new(names::OPTIONS_MENU, Opens::BelowAtEnd, cx)
                .width(px(340.))
                .sheet_on_phones(Some("Settings".into()))
        });
        let fields = cx.new(|_| Fields::new(usage.clone()));
        let order = cx.new(|_| Reorder::default());
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MINUTE).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        let mut this = Self {
            _heard: [
                cx.observe(&usage, |this, _, cx| this.follow(false, cx)),
                cx.subscribe(&menu, |this, _, event, cx| match event {
                    MenuEvent::Chosen(choice) => this.choose(choice, cx),
                    // The button looks different while it is open.
                    MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
                }),
                cx.subscribe(&order, |this, _, Reordered(ids), cx| this.arrange(ids, cx)),
            ],
            usage,
            whose,
            shown: None,
            refresh: Refresh::Idle,
            refreshes: HashMap::new(),
            problem: None,
            menu,
            fields,
            order,
            _clock: clock,
        };
        this.follow(true, cx);
        this
    }

    pub(crate) fn show(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        let whose = Whose::Fixed(host);
        if self.whose != whose {
            self.whose = whose;
            self.follow(true, cx);
        }
    }

    pub(crate) fn host(&self, cx: &App) -> Option<String> {
        match &self.whose {
            Whose::Fixed(host) => host.clone(),
            Whose::Chosen => self.usage.read(cx).in_dialog(),
        }
    }

    /// Whether the user can choose between hosts.
    pub(crate) fn has_choice(&self, cx: &App) -> bool {
        self.whose == Whose::Chosen && self.usage.read(cx).connected().len() > 1
    }

    pub(crate) fn label(&self, host: &str, cx: &App) -> String {
        self.usage.read(cx).label(host)
    }

    /// Looks at another host, or at one that can be asked since. `is_new` if the user just came.
    fn follow(&mut self, is_new: bool, cx: &mut Context<Self>) {
        let usage = self.usage.read(cx);
        let host = self.host(cx);
        let shown = host.map(|host| (usage.tells(&host), host));
        let shown = shown.map(|(tells, host)| (host, tells));
        if shown != self.shown || is_new {
            let host_of = |shown: &Option<(String, bool)>| shown.as_ref().map(|own| own.0.clone());
            if host_of(&shown) != host_of(&self.shown) {
                self.refresh = Refresh::Idle;
                self.refreshes.clear();
                self.problem = None;
                self.fields.update(cx, |fields, _| fields.clear());
            }
            self.shown = shown;
            if let Some((host, true)) = self.shown.clone() {
                // It is being told of this change just now.
                let usage = self.usage.clone();
                cx.defer(move |cx| {
                    usage.update(cx, |usage, cx| {
                        if is_new {
                            usage.fetch(&host, false, cx);
                        } else {
                            usage.look(&host, cx);
                        }
                    });
                });
            }
        }
        self.fill(cx);
        cx.notify();
    }

    fn view(&self, cx: &App) -> Option<(String, View)> {
        let host = self.host(cx)?;
        let view = self.usage.read(cx).view(&host);
        Some((host, view))
    }

    fn fill(&self, cx: &mut Context<Self>) {
        let host = self.host(cx);
        let entries = crate::options::entries(
            self.usage.read(cx),
            host.as_deref(),
            self.has_choice(cx),
            &self.fields,
        );
        let has_more = entries.len() > 1;
        self.fields
            .update(cx, |fields, cx| fields.show(host, has_more, cx));
        self.menu.update(cx, |menu, cx| menu.show(entries, cx));
    }

    fn choose(&mut self, choice: &Choice, cx: &mut Context<Self>) {
        let choice = choice.clone();
        self.usage.update(cx, |usage, cx| {
            usage.change(
                |preferences| match choice {
                    Choice::Host(host) => preferences.host = Some(host),
                    Choice::Source(id, is_on) => preferences.show(id, is_on),
                },
                cx,
            );
        });
    }

    fn arrange(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let after: Vec<_> = ids.iter().map(|id| ReportId::from(id.as_str())).collect();
        let Some(moved) = self.moved(&after, cx) else {
            return;
        };
        self.usage.update(cx, |usage, cx| {
            let drop = Drop {
                moved: &moved,
                after: &after,
            };
            usage.change(|preferences| preferences.arrange(drop), cx);
        });
    }

    /// Which card the user took, if they are in this order now.
    fn moved(&self, after: &[ReportId], cx: &App) -> Option<ReportId> {
        let before: Vec<_> = self.cards(cx).into_iter().map(|own| own.id).collect();
        moved(&before, after).cloned()
    }

    fn cards(&self, cx: &App) -> Vec<Report> {
        let usage = self.usage.read(cx);
        let host = self.host(cx).unwrap_or_default();
        let shown = usage.preferences().shown(usage.all(&host));
        shown.into_iter().cloned().collect()
    }

    fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.host(cx) else {
            return;
        };
        self.refresh = Refresh::Pending;
        let (this, own) = (cx.weak_entity(), host.clone());
        let done = move |has_worked: bool, cx: &mut App| {
            // It may be closed by now.
            let _ = this.update(cx, |this, cx| {
                if this.host(cx).as_ref() == Some(&own) {
                    this.refresh = ended(has_worked);
                    cx.notify();
                }
            });
        };
        self.usage
            .update(cx, |usage, cx| usage.refresh_all(&host, done, cx));
        cx.notify();
    }

    fn refresh_one(&mut self, report: Report, cx: &mut Context<Self>) {
        let Some(host) = self.host(cx) else {
            return;
        };
        self.refreshes.insert(report.id.clone(), Refresh::Pending);
        let (this, own, id) = (cx.weak_entity(), host.clone(), report.id.clone());
        let done = move |has_worked: bool, cx: &mut App| {
            // It may be closed by now.
            let _ = this.update(cx, |this, cx| {
                if this.host(cx).as_ref() == Some(&own) {
                    this.refreshes.insert(id, ended(has_worked));
                    cx.notify();
                }
            });
        };
        self.usage
            .update(cx, |usage, cx| usage.refresh(&host, report, done, cx));
        cx.notify();
    }

    fn turn_on(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.host(cx) else {
            return;
        };
        self.problem = None;
        let (this, own) = (cx.weak_entity(), host.clone());
        let done = move |result: Result<(), String>, cx: &mut App| {
            // It may be closed by now.
            let _ = this.update(cx, |this, cx| {
                if this.host(cx).as_ref() == Some(&own) {
                    this.problem = result.err();
                    cx.notify();
                }
            });
        };
        self.usage
            .update(cx, |usage, cx| usage.turn(&host, true, done, cx));
        cx.notify();
    }

    /// The buttons beside the title. A host that can't tell of usage has none, unless the user can
    /// choose another one in the menu.
    pub(crate) fn controls(
        &self,
        place: Place,
        sizing: Sizing,
        cx: &Context<Self>,
    ) -> Vec<Control> {
        let Some((_, view)) = self.view(cx) else {
            return vec![];
        };
        if matches!(view, View::Unavailable(_)) && !self.has_choice(cx) {
            return vec![];
        }
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let says = |label| Tooltip::new(label, Side::Bottom).small();
        let refresh = match view {
            View::Off(_) | View::Unavailable(_) => None,
            _ => {
                let named = (names::REFRESH_ALL, "Refresh all");
                let is_busy = view == View::Loading
                    || matches!(
                        view,
                        View::Ready {
                            is_fetching: true,
                            ..
                        }
                    )
                    || (self.refresh == Refresh::Pending && matches!(view, View::Ready { .. }));
                let button = if is_busy {
                    busy_button(named, place, sizing, theme).disabled(true)
                } else {
                    icon_button(named, Icon::RotateCw, muted, place, sizing, theme)
                        .on_click(Box::new(cx.listener(|this, _, _, cx| this.refresh_all(cx))))
                };
                Some(button.tooltip(says("Refresh all")))
            }
        };
        let is_open = self.menu.read(cx).is_open();
        let named = (names::OPTIONS, "Settings");
        let options = icon_button(named, Icon::Settings, muted, place, sizing, theme)
            .highlighted(is_open, theme)
            .expanded(is_open)
            .on_click(self.press_options());
        let options = if is_open {
            options
        } else {
            options.tooltip(says("Settings"))
        };
        refresh
            .into_iter()
            .chain([options.child(self.menu.clone())])
            .collect()
    }

    fn press_options(&self) -> Press {
        let menu = self.menu.clone();
        Box::new(move |_, window, cx| {
            menu.update(cx, |menu, cx| menu.toggle(window, cx));
        })
    }

    /// The cards, or why there are none.
    pub(crate) fn body(
        &self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((host, view)) = self.view(cx) else {
            return message(text::NO_HOSTS, window, cx).into_any_element();
        };
        let button = |name: Name, label: &'static str, look, press: Press, cx: &App| {
            let button = TextButton::new(name, label, look).draw(sizing, window, cx);
            button.on_click(press).into_any_element()
        };
        let body = match view {
            View::Off(why) => {
                let problem = self.problem.clone();
                let problem =
                    problem.map(|why| alert::error(names::TURN_ON_TROUBLE, why, window, cx));
                let press = Box::new(cx.listener(|this, _, _, cx| this.turn_on(cx)));
                div()
                    .child(message(&why, window, cx))
                    .children(problem)
                    .child(button(names::TURN_ON, "Turn on", Look::Second, press, cx))
            }
            View::Unavailable(why) => message(&why, window, cx),
            View::Loading => message(text::LOADING, window, cx),
            View::Error(why) => {
                let press = Box::new(cx.listener(|this, _, _, cx| this.refresh_all(cx)));
                let again = button(names::TRY_AGAIN, "Try again", Look::Outlined, press, cx);
                let kind = (Kind::Error, Size::Small);
                let alert = Alert::new(names::TROUBLE_ALL, kind, text::ERROR_TITLE, why);
                div().child(alert.actions(vec![again]).draw(window, cx))
            }
            View::Ready { reports, .. } => {
                let failed = (self.refresh == Refresh::Failed).then(|| {
                    let kind = (Kind::Error, Size::Small);
                    let name = names::REFRESH_ALL_TROUBLE;
                    Alert::new(name, kind, text::REFRESH_FAILED, "").draw(window, cx)
                });
                let cards = self.cards(cx);
                let content = if reports.is_empty() {
                    message(text::EMPTY, window, cx).into_any_element()
                } else if cards.is_empty() {
                    let (press, look) = (self.press_options(), Look::Outlined);
                    let choose = button(names::CHOOSE_SOURCES, "Choose sources", look, press, cx);
                    message(text::ALL_HIDDEN, window, cx)
                        .child(choose)
                        .named(names::ALL_HIDDEN)
                        .into_any_element()
                } else {
                    self.list(&cards, sizing, window, cx).into_any_element()
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(failed)
                    .child(content)
            }
        };
        body.named(names::host(&host)).into_any_element()
    }

    fn list(
        &self,
        cards: &[Report],
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ids: Vec<_> = cards.iter().map(|own| own.id.0.clone()).collect();
        let order = self.order.update(cx, |order, _| order.order(&ids));
        let now = Zoned::now();
        let rows: Vec<_> = order
            .into_iter()
            .map(|at| {
                let card = self.card(&cards[at], &ids, &now, sizing, window, cx);
                (ids[at].clone(), div().pb_3().child(card).into_any_element())
            })
            .collect();
        reorderable_by_grip(&self.order, rows, window, cx).mb(px(-12.))
    }

    fn card(
        &self,
        report: &Report,
        ids: &[String],
        now: &Zoned,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focus = Name::of(names::report(&report.id).as_str(), "focus");
        let focus = focus.as_str().to_owned();
        let focus =
            window.use_keyed_state(SharedString::from(focus), cx, |_, cx| cx.focus_handle());
        let focus = focus.read(cx).clone();
        let has_focus = focus.contains_focused(window, cx);
        let usage = self.usage.read(cx);
        let (preferences, has_pins) = (usage.preferences().clone(), usage.is_in_sidebar());
        let host = self.host(cx).unwrap_or_default();
        let pins = preferences.pins(usage.all(&host));
        let own = report.clone();
        let refresh = cx.listener(move |this, _, _, cx| this.refresh_one(own.clone(), cx));
        let entity = cx.entity();
        let toggle = move |pin: Pin| -> Press {
            let entity = entity.clone();
            Box::new(move |_, _, cx| {
                entity.update(cx, |this, cx| this.toggle_pin(&pin, cx));
            })
        };
        let group = names::report(&report.id);
        let around = Around {
            report,
            card: Card::of(report, preferences.display, now),
            refresh: self.refreshes.get(&report.id).copied().unwrap_or_default(),
            has_pins,
            grip: self.grip(report, ids, has_focus, sizing, cx),
            sizing,
        };
        let presses = Presses {
            refresh: Box::new(refresh),
            toggle: &toggle,
            is_pinned: &|pin| pins.contains(pin),
        };
        card::card(cx.theme())
            .group(group.as_str().to_owned())
            .named(group)
            .overflow_hidden()
            .track_focus(&focus)
            .child(draw(around, presses, window, cx))
            .into_any_element()
    }

    /// It is to see while the mouse or the focus is in the card, and always for a finger.
    fn grip(
        &self,
        report: &Report,
        ids: &[String],
        has_focus: bool,
        sizing: Sizing,
        cx: &App,
    ) -> AnyElement {
        let id = &report.id;
        let color = cx.theme().colors.foreground_extra_muted;
        let glyph = Icon::GripVertical.draw(icon::SM, sizing).text_color(color);
        let is_shown =
            has_focus || sizing == Sizing::Touch || self.order.read(cx).is_dragged(&id.0);
        let name = names::grip(id);
        let handle = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(format!("Reorder {}", report.name()))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor(CursorStyle::OpenHand)
            .child(glyph);
        div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w_4()
            .when(!is_shown, |around| {
                let group = names::report(id).as_str().to_owned();
                around
                    .opacity(0.)
                    .group_hover(group, |around| around.opacity(1.))
            })
            .child(grip_button(&self.order, &id.0, ids, name, handle))
            .into_any_element()
    }

    fn toggle_pin(&self, pin: &Pin, cx: &mut Context<Self>) {
        let host = self.host(cx).unwrap_or_default();
        self.usage.update(cx, |usage, cx| {
            let reports = usage.all(&host).to_vec();
            usage.change(
                |preferences| preferences.toggle_pin(pin.clone(), &reports),
                cx,
            );
        });
    }
}

const fn ended(has_worked: bool) -> Refresh {
    if has_worked {
        Refresh::Idle
    } else {
        Refresh::Failed
    }
}

/// The one that has another place, while the others follow each other as before.
fn moved<'a>(before: &[ReportId], after: &'a [ReportId]) -> Option<&'a ReportId> {
    let without = |ids: &[ReportId], left_out: &ReportId| -> Vec<ReportId> {
        ids.iter().filter(|id| *id != left_out).cloned().collect()
    };
    let is_moved = |id: &&ReportId| without(before, id) == without(after, id);
    (before != after).then(|| after.iter().find(is_moved))?
}

/// A card with a sentence.
fn message(text: &str, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    let text = div()
        .named(names::MESSAGE)
        .text_size(size)
        .line_height(line(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(text.to_owned());
    card::card(theme)
        .p_4()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_that_moved_is_found() {
        let ids = |ids: &str| -> Vec<ReportId> { ids.split(' ').map(ReportId::from).collect() };
        let before = ids("a b c d");
        assert_eq!(moved(&before, &ids("b c a d")), Some(&"a".into()));
        assert_eq!(moved(&before, &ids("a d b c")), Some(&"d".into()));
        assert_eq!(moved(&before, &before), None);
    }
}
