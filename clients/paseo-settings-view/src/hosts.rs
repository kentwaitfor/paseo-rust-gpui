//! The daemons that this device knows: the list of them, and the page of one.

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Role, SharedString, WeakEntity, Window, div, px};
use paseo_hosts::{
    Appearance, Badge, Color, Connection, Look, Machine, Refusal, Route, ServerId, latency, place,
};
use paseo_ui::alert::{Alert, Kind, Size};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::dropdown::dropdown_with;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens, swatch};
use paseo_ui::names::Named;
use paseo_ui::shell::{AboutRefusal, RefusalWanted, Shell};
use paseo_ui::text_button::{Look as ButtonLook, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::heading::{Parent, Subject, heading};
use crate::host::Reach;
use crate::host_look::{badge_of, color_name, disc, front, icon_of, machine_name};
use crate::names;
use paseo_ui::card::{
    Beside, Density, Detail, Room, card, detail_row, line, opening_row, round, row, rows, section,
    section_with,
};

pub(crate) const ENABLE_DAEMON: &str = "Enable built-in daemon";
const ROUTES: &str = "How this device connects";

/// A daemon that this device knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    pub id: ServerId,
    pub label: SharedString,
    pub appearance: Appearance,
    /// The kind of machine that the daemon says it runs on.
    pub detected: Option<String>,
    pub reach: Reach,
    pub version: Option<String>,
    pub problem: Option<Problem>,
    /// Every way to reach it.
    pub ways: Vec<Way>,
}

/// Why it can't be reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Refused(Refusal),
    Failed(SharedString),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub connection: Connection,
    pub speed: Speed,
    /// Whether the app uses it now.
    pub is_active: bool,
}

/// How fast a daemon answers on a way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speed {
    Measuring,
    Microseconds(u64),
    TimedOut,
    /// Nobody measured it.
    Unknown,
}

impl Speed {
    fn text(self) -> String {
        match self {
            Self::Measuring => "...".into(),
            // Exact for far more than any daemon takes.
            #[allow(clippy::cast_precision_loss)]
            Self::Microseconds(time) => latency(time as f64 / 1000.),
            Self::TimedOut => "Timeout".into(),
            Self::Unknown => "—".into(),
        }
    }
}

impl Known {
    fn machine(&self) -> Machine {
        self.appearance.machine_or(self.detected.as_deref())
    }

    pub(crate) fn active(&self) -> Option<&Way> {
        self.ways.iter().find(|way| way.is_active)
    }

    /// How it is reached, and how fast.
    fn hint(&self) -> Option<SharedString> {
        let way = self.active().or(self.ways.first())?;
        let mut hint = Route::of(&way.connection, false).in_short(&way.connection);
        if way.is_active && matches!(way.speed, Speed::Microseconds(_)) {
            hint = format!("{hint} · {}", way.speed.text());
        }
        Some(hint.into())
    }

    pub(crate) fn short_version(&self) -> Option<SharedString> {
        let version = self.version.as_deref()?.trim();
        let short = version.strip_prefix('v').unwrap_or(version);
        (!short.is_empty()).then(|| format!("v{short}").into())
    }

    /// Its version, or why there is none.
    fn summary(&self) -> Option<SharedString> {
        match (self.reach, &self.problem) {
            (Reach::Online, _) => self.short_version(),
            (Reach::Connecting, _) => None,
            (Reach::Offline, Some(Problem::Refused(refusal))) => Some(refusal.in_short.into()),
            (Reach::Offline, _) => Some("Offline".into()),
        }
    }
}

/// What a person wants on these pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Wish {
    /// The page of this host, or the list.
    Open(Option<ServerId>),
    /// The form for another host, or for another way to one.
    Add,
    Rename(ServerId),
    Look(ServerId, Look),
    Remove(ServerId),
    EnableDaemon,
    RemoveWay(ServerId, Connection),
}

/// What these pages show of the daemon that the desktop app starts by itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Local {
    pub(crate) id: Option<ServerId>,
    /// Whether this app started it.
    pub(crate) is_own: bool,
    pub(crate) can_enable: bool,
}

/// Whose menu it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    Machine,
    Color,
    Badge,
}

pub(crate) struct Hosts {
    known: Vec<Known>,
    open: Option<ServerId>,
    local: Local,
    shell: WeakEntity<Shell>,
    menus: [(Choice, Entity<Menu<Look>>); 3],
    sizing: Sizing,
    is_compact: bool,
}

