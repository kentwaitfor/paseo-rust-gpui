//! The agent profiles of a daemon: which ones there are, and what happens when the user picks one or
//! makes one from a model.

use std::time::Duration;

use gpui::{Context, Window};
use paseo_client::Failure;
use paseo_client::providers::Catalog;
use paseo_composer::controls::Controls;
use paseo_composer::profiles::Seed;
use paseo_composer_view::ProfileAct;
use paseo_protocol::AgentProfile;
use paseo_ui::shell::Asked;
use paseo_ui::toast::{self, Button, Toast};

use crate::daemon::Answer;
use crate::names;
use crate::screens::Screens;

/// So long can the user take a new profile back.
const SAVED_STAYS: Duration = Duration::from_secs(6);

#[derive(Default)]
pub(crate) struct Profiles {
    /// All that the daemon keeps. `None` until it told them.
    kept: Option<Vec<AgentProfile>>,
    /// The providers of the daemon itself, for no folder. Profiles count in all folders, so they are
    /// named after these and made with them.
    providers: Option<Catalog>,
}

impl Screens {
    /// Takes over which agent profiles the daemon keeps.
    pub fn follow_profiles(
        &mut self,
        kept: Option<Vec<AgentProfile>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.profiles.kept != kept {
            self.profiles.kept = kept;
            self.refresh_shown_box(window, cx);
        }
    }

    /// Takes over which providers the daemon has, whatever the folder.
    pub fn follow_host_providers(
        &mut self,
        providers: Catalog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.profiles.providers = Some(providers);
        self.refresh_shown_box(window, cx);
    }

    fn refresh_shown_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(agent) = self.shown_agent() {
            self.refresh_box(&agent, window, cx);
        }
    }

    /// The same controls with the profiles, if the daemon knows of them.
    pub(crate) fn with_profiles(&self, mut controls: Controls) -> Controls {
        let kept = self.profiles.kept.as_deref();
        let kept = kept.filter(|_| self.told.keeps_profiles);
        let providers = self.profiles.providers.as_deref();
        controls.models.show_profiles(kept, providers);
        controls
    }

    pub(crate) fn hear_profile(
        &mut self,
        agent: &str,
        act: &ProfileAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            ProfileAct::Apply(id) => self.apply_profile(agent, id, window, cx),
            ProfileAct::Create(seed) => self.create_profile(seed, window, cx),
            // There is no form for one profile yet.
            ProfileAct::Edit(_) | ProfileAct::EditAll => self.open_settings(cx),
        }
    }

    fn apply_profile(
        &mut self,
        agent: &str,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut kept = self.profiles.kept.iter().flatten();
        let Some(profile) = kept.find(|profile| profile.id == id) else {
            return;
        };
        let agents = &self.told.directory.agents;
        let Some(said) = agents.get(agent).map(|agent| &agent.said) else {
            return;
        };
        let wanted = self.told.directory.wanted.of(said);
        let providers = self.providers.get(&said.cwd).map(|all| &**all);
        let own = self.boxes.switching(agent);
        if let Some(choice) = own.pick_profile(&wanted, providers, profile) {
            self.choose(agent, choice, window, cx);
        }
        self.refresh_box(agent, window, cx);
    }

    /// Makes a profile at once, without a form. A message offers to take it back.
    fn create_profile(&self, seed: &Seed, window: &Window, cx: &Context<Self>) {
        let id = self.daemon.new_profile_id();
        let profile = seed.profile(id.clone(), self.profiles.providers.as_deref());
        let name = profile.name.clone();
        let answer = self.daemon.add_profile(profile);
        Self::write(answer, window, cx, move |cx| {
            show_saved(id, &name, cx);
        });
    }

    fn remove_profile(&self, id: &str, window: &Window, cx: &Context<Self>) {
        let answer = self.daemon.remove_profile(id);
        Self::write(answer, window, cx, |_| {});
    }

    /// Goes on with `then` once it is written, or tells why it is not.
    fn write(
        answer: Answer<bool>,
        window: &Window,
        cx: &Context<Self>,
        then: impl FnOnce(&mut Context<Self>) + 'static,
    ) {
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await;
            // The app may be closing.
            let _ = screens.update(cx, |_, cx| match result {
                Ok(true) => then(cx),
                Ok(false) => {}
                Err(why) => tell_failure(&why, cx),
            });
        })
        .detach();
    }

    fn open_settings(&self, cx: &mut Context<Self>) {
        // The window may be closing.
        let _ = self.shell.update(cx, |_, cx| cx.emit(Asked::OpenSettings));
    }
}

/// It takes the place of the message about an earlier profile.
fn show_saved(id: String, name: &str, cx: &mut Context<Screens>) {
    let screens = cx.weak_entity();
    let edit = Button::new(names::PROFILE_EDIT, "Edit", move |shown, _, cx| {
        toast::dismiss(shown, cx);
        // The app may be closing.
        let _ = screens.update(cx, |screens, cx| screens.open_settings(cx));
    });
    let screens = cx.weak_entity();
    let undo = Button::new(names::PROFILE_UNDO, "Undo", move |shown, window, cx| {
        toast::dismiss(shown, cx);
        let _ = screens.update(cx, |screens, cx| screens.remove_profile(&id, window, cx));
    });
    let saved = Toast::success(format!("Saved \"{name}\""))
        .named(names::PROFILE_SAVED)
        .stays(SAVED_STAYS)
        .button(edit)
        .button(undo.outlined());
    toast::show(saved, cx);
}

fn tell_failure(why: &Failure, cx: &mut Context<Screens>) {
    toast::show(Toast::error(why.to_string()), cx);
}
