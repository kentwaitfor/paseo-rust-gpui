//! What stands above an open workspace: its title, the project that it belongs to, a menu, and its
//! scripts.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EventEmitter, FontWeight, Pixels, SharedString, Stateful, Window,
    div, px,
};
use jiff::Zoned;
use paseo_ui::button::{Place, header_button};
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::host_badge::HostBadge;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Header, Sizing};
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Named;
use paseo_ui::shell::header_in;
use paseo_ui::theme::{ActiveTheme, Theme, radius};
use paseo_ui::tight::tight;
use paseo_workspaces::{Heading, HostId, Tone};

use crate::archived::{Archived, ArchivedEvent, submenu};
use crate::names;
use crate::phone_menu::{self, PhoneOffers};
use crate::scripts::{RED, ScriptsEvent, ScriptsView};
use crate::switcher::SwitcherView;
use crate::tabs::TabsEvent;

/// What the button of the menu says of itself.
const ACTIONS: &str = "Workspace actions";

/// What the user wants of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderEvent {
    CopyFolder(String),
    CopyBranch(String),
    ImportSession,
    ShowSetup,
    /// Hides the other panes, or brings them back.
    ToggleMaximized,
    Archive,
    /// Tells more about why the daemon refuses the app.
    ShowRefusal,
}

/// What the menu offers, besides what can be copied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeaderOffers {
    /// Whether sessions can be imported now.
    pub imports: bool,
    /// To show how the worktree was prepared.
    pub setup: bool,
}

/// What an item of the menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Does {
    Header(HeaderEvent),
    Archived(ArchivedEvent),
    Tabs(TabsEvent),
    Script(ScriptsEvent),
}

/// Below the title in a narrow window: the project, and the daemon that has it.
fn home(
    project: Option<Stateful<Div>>,
    badge: Option<(HostId, HostBadge)>,
    theme: &Theme,
) -> Option<Div> {
    let badge = badge.map(|(host, badge)| badge.draw(theme).named(names::host_badge(&host)));
    if project.is_none() && badge.is_none() {
        return None;
    }
    let is_between = project.is_some() && badge.is_some();
    let dot = is_between.then(|| {
        let color = theme.colors.foreground_extra_muted;
        div()
            .flex_none()
            .text_size(theme.font_sizes.sm)
            .text_color(color)
            .child(tight("·"))
    });
    let line = div().min_w_0().flex().items_center().gap(px(6.));
    Some(line.children(project).children(dot).children(badge))
}

/// Tells the time where the user is.
type Clock = Rc<dyn Fn(&App) -> Zoned>;

pub struct HeaderView {
    /// `None` until the daemon has told of the workspace.
    heading: Option<Heading>,
    offers: HeaderOffers,
    on_phones: PhoneOffers,
    /// What it was last drawn as.
    header: Header,
    /// Where the workspace is, for a narrow window.
    badge: Option<(HostId, HostBadge)>,
    /// Its daemon refuses the app. This says why in short.
    refusal: Option<&'static str>,
    /// Behind the title, in a narrow window.
    switcher: Entity<SwitcherView>,
    menu: Entity<Menu<Does>>,
    /// `None` if the daemon can't list them.
    archived: Option<(Archived, Clock)>,
    scripts: Entity<ScriptsView>,
}

impl EventEmitter<HeaderEvent> for HeaderView {}

impl EventEmitter<ArchivedEvent> for HeaderView {}

/// From the menu in a narrow window.
impl EventEmitter<TabsEvent> for HeaderView {}

impl HeaderView {
    pub fn new(switcher: Entity<SwitcherView>, cx: &mut Context<Self>) -> Self {
        let scripts = cx.new(ScriptsView::new);
        cx.observe(&scripts, |own, _, cx| {
            own.fill_menu(cx);
            cx.notify();
        })
        .detach();
        let menu = cx.new(|cx| {
            let menu = Menu::new(names::HEADER_MENU, Opens::Below, cx);
            let menu = menu.width(px(220.));
            menu.sheet_on_phones(Some(ACTIONS.into()))
        });
        cx.subscribe(&menu, |own, _, event, cx| match event {
            MenuEvent::Chosen(Does::Header(event)) => cx.emit(event.clone()),
            MenuEvent::Chosen(Does::Archived(event)) => cx.emit(event.clone()),
            MenuEvent::Chosen(Does::Tabs(event)) => cx.emit(event.clone()),
            MenuEvent::Chosen(Does::Script(event)) => own.scripts.update(cx, |_, cx| {
                ScriptsView::want_from_menu(event.clone(), cx);
            }),
            MenuEvent::Opened => {
                // Time has gone on.
                own.fill_menu(cx);
                cx.notify();
            }
            MenuEvent::Closed => cx.notify(),
        })
        .detach();
        let own = Self {
            heading: None,
            offers: HeaderOffers::default(),
            on_phones: PhoneOffers::default(),
            header: Header::Full,
            badge: None,
            refusal: None,
            switcher,
            menu,
            archived: None,
            scripts,
        };
        own.fill_menu(cx);
        own
    }