impl gpui::EventEmitter<Wish> for Hosts {}

impl Hosts {
    pub(crate) fn new(shell: &Entity<Shell>, cx: &mut Context<Self>) -> Self {
        let menus = [
            (Choice::Machine, names::HOST_LOOK_ICON, 220.),
            (Choice::Color, names::HOST_LOOK_COLOR, 200.),
            (Choice::Badge, names::HOST_LOOK_BADGE, 200.),
        ];
        let menus = menus.map(|(choice, name, width)| {
            let name = names::select_menu(name.as_str());
            let menu = cx.new(|cx| Menu::<Look>::new(name, Opens::BelowAtEnd, cx).width(px(width)));
            cx.subscribe(&menu, |this, _, event, cx| {
                if let (MenuEvent::Chosen(look), Some(id)) = (event, this.open.clone()) {
                    cx.emit(Wish::Look(id, *look));
                }
                cx.notify();
            })
            .detach();
            (choice, menu)
        });
        Self {
            known: vec![],
            shell: shell.downgrade(),
            open: None,
            local: Local::default(),
            menus,
            sizing: Sizing::Pointer,
            is_compact: false,
        }
    }

    pub(crate) fn known(&self) -> &[Known] {
        &self.known
    }

    pub(crate) fn set_known(&mut self, known: Vec<Known>, cx: &mut Context<Self>) {
        if self.known != known {
            self.known = known;
            cx.notify();
        }
    }

    pub(crate) fn set_local(&mut self, local: Local, cx: &mut Context<Self>) {
        if self.local != local {
            self.local = local;
            cx.notify();
        }
    }

    pub(crate) const fn opened(&self) -> Option<&ServerId> {
        self.open.as_ref()
    }

    pub(crate) fn open(&mut self, id: Option<ServerId>, cx: &mut Context<Self>) {
        self.open = id;
        cx.notify();
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, is_compact: bool, sizing: Sizing) {
        self.is_compact = is_compact;
        self.sizing = sizing;
    }

    fn wish(wish: Wish, cx: &Context<Self>) -> Press {
        Box::new(cx.listener(move |_, _, _, cx| cx.emit(wish.clone())))
    }

