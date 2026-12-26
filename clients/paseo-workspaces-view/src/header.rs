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
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::host_badge::HostBadge;
use paseo_ui::icon::Icon;
use paseo_ui::layout::{Header, Sizing};
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Named;
use paseo_ui::shell::header_in;
use paseo_ui::theme::{ActiveTheme, Theme, radius};
use paseo_ui::tight::tight;
use paseo_workspaces::{Heading, HostId};

use crate::archived::{Archived, ArchivedEvent, submenu};
use crate::names;
use crate::scripts::ScriptsView;
use crate::switcher::SwitcherView;

/// What the user wants of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeaderEvent {
    CopyFolder(String),
    CopyBranch(String),
    ImportSession,
    ShowSetup,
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
enum Does {
    Header(HeaderEvent),
    Archived(ArchivedEvent),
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
    /// Where the workspace is, for a narrow window.
    badge: Option<(HostId, HostBadge)>,
    /// Behind the title, in a narrow window.
    switcher: Entity<SwitcherView>,
    menu: Entity<Menu<Does>>,
    /// `None` if the daemon can't list them.
    archived: Option<(Archived, Clock)>,
    scripts: Entity<ScriptsView>,
}

impl EventEmitter<HeaderEvent> for HeaderView {}

impl EventEmitter<ArchivedEvent> for HeaderView {}

impl HeaderView {
    pub fn new(switcher: Entity<SwitcherView>, cx: &mut Context<Self>) -> Self {
        let scripts = cx.new(ScriptsView::new);
        cx.observe(&scripts, |_, _, cx| cx.notify()).detach();
        let menu = cx.new(|cx| {
            let menu = Menu::new(names::HEADER_MENU, Opens::Below, cx);
            let mut menu = menu.width(px(220.));
            menu.show(entries(None, None, HeaderOffers::default()), cx);
            menu
        });
        cx.subscribe(&menu, |own, _, event, cx| match event {
            MenuEvent::Chosen(Does::Header(event)) => cx.emit(event.clone()),
            MenuEvent::Chosen(Does::Archived(event)) => cx.emit(event.clone()),
            MenuEvent::Opened => {
                // Time has gone on.
                own.fill_menu(cx);
                cx.notify();
            }
            MenuEvent::Closed => cx.notify(),
        })
        .detach();
        Self {
            heading: None,
            offers: HeaderOffers::default(),
            badge: None,
            switcher,
            menu,
            archived: None,
            scripts,
        }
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
        let entries = entries(self.heading.as_ref(), archived, self.offers);
        self.menu.update(cx, |menu, cx| menu.show(entries, cx));
    }
}

fn entries(
    heading: Option<&Heading>,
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
    let items = items.chain(archived).map(Into::into);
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
    fn draw_menu(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let color = theme.colors.foreground_extra_muted;
        let named = (names::HEADER_MENU_BUTTON, "Workspace actions");
        let sizing = Sizing::Pointer;
        // Unlike most others here, it keeps its color under a mouse.
        let dots = Icon::Ellipsis.draw(Place::Header.glyph(sizing), sizing);
        let button = header_button(named, sizing, theme).child(dots.text_color(color));
        let menu = self.menu.clone();
        let button = Control::new(names::HEADER_MENU_BUTTON, button, Ring::Inside(radius::MD))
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
        let theme = cx.theme();
        let header = header_in(window, cx);
        let (weight, width, project_size) = match header {
            Header::Full => (FontWeight::LIGHT, px(220.), theme.font_sizes.base),
            Header::Compact => (FontWeight::MEDIUM, px(140.), theme.font_sizes.sm),
        };
        let switcher = (header == Header::Compact).then(|| self.switcher.clone());
        // On a phone, the original has the scripts in the menu, which is still to come there.
        let menu = (header == Header::Full).then(|| self.draw_menu(cx));
        let has_scripts = header == Header::Full && !self.scripts.read(cx).is_empty();
        let scripts = has_scripts.then(|| {
            let scripts = div().flex_none().ml_auto();
            scripts.child(self.scripts.clone())
        });
        // The switcher is always at the end, whatever the title needs.
        let place = |title: Div| {
            let title = title.when(switcher.is_some(), |title| title.flex_1());
            let place = div().size_full().flex().items_center().gap_2();
            place
                .child(title.min_w_0())
                .children(switcher)
                .children(menu)
                .children(scripts)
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