    /// Their button, which says what the user wants of them.
    pub fn scripts(&self) -> &Entity<ScriptsView> {
        &self.scripts
    }

    pub fn show(&mut self, heading: Option<Heading>, offers: HeaderOffers, cx: &mut Context<Self>) {
        if self.heading != heading || self.offers != offers {
            self.offers = offers;
            self.heading = heading;
            self.fill_menu(cx);
            cx.notify();
        }
    }

    /// What the menu has besides that in a narrow window.
    /// Says in short why the daemon refuses the app, or that it does not.
    pub fn show_refusal(&mut self, refusal: Option<&'static str>, cx: &mut Context<Self>) {
        if self.refusal != refusal {
            self.refusal = refusal;
            cx.notify();
        }
    }

    pub fn offer_on_phones(&mut self, offers: PhoneOffers, cx: &mut Context<Self>) {
        if self.on_phones != offers {
            self.on_phones = offers;
            self.fill_menu(cx);
        }
    }

    /// Where the workspace is, if the user wants to see that.
    pub fn show_host(&mut self, badge: Option<(HostId, HostBadge)>, cx: &mut Context<Self>) {
        if self.badge != badge {
            self.badge = badge;
            cx.notify();
        }
    }

    /// The agents of the workspace that were archived, or `None` if the daemon can't list them. They
    /// are in the menu, and what the user wants of them comes as an [`ArchivedEvent`]. `clock` tells
    /// the time where the user is.
    pub fn show_archived(
        &mut self,
        archived: Option<Archived>,
        clock: impl Fn(&App) -> Zoned + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.archived.as_ref().map(|(archived, _)| archived) != archived.as_ref() {
            self.archived = archived.map(|archived| (archived, Rc::new(clock) as Clock));
            self.fill_menu(cx);
        }
    }

    fn fill_menu(&self, cx: &mut Context<Self>) {
        let archived = self.archived.as_ref();
        let archived =
            archived.map(|(archived, clock)| submenu(archived, &clock(cx), Does::Archived));
        let is_narrow = self.header == Header::Compact;
        let on_phones = is_narrow.then_some(&self.on_phones);
        let mut entries = vec![];
        if let Some(offers) = on_phones {
            let scripts = self.scripts.read(cx).all();
            entries = phone_menu::above(offers, scripts, cx);
        }
        let reopen = on_phones.map(phone_menu::reopen);
        entries.extend(usual(self.heading.as_ref(), reopen, archived, self.offers));
        entries.extend(on_phones.into_iter().flat_map(phone_menu::below));
        self.menu.update(cx, |menu, cx| menu.show(entries, cx));
    }
}

fn usual(
    heading: Option<&Heading>,
    reopen: Option<Item<Does>>,
    archived: Option<Item<Does>>,
    offers: HeaderOffers,
) -> Vec<Entry<Does>> {
    let folder = heading.and_then(|heading| heading.folder.clone());
    let has_folder = folder.is_some();
    let copy_folder = Does::Header(HeaderEvent::CopyFolder(folder.unwrap_or_default()));
    let copy_folder = Item::new(names::COPY_FOLDER, "Copy workspace path", copy_folder)
        .icon(Icon::Copy)
        .disabled(!has_folder);
    let branch = heading.and_then(|heading| heading.branch.clone());
    let copy_branch = branch.map(|branch| {
        let event = Does::Header(HeaderEvent::CopyBranch(branch));
        Item::new(names::COPY_BRANCH, "Copy branch name", event).icon(Icon::Copy)
    });
    let import = Does::Header(HeaderEvent::ImportSession);
    let import = Item::new(names::HEADER_IMPORT, "Import session", import)
        .icon(Icon::Import)
        .disabled(!offers.imports);
    let items = std::iter::once(copy_folder)
        .chain(copy_branch)
        .chain([import]);
    let show_setup = Does::Header(HeaderEvent::ShowSetup);
    let setup = Item::new(names::SHOW_SETUP, "Show setup", show_setup);
    let setup = [Entry::Separator, setup.icon(Icon::Settings).into()];
    let setup = setup.into_iter().filter(|_| offers.setup);
    let items = items.chain(reopen).chain(archived).map(Into::into);
    items.chain(setup).collect()
}

fn line(text: &str, size: Pixels, window: &Window) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(size)
        .line_height(line_height(size, window))
        .child(SharedString::from(text))
}

fn missing(width: Pixels, theme: &Theme) -> Stateful<Div> {
    div()
        .named(names::HEADER_LOADING)
        .w(width)
        .max_w_full()
        .h(px(22.))
        .rounded(radius::FULL)
        .bg(theme.colors.surface3)
        .opacity(0.25)
}