    fn list(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let hosts = self.known.iter().enumerate();
        let hosts = hosts
            .map(|(at, host)| div().child(round(self.host(host, window, cx), (at == 0, false))));
        let action = |name, text: &'static str, icon: Icon, wish| {
            let icon = icon
                .draw(icon::MD, self.sizing)
                .text_color(theme.colors.foreground_muted);
            let row = opening_row(
                name,
                text.into(),
                Some(icon.into_any_element()),
                Some(Self::wish(wish, cx)),
                Density::Page(self.sizing),
                theme,
            );
            let size = theme.font_sizes.base;
            let label = div()
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(text);
            row(vec![label.into_any_element()])
        };
        let can_enable = self.local.can_enable;
        let add = action(names::HOSTS_ADD, "Add host", Icon::Plus, Wish::Add);
        let add = div().child(round(add, (self.known.is_empty(), !can_enable)));
        let enable = can_enable.then(|| {
            let name = names::HOSTS_ENABLE_DAEMON;
            let row = action(name, ENABLE_DAEMON, Icon::Server, Wish::EnableDaemon);
            div().child(round(row, (false, true)))
        });
        let card = rows(hosts.chain([add]).chain(enable), theme).named(names::HOSTS_CARD);
        let beside = Beside {
            info: Some((
                names::HOSTS_INFO,
                "Hosts this device connects to. Names, icons, badges, and routes here only affect this device.",
            )),
            ..Beside::default()
        };
        div().child(section_with("Saved hosts", beside, card, theme, window).named(names::HOSTS))
    }

    fn host(&self, host: &Known, window: &Window, cx: &Context<Self>) -> Control {
        let theme = cx.theme();
        let glyph = icon_of(host.machine())
            .draw(icon::MD, Sizing::Pointer)
            .text_color(front(host.appearance.color(), theme));
        let leading = div()
            .flex()
            .items_center()
            .gap_2()
            .child(host.reach.dot(theme))
            .child(glyph);
        let detail = Detail {
            spoken: None,
            label: host.label.clone(),
            hint: host.hint().map(Into::into),
            icon: Some(leading.into_any_element()),
            control: None,
            summary: host.summary(),
            summary_icon: None,
            is_open: false,
        };
        detail_row(
            names::known_host(host.id.as_str()),
            detail,
            Some(Self::wish(Wish::Open(Some(host.id.clone())), cx)),
            Density::Page(self.sizing),
            theme,
            window,
        )
    }

    /// The name of the host, and in a wide window the way back to the list.
    fn title(&self, host: Option<&Known>, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let glyph = if self.is_compact { icon::MD } else { icon::LG };
        let subject = host.map(|host| {
            let icon = icon_of(host.machine())
                .draw(glyph, Sizing::Pointer)
                .text_color(front(host.appearance.color(), theme));
            Subject {
                name: names::HOST_TITLE,
                label: host.label.clone(),
                icon: Some(icon.into_any_element()),
                end: None,
            }
        });
        let parent = Parent {
            name: names::HOST_BACK,
            label: "Hosts",
            spoken: "Back to hosts",
            back: Self::wish(Wish::Open(None), cx),
        };
        heading(parent, subject, self.is_compact, window, cx)
    }

    fn page(&self, host: Option<&Known>, window: &Window, cx: &mut Context<Self>) -> Div {
        let title = self.title(host, window, cx);
        let theme = cx.theme();
        // The space below the last part counts.
        let page = div().flex().flex_col().child(title);
        let Some(host) = host else {
            let size = theme.font_sizes.base;
            let nothing = div()
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child("Host not found");
            return page.child(card(theme).p_4().flex().justify_center().child(nothing));
        };
        let problem = draw_problem(host, &self.shell, window, cx);
        page.children(problem)
            .child(self.ways(host, window, cx))
            .child(self.looks(host, window, cx))
            .child(self.removal(host, window, cx))
    }

    fn ways(&self, host: &Known, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let ways = host.ways.iter().enumerate().map(|(at, way)| {
            let route = Route::of(&way.connection, false);
            self.way((at, way), route, &host.id, window, cx)
        });
        let card = rows(ways, theme).named(names::ROUTES);
        let add = TextButton::new(names::ADD_ROUTE, "Add route", ButtonLook::Bare)
            .icon(Icon::Plus)
            .draw(self.sizing, window, cx)
            .on_click(Self::wish(Wish::Add, cx));
        let beside = Beside {
            info: Some((
                names::info(ROUTES),
                "Saved routes this device uses to reach this host. Paseo picks the fastest available route.",
            )),
            end: Some(add.into_any_element()),
            ..Beside::default()
        };
        section_with(ROUTES, beside, card, theme, window)
    }

    fn way(
        &self,
        (at, way): (usize, &Way),
        route: Route,
        host: &ServerId,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let theme = cx.theme();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let signals = &theme.colors.signals;
        let active = way.is_active.then(|| {
            div()
                .flex_none()
                // It adds nothing to the height of the line.
                .my(px(-4.))
                .px_2()
                .py(px(3.))
                .rounded(radius::FULL)
                .border_1()
                .border_color(gpui::transparent_black())
                .bg(signals.status_success_tint)
                .text_size(small)
                .line_height(line(small, window))
                .text_color(signals.status_success)
                .child("Active")
        });
        let text = div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(base)
                    .line_height(line(base, window))
                    .text_color(theme.colors.foreground)
                    .child(route.title())
                    .children(active),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(small)
                    .line_height(line(small, window))
                    .text_color(theme.colors.foreground_muted)
                    .child(place(&way.connection)),
            );
        let speed = div()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(match way.speed {
                Speed::TimedOut => signals.status_danger,
                _ => theme.colors.foreground_muted,
            })
            .child(way.speed.text());
        let wish = Wish::RemoveWay(host.clone(), way.connection.clone());
        let remove = TextButton::new(names::remove_route(at), "Remove", ButtonLook::Bare)
            .color(theme.colors.destructive)
            .draw(self.sizing, window, cx)
            .on_click(Self::wish(wish, cx));
        div()
            .flex()
            .items_center()
            .gap_3()
            .p_4()
            .child(text)
            .child(speed)
            .child(div().flex_none().ml(px(-4.)).child(remove))
    }

    fn looks(&self, host: &Known, window: &Window, cx: &mut Context<Self>) -> Div {
        let looks = &host.appearance;
        let name = self.name_row(host, window, cx);
        let choices = [Choice::Machine, Choice::Color, Choice::Badge]
            .map(|choice| self.choice(choice, host, window, cx));
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let badge = badge_of(looks, host.machine(), &host.label, false);
        let shown = badge.map(|badge| badge.draw(theme).named(names::host_badge(host.id.as_str())));
        let preview = div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .px_4()
            .py_3()
            .bg(theme.colors.surface_sidebar)
            // GPUI doesn't cut what is inside of round corners.
            .rounded_b(radius::LG - px(1.))
            .child(
                div()
                    .text_size(size)
                    .line_height(line(size, window))
                    .text_color(theme.colors.foreground_muted)
                    .child("my-workspace"),
            )
            .children(shown)
            .named(names::HOST_LOOK_PREVIEW);
        let all = std::iter::once(name)
            .chain(choices)
            .chain([div().child(preview)]);
        section("Appearance", rows(all, theme), theme, window)
    }

    fn name_row(&self, host: &Known, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let muted = theme.colors.foreground_muted;
        let rename = div()
            .named(names::RENAME_HOST)
            .role(Role::Button)
            .aria_label("Edit label")
            .p_1()
            .rounded(radius::MD)
            .child(
                Icon::Pencil
                    .draw(icon::SM, Sizing::Pointer)
                    .text_color(muted),
            );
        let rename = Control::new(names::RENAME_HOST, rename, Ring::Around(radius::MD))
            .on_click(Self::wish(Wish::Rename(host.id.clone()), cx));
        let value = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(size)
                    .line_height(line(size, window))
                    .text_color(muted)
                    .child(host.label.clone()),
            )
            .child(rename);
        let control = (value.into_any_element(), Room::Own);
        row(("Name".into(), None), control, self.sizing, theme, window)
    }

    fn choice(&self, choice: Choice, host: &Known, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let looks = &host.appearance;
        let tint = front(looks.color(), theme);
        let glyph = |machine: Machine| {
            icon_of(machine)
                .draw(icon::SM, Sizing::Pointer)
                .text_color(tint)
                .into_any_element()
        };
        let detected = host.detected.as_deref().and_then(Machine::read);
        let auto: SharedString = detected.map_or("Auto".into(), |machine| {
            format!("Auto ({})", machine_name(machine)).into()
        });
        let (title, name, leading, label) = match choice {
            Choice::Machine => {
                let label = looks
                    .machine()
                    .map_or(auto.clone(), |it| machine_name(it).into());
                let leading = Some(glyph(host.machine()));
                ("Icon", names::HOST_LOOK_ICON, leading, label)
            }
            Choice::Color => {
                let color = looks.color();
                let leading = Some(swatch(disc(color), theme).into_any_element());
                let label = color_name(color).into();
                ("Color", names::HOST_LOOK_COLOR, leading, label)
            }
            Choice::Badge => {
                let label = badge_name(looks.badge(false)).into();
                ("Sidebar badge", names::HOST_LOOK_BADGE, None, label)
            }
        };
        let entries = match choice {
            Choice::Machine => machines(looks.machine(), detected, auto, tint),
            Choice::Color => colors(looks.color()),
            Choice::Badge => badges(looks.badge(false)),
        };
        let (_, menu) = self
            .menus
            .iter()
            .find(|(of, _)| *of == choice)
            .expect("one for each");
        let menu = menu.clone();
        let shown = menu.clone();
        let spoken = format!("{title}, {label}");
        let button = dropdown_with(name, spoken, (leading, label), self.sizing, window, cx)
            .on_click(Box::new(move |_, window, cx| {
                menu.update(cx, |menu, cx| {
                    menu.show(entries.clone(), cx);
                    menu.toggle(window, cx);
                });
            }));
        let control = div().relative().child(button).child(shown);
        row(
            (title.into(), None),
            (control.into_any_element(), Room::Own),
            self.sizing,
            cx.theme(),
            window,
        )
    }

    fn removal(&self, host: &Known, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let remove = TextButton::new(names::REMOVE_HOST, "Remove", ButtonLook::Outlined)
            .icon(Icon::Trash)
            .color(theme.colors.destructive)
            .draw(self.sizing, window, cx)
            .on_click(Self::wish(Wish::Remove(host.id.clone()), cx));
        let is_local = self.local.id.as_ref() == Some(&host.id);
        let title = if is_local {
            "Remove localhost connection"
        } else {
            "Remove host"
        };
        let hint = if is_local && self.local.is_own {
            "Removes localhost from this device and stops the built-in daemon"
        } else {
            "Removes this host and its saved connections from this device"
        };
        let row = row(
            (title.into(), Some(hint.into())),
            (remove.into_any_element(), Room::Own),
            self.sizing,
            theme,
            window,
        );
        div().child(
            section("Danger zone", rows([row], theme), theme, window)
                .named(names::REMOVE_HOST_CARD),
        )
    }
}

