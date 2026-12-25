//! The terminals of a host: whether the programs in them tell what they do, and what can be started.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, WeakEntity, Window, div};
use paseo_settings::host::{Change, HostSettings};
use paseo_settings::terminals::{Direction, Profile, ProfileChange};
use paseo_ui::card::{Beside, Room, row, row_with_icon, rows, section, section_with};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::question::{Question, ask};
use paseo_ui::shell::Shell;
use paseo_ui::switch::switch;
use paseo_ui::text_button::TextButton;
use paseo_ui::theme::{ActiveTheme, icon};

use crate::names;
use crate::profile_sheet::ProfileSheet;
use crate::tools::{HostStore, unavailable};

pub(crate) struct TerminalsPage {
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn HostStore>>,
    has_hooks: bool,
    /// None until the daemon told them.
    profiles: Option<Vec<Profile>>,
    is_online: bool,
    sizing: Sizing,
}

impl TerminalsPage {
    pub(crate) fn new(shell: &Entity<Shell>) -> Self {
        Self {
            shell: shell.downgrade(),
            store: None,
            has_hooks: false,
            profiles: None,
            is_online: false,
            sizing: Sizing::Pointer,
        }
    }

    /// For another host.
    pub(crate) fn set_store(&mut self, store: Option<Rc<dyn HostStore>>, cx: &mut Context<Self>) {
        self.store = store;
        self.has_hooks = false;
        self.profiles = None;
        cx.notify();
    }

    pub(crate) fn set_settings(&mut self, settings: &HostSettings, cx: &mut Context<Self>) {
        self.has_hooks = settings.has_terminal_hooks;
        self.profiles.clone_from(&settings.terminal_profiles);
        cx.notify();
    }

    pub(crate) fn set_online(&mut self, is_online: bool, cx: &mut Context<Self>) {
        self.is_online = is_online;
        cx.notify();
    }

    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    /// Where Paseo runs in a browser, as its desktop app does, a failure is not to see either.
    fn change(&self, change: Change, cx: &Context<Self>) {
        if let Some(store) = &self.store {
            store.change(change, cx).detach();
        }
    }

    fn edit(&self, id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let known = self.profiles.iter().flatten();
        let profile = id.and_then(|id| known.clone().find(|profile| profile.id == id));
        if id.is_some() && profile.is_none() {
            return;
        }
        let sheet = cx.new(|cx| ProfileSheet::new(profile, store, window, cx));
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::PROFILE_SHEET, sheet, window, cx);
        });
    }

    fn remove(&self, profile: &Profile, window: &mut Window, cx: &mut Context<Self>) {
        let id = profile.id.clone();
        let text = format!("Remove \"{}\"?", profile.name);
        let answer = ask(Question::new("Remove profile?", text, "Remove"), window, cx);
        cx.spawn(async move |page, cx| {
            if answer.await {
                let change = Change::TerminalProfile(ProfileChange::Remove(id));
                let _ = page.update(cx, |page, cx| page.change(change, cx));
            }
        })
        .detach();
    }

    fn hooks(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const TITLE: &str = "Enable terminal agent hooks";
        const HINT: &str = "Get notifications and status from terminal agents. This installs \
            hooks in your agent config files.";
        let is_on = self.has_hooks;
        let turn = cx.listener(move |this, _, _, cx| {
            this.change(Change::TerminalHooks(!is_on), cx);
        });
        let turn = Some(Box::new(turn) as _);
        let name = names::TERMINAL_HOOKS;
        let control = switch(name, TITLE, is_on, turn, self.sizing, window, cx);
        let control = (control.into_any_element(), Room::Own);
        let texts = (TITLE.into(), Some(HINT.into()));
        let theme = cx.theme();
        let row = row(texts, control, self.sizing, theme, window);
        rows([row], theme).named(names::TERMINAL_HOOKS_CARD)
    }

    fn profile(
        &self,
        profile: &Profile,
        (is_first, is_last): (bool, bool),
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = &profile.id;
        let button = |name: Name, label, icon| TextButton::of_icon(name, label, icon);
        let go = |direction| {
            let change = ProfileChange::Move(id.clone(), direction);
            let change = Change::TerminalProfile(change);
            Box::new(cx.listener(move |this, _, _, cx| this.change(change.clone(), cx)))
        };
        let up = button(names::raise_profile(id), "Move up", Icon::ArrowUp)
            .disabled(is_first)
            .draw(self.sizing, window, cx)
            .on_click(go(Direction::Up));
        let down = button(names::lower_profile(id), "Move down", Icon::ArrowDown)
            .disabled(is_last)
            .draw(self.sizing, window, cx)
            .on_click(go(Direction::Down));
        let own = id.clone();
        let edit = button(names::edit_profile(id), "Edit profile", Icon::Pencil)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(move |this, _, window, cx| {
                this.edit(Some(&own), window, cx);
            })));
        let own = profile.clone();
        let theme = cx.theme();
        let remove = button(names::remove_profile(id), "Remove", Icon::Trash)
            .color(theme.colors.destructive)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(move |this, _, window, cx| {
                this.remove(&own, window, cx);
            })));
        let buttons = div().flex().items_center();
        let buttons = buttons.child(up).child(down).child(edit).child(remove);
        let glyph = sign(profile).draw(icon::MD, self.sizing);
        let glyph = glyph.text_color(theme.colors.foreground_muted);
        let texts = (profile.name.clone().into(), Some(profile.line().into()));
        let buttons = buttons.into_any_element();
        row_with_icon(glyph.into_any_element(), texts, buttons, theme, window)
            .named(names::profile(id))
            .into_any_element()
    }

    fn profiles(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let add = TextButton::of_icon(names::ADD_PROFILE, "Add terminal profile", Icon::Plus)
            .disabled(self.profiles.is_none())
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, window, cx| {
                this.edit(None, window, cx);
            })));
        let profiles = self.profiles.as_deref().unwrap_or_default();
        let theme = cx.theme();
        let card = if profiles.is_empty() {
            let text = "No profiles yet. Add one to launch terminals with a specific command.";
            unavailable(text, window, cx)
        } else {
            let last = profiles.len() - 1;
            let all = profiles.iter().enumerate();
            let all =
                all.map(|(at, profile)| self.profile(profile, (at == 0, at == last), window, cx));
            rows(all, theme)
        };
        let beside = Beside {
            end: Some(add.into_any_element()),
            ..Beside::default()
        };
        let card = card.named(names::PROFILES_CARD);
        section_with("Terminal profiles", beside, card, theme, window).named(names::PROFILES)
    }
}

/// The icon of the provider that it starts, or that somebody chose.
fn sign(profile: &Profile) -> Icon {
    let is_chosen = profile.icon.as_deref().is_some_and(|icon| !icon.is_empty());
    match Icon::of_provider(&profile.provider()) {
        // There is no such provider.
        Icon::Bot if !is_chosen => Icon::SquareTerminal,
        icon => icon,
    }
}

impl Render for TerminalsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hooks = self.is_online.then(|| self.hooks(window, cx));
        let hooks = div().children(hooks);
        let hooks = section("Terminal agents", hooks, cx.theme(), window);
        let page = div().flex().flex_col().child(hooks);
        if self.is_online {
            page.child(self.profiles(window, cx))
        } else {
            let text = "Connect to this host to manage terminal profiles";
            page.child(unavailable(text, window, cx).named(names::PROFILES_UNAVAILABLE))
        }
    }
}
