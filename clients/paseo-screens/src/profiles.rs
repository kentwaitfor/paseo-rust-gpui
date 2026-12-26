//! The agent profiles of a daemon: which ones there are, and what happens when the user picks one or
//! makes one from a model.

use std::time::Duration;

use gpui::{Context, Window};
use paseo_client::Failure;
use paseo_client::providers::Catalog;
use paseo_composer::controls::Controls;
use paseo_composer::profiles::Seed;
use paseo_composer::profiles::roster::Change;
use paseo_composer_view::ProfileAct;
use paseo_protocol::AgentProfile;
use paseo_ui::shell::Asked;
use paseo_ui::toast::{self, Button, Toast};
use paseo_workspaces::{AgentKey, Folder};

use crate::daemon::Answer;
use crate::names;
use crate::profile_sheet::Editor;
use crate::screens::Screens;

/// So long can the user take a new profile back.
const SAVED_STAYS: Duration = Duration::from_secs(6);

#[derive(Default)]
pub(crate) struct Profiles {
    /// All that the daemon keeps. `None` until it told them.
    pub(crate) kept: Option<Vec<AgentProfile>>,
    /// The providers of the daemon itself, for no folder. Profiles count in all folders, so they are
    /// named after these and made with them.
    pub(crate) providers: Option<Catalog>,
    /// The form for one of them, while it is open.
    pub(crate) editor: Option<Editor>,
}

impl Profiles {
    pub(crate) fn get(&self, id: &str) -> Option<&AgentProfile> {
        let mut kept = self.kept.iter().flatten();
        kept.find(|profile| profile.id == id)
    }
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
            self.refresh_boxes(window, cx);
        }
    }

    /// Takes over which providers the daemon has, whatever the folder.
    pub fn follow_host_providers(
        &mut self,
        providers: Catalog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = &self.profiles.editor {
            let providers = Some(providers.clone());
            editor
                .form
                .update(cx, |form, cx| form.follow(providers, cx));
        }
        self.profiles.providers = Some(providers);
        self.refresh_boxes(window, cx);
    }

    /// Shows what is new in all boxes that are to see.
    pub(crate) fn refresh_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for agent in self.seen_agents() {
            self.refresh_box(&agent, window, cx);
        }
        for draft in self.seen_drafts() {
            self.show_new_agent(&draft, window, cx);
        }
    }

    /// The same controls with the profiles, if the daemon knows of them.
    pub(crate) fn with_profiles(&self, mut controls: Controls) -> Controls {
        let kept = self.profiles.kept.as_deref();
        let kept = kept.filter(|_| self.told.keeps_profiles);
        let providers = self.profiles.providers.as_deref();
        controls.models.show_profiles(kept, providers);
        controls.models.can_edit_profiles = kept.is_some();
        controls
    }

    pub(crate) fn hear_profile(
        &mut self,
        agent: &AgentKey,
        act: &ProfileAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            ProfileAct::Apply(id) => self.apply_profile(agent, id, window, cx),
            act => self.manage_profile(act, window, cx),
        }
    }

    /// What has nothing to do with the agent.
    pub(crate) fn manage_profile(
        &mut self,
        act: &ProfileAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            ProfileAct::Apply(_) => {}
            ProfileAct::Create(seed) => self.create_profile(seed, window, cx),
            ProfileAct::Edit(id) => {
                let mut kept = self.profiles.kept.iter().flatten();
                if let Some(profile) = kept.find(|profile| profile.id == *id).cloned() {
                    self.edit_profile(profile, window, cx);
                }
            }
            ProfileAct::EditAll => {
                // Without the shell there are no settings either.
                let _ = self.shell.update(cx, |_, cx| cx.emit(Asked::AgentProfiles));
            }
        }
    }

    fn apply_profile(
        &mut self,
        agent: &AgentKey,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(profile) = self.profiles.get(id) else {
            return;
        };
        let Some(said) = self.told.agent(agent).map(|agent| &agent.said) else {
            return;
        };
        let wanted = self.told.directory.wanted.of(said);
        let folder = agent.beside(Folder::new(&*said.cwd));
        let providers = self.providers.get(&folder).map(|all| &**all);
        let own = self.boxes.switching(agent);
        if let Some(choice) = own.pick_profile(&wanted, providers, profile) {
            self.choose_and_keep(agent, choice, window, cx);
        }
        self.refresh_box(agent, window, cx);
    }

    /// Makes a profile at once, without a form. A message offers to take it back.
    pub(crate) fn create_profile(&self, seed: &Seed, window: &Window, cx: &Context<Self>) {
        let id = self.daemon.new_profile_id();
        let profile = seed.profile(id, self.profiles.providers.as_deref());
        let answer = self.daemon.change_profiles(Change::Add(profile.clone()));
        Self::write(answer, window, cx, move |cx| show_saved(profile, cx));
    }

    fn remove_profile(&self, id: &str, window: &Window, cx: &Context<Self>) {
        let answer = self.daemon.change_profiles(Change::Remove(id.to_owned()));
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
}

/// It takes the place of the message about an earlier profile.
fn show_saved(profile: AgentProfile, cx: &mut Context<Screens>) {
    let screens = cx.weak_entity();
    let (id, name) = (profile.id.clone(), profile.name.clone());
    let edited = screens.clone();
    let edit = Button::new(names::PROFILE_EDIT, "Edit", move |shown, window, cx| {
        toast::dismiss(shown, cx);
        let profile = profile.clone();
        // The app may be closing.
        let _ = edited.update(cx, |screens, cx| screens.edit_profile(profile, window, cx));
    });
    let undo = Button::new(names::PROFILE_UNDO, "Undo", move |shown, window, cx| {
        toast::dismiss(shown, cx);
        // The app may be closing.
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