const fn badge_name(badge: Badge) -> &'static str {
    match badge {
        Badge::Name => "Name",
        Badge::Icon => "Icon only",
        Badge::Hidden => "Hidden",
    }
}

fn machines(
    chosen: Option<Machine>,
    detected: Option<Machine>,
    auto: SharedString,
    tint: paseo_ui::color::Color,
) -> Vec<Entry<Look>> {
    let first = Item::new(names::answer("auto"), auto, Look::Machine(None))
        .colored_icon(icon_of(detected.unwrap_or_default()), icon::SM, tint)
        .chosen(chosen.is_none());
    let rest = Machine::ALL.map(|machine| {
        let look = Look::Machine(Some(machine));
        Item::new(names::answer(machine.as_str()), machine_name(machine), look)
            .colored_icon(icon_of(machine), icon::SM, tint)
            .chosen(chosen == Some(machine))
            .into()
    });
    [first.into(), Entry::Separator]
        .into_iter()
        .chain(rest)
        .collect()
}

fn colors(chosen: Color) -> Vec<Entry<Look>> {
    let all = Color::ALL.map(|color| {
        let label = color_name(color);
        Item::new(names::answer(label), label, Look::Color(color))
            .swatch(disc(color))
            .chosen(chosen == color)
            .into()
    });
    all.into()
}