impl HeaderView {
    /// Opens the sheet that tells more.
    fn draw_refusal(&self, cx: &Context<Self>) -> Option<Control> {
        let label = self.refusal?;
        let theme = cx.theme();
        let (sizing, round) = match self.header {
            Header::Compact => (Sizing::Touch, radius::FULL),
            Header::Full => (Sizing::Pointer, radius::MD),
        };
        let glyph = Icon::TriangleAlert.draw(Place::Header.glyph(sizing), sizing);
        let button = header_button((names::HEADER_REFUSAL, label), sizing, theme)
            .rounded(round)
            .child(glyph.text_color(theme.colors.destructive));
        let button = Control::new(names::HEADER_REFUSAL, button, Ring::Inside(round));
        Some(
            button
                .tooltip(Tooltip::new(label, Side::Bottom))
                .on_click(Box::new(cx.listener(|_, _, _, cx| {
                    cx.emit(HeaderEvent::ShowRefusal);
                }))),
        )
    }

    fn draw_menu(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let color = theme.colors.foreground_extra_muted;
        let is_narrow = self.header == Header::Compact;
        // Their button would show it in a wide window.
        let is_unwell =
            is_narrow && Tone::of_all(&self.scripts.read(cx).all().all) == Tone::Unhealthy;
        let label = match is_unwell {
            true => "Workspace actions, a service is unhealthy",
            false => ACTIONS,
        };
        let named = (names::HEADER_MENU_BUTTON, label);
        let (sizing, round) = match is_narrow {
            true => (Sizing::Touch, radius::FULL),
            false => (Sizing::Pointer, radius::MD),
        };
        // Unlike most others here, it keeps its color under a mouse.
        let dots = Icon::Ellipsis.draw(Place::Header.glyph(sizing), sizing);
        let button = header_button(named, sizing, theme).rounded(round).child(
            div()
                .relative()
                .child(dots.text_color(color))
                .children(is_unwell.then(|| {
                    let dot = div().absolute().top(px(-1.)).right(px(-2.)).size(px(6.));
                    let dot = dot.rounded(radius::FULL).bg(RED);
                    dot.named(names::HEADER_ATTENTION)
                })),
        );
        let menu = self.menu.clone();
        let button = Control::new(names::HEADER_MENU_BUTTON, button, Ring::Inside(round))
            .when(self.menu.read(cx).is_open(), |button| {
                button.bg(theme.colors.interaction_highlight)
            })
            .on_click(Box::new(move |_, window, cx| {
                menu.update(cx, |menu, cx| menu.toggle(window, cx));
            }));
        div()
            .relative()
            .flex_none()
            .child(button)
            .child(self.menu.clone())
    }
}

impl Render for HeaderView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = header_in(window, cx);
        if self.header != header {
            self.header = header;
            self.fill_menu(cx);
        }
        let theme = cx.theme();
        let (weight, width, project_size) = match header {
            Header::Full => (FontWeight::LIGHT, px(220.), theme.font_sizes.base),
            Header::Compact => (FontWeight::MEDIUM, px(140.), theme.font_sizes.sm),
        };
        let switcher = (header == Header::Compact).then(|| self.switcher.clone());
        let menu = self.draw_menu(cx);
        let refusal = self.draw_refusal(cx);
        let (early, late) = match header {
            Header::Compact => (refusal, None),
            Header::Full => (None, refusal),
        };
        let has_scripts = header == Header::Full && !self.scripts.read(cx).is_empty();
        let at_end = (has_scripts || late.is_some()).then(|| {
            let at_end = div().flex_none().ml_auto().flex().items_center().gap_2();
            at_end
                .children(late)
                .children(has_scripts.then(|| self.scripts.clone()))
        });
        // The switcher is always at the end, whatever the title needs.
        let place = |title: Div| {
            let title = title.when(switcher.is_some(), |title| title.flex_1());
            let place = div().size_full().flex().items_center().gap_2();
            place
                .child(title.min_w_0())
                // Their round highlights touch each other.
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .children(early)
                        .children(switcher)
                        .child(menu),
                )
                .children(at_end)
        };
        let Some(heading) = &self.heading else {
            return place(div().child(missing(width, theme)));
        };
        let title = line(&heading.title, theme.font_sizes.base, window)
            .named(names::HEADER_TITLE)
            .font_weight(weight)
            .text_color(theme.colors.foreground);
        // Beside the title it would only repeat it. Below it, the original shows it anyway.
        let shows_project = header == Header::Compact || heading.is_project_news();
        let project = heading.project.as_deref().filter(|_| shows_project);
        let project = project.map(|project| {
            line(project, project_size, window)
                .named(names::HEADER_PROJECT)
                .text_color(theme.colors.foreground_muted)
        });
        let lines = div().flex();
        place(match header {
            Header::Full => lines.items_center().gap_2().child(title).children(project),
            Header::Compact => {
                lines
                    .flex_col()
                    .child(title)
                    .children(home(project, self.badge.clone(), theme))
            }
        })
    }
}
