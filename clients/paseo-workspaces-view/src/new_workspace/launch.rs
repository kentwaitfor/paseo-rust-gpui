//! What the workspace starts with: a chat, or a terminal with one of the user's programs in it.

use gpui::prelude::*;
use gpui::{Context, Entity, SharedString, px};
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Entry, Item, Menu, Opens};
use paseo_ui::theme::{Theme, icon};
use paseo_workspaces::new_workspace::Target;

use super::field::Field;
use super::{FieldsView, Says, names, quiet};

const TITLE: &str = "What to launch";
const HINT: &str = "Choose what to launch";

/// All that the user can choose from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Launches {
    pub chosen: Target,
    pub profiles: Vec<Program>,
}

/// A profile for terminals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub id: String,
    pub name: String,
    pub icon: Option<Icon>,
    /// What it starts if nobody writes a prompt.
    pub command: String,
}

impl Launches {
    fn profile(&self) -> Option<&Program> {
        let Target::Profile(id) = &self.chosen else {
            return None;
        };
        self.profiles.iter().find(|own| own.id == *id)
    }

    pub(super) fn entries(&self) -> Vec<Entry<Pick>> {
        let row = |name, label: &str, icon: Icon, target: Target| {
            let is_chosen = self.chosen == target;
            Item::new(name, label.to_owned(), Pick::Launch(target))
                .icon_of(icon, icon::SM)
                .chosen(is_chosen)
        };
        let shell = Icon::SquareTerminal;
        let profiles = self.profiles.iter().map(|own| {
            let target = Target::Profile(own.id.clone());
            let icon = own.icon.unwrap_or(shell);
            row(names::launch(&own.id), &own.name, icon, target)
                .code(own.command.clone())
                .into()
        });
        let chat = row(names::CHAT, "Chat", Icon::MessageCircle, Target::Chat);
        // Without it, a profile with the name of a provider would look like a chat with that.
        let label = Entry::Label("Terminal".into());
        let blank = row(names::SHELL, "Terminal", shell, Target::Shell);
        let manage = Item::new(names::MANAGE_PROFILES, "Manage profiles", Pick::Manage).muted();
        let first = [chat.into(), label, blank.into()];
        let last = [Entry::Separator, manage.into()];
        first.into_iter().chain(profiles).chain(last).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pick {
    Launch(Target),
    Manage,
}

pub(super) fn menu(cx: &mut Context<FieldsView>) -> Entity<Menu<Pick>> {
    cx.new(|cx| {
        Menu::new(names::LAUNCHES, Opens::BelowAtEnd, cx)
            .distance(px(8.))
            .width(px(260.))
            .sheet_on_phones(Some(SharedString::from(TITLE)))
    })
}

impl FieldsView {
    pub(super) fn launch_field(&self, theme: &Theme) -> Field {
        let launch = &self.shown.launch;
        let profile = launch.profile();
        let (icon, value) = match &launch.chosen {
            Target::Chat => (Icon::MessageCircle, "Chat"),
            Target::Shell | Target::Profile(_) => {
                let own = profile.and_then(|own| own.icon);
                (own.unwrap_or(Icon::SquareTerminal), "Terminal")
            }
        };
        let says = Says {
            after: profile.map(|own| own.name.clone().into()),
            ..Says::new(quiet(icon, theme), value)
        };
        Field {
            spoken: Some(HINT),
            ..self.field(names::LAUNCH, TITLE, HINT, says)
        }
    }
}