fn badges(chosen: Badge) -> Vec<Entry<Look>> {
    let all = Badge::ALL.map(|badge| {
        let label = badge_name(badge);
        Item::new(names::answer(label), label, Look::Badge(badge))
            .chosen(chosen == badge)
            .into()
    });
    all.into()
}

/// What the user can do about a refusal is told to the shell.
pub(crate) fn draw_problem(
    host: &Known,
    shell: &WeakEntity<Shell>,
    window: &Window,
    cx: &App,
) -> Option<Div> {
    let kind = (Kind::Error, Size::Small);
    let alert = match host.problem.as_ref()? {
        Problem::Failed(why) => Alert::new(names::HOST_PROBLEM, kind, why.clone(), ""),
        Problem::Refused(refusal) => {
            let theme = cx.theme();
            let small = theme.font_sizes.sm;
            let described = refusal.description.map(SharedString::from);
            let said = refusal.from_host.clone().map(SharedString::from);
            let more = described.into_iter().chain(said).map(|text| {
                div()
                    .text_size(small)
                    .line_height((small * 1.4).round())
                    .text_color(theme.colors.foreground_muted)
                    .line_clamp(3)
                    .child(text)
            });
            let more = div().flex().flex_col().gap_1().children(more);
            let (label, wish) = match refusal.wants_password {
                true => ("Enter password", AboutRefusal::Show),
                false => ("Retry", AboutRefusal::Retry),
            };
            let wanted = RefusalWanted {
                host: host.id.as_str().to_owned(),
                wish,
            };
            let shell = shell.clone();
            let button = TextButton::new(names::HOST_PROBLEM_ACTION, label, ButtonLook::Main)
                .small()
                .draw(Sizing::Pointer, window, cx)
                .on_click(Box::new(move |_, _, cx| {
                    // Without the shell nobody is left to do it.
                    let _ = shell.update(cx, |_, cx| cx.emit(wanted.clone()));
                }));
            Alert::new(names::HOST_PROBLEM, kind, refusal.title.clone(), "")
                .body(more.into_any_element())
                .actions(vec![button.into_any_element()])
        }
    };
    Some(div().mb_6().child(alert.draw(window, cx)))
}

impl Render for Hosts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match &self.open {
            None => self.list(window, cx).into_any_element(),
            Some(id) => {
                let host = self.known.iter().find(|host| host.id == *id).cloned();
                self.page(host.as_ref(), window, cx)
                    .named(names::HOST_PAGE)
                    .into_any_element()
            }
        }
    }
}
