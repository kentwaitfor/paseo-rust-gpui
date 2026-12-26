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
use paseo_workspaces::{AgentKey, Folder, HostId};

use crate::daemon::Answer;
use crate::names;

use crate::screens::Screens;

/// So long can the user take a new profile back.
const SAVED_STAYS: Duration = Duration::from_secs(6);

impl Screens {
    /// Takes over which agent profiles the daemon keeps.
    pub fn follow_profiles(
        &mut self,
        host: &HostId,
        kept: Option<Vec<AgentProfile>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = self.hosts.at_mut(host);
        if let Some(own) = own.filter(|own| own.profiles.kept != kept) {
            own.profiles.kept = kept;
            self.refresh_boxes(window, cx);
        }
    }

    /// Takes over which providers the daemon has, whatever the folder.
    pub fn follow_host_providers(
        &mut self,
        host: &HostId,
        providers: Catalog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.profile_editor.as_ref();
        if let Some(editor) = editor.filter(|editor| editor.host == *host) {
            let providers = Some(providers.clone());
            editor
                .form
                .update(cx, |form, cx| form.follow(providers, cx));
        }
        if let Some(own) = self.hosts.at_mut(host) {
            own.profiles.providers = Some(providers);
        }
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
    pub(crate) fn with_profiles(&self, host: &HostId, mut controls: Controls) -> Controls {
        let own = self.hosts.at(host);
        let kept = own.filter(|own| own.told.keeps_profiles);
        let kept = kept.and_then(|own| own.profiles.kept.as_deref());
        let providers = own.and_then(|own| own.profiles.providers.as_deref());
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
            act => self.manage_profile(agent.host(), act, window, cx),
        }
    }

    /// What has nothing to do with the agent.
    pub(crate) fn manage_profile(
        &mut self,
        host: &HostId,
        act: &ProfileAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            ProfileAct::Apply(_) => {}
            ProfileAct::Create(seed) => self.create_profile(host, seed, window, cx),
            ProfileAct::Edit(id) => {
                let own = self.hosts.at(host);
                if let Some(profile) = own.and_then(|own| own.profiles.get(id)).cloned() {
                    self.edit_profile(host, profile, window, cx);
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
        let Some(host) = self.hosts.at(agent.host()) else {
            return;
        };
        let Some(profile) = host.profiles.get(id) else {
            return;
        };
        let Some(said) = self.hosts.agent(agent).map(|agent| &agent.said) else {
            return;
        };
        let wanted = host.told.directory.wanted.of(said);
        let folder = agent.beside(Folder::new(&*said.cwd));
        let providers = self.providers.get(&folder).map(|all| &**all);
        let own = self.boxes.switching(agent);
        if let Some(choice) = own.pick_profile(&wanted, providers, profile) {
            self.choose_and_keep(agent, choice, window, cx);
        }
        self.refresh_box(agent, window, cx);
    }

    /// Makes a profile at once, without a form. A message offers to take it back.
    pub(crate) fn create_profile(
        &self,
        host: &HostId,
        seed: &Seed,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some(own) = self.hosts.at(host) else {
            return;
        };
        let id = own.daemon.new_profile_id();
        let profile = seed.profile(id, own.profiles.providers.as_deref());
        let answer = own.daemon.change_profiles(Change::Add(profile.clone()));
        let host = host.clone();
        Self::write(answer, window, cx, move |cx| show_saved(host, profile, cx));
    }

    fn remove_profile(&self, host: &HostId, id: &str, window: &Window, cx: &Context<Self>) {
        let Some(daemon) = self.hosts.daemon(host) else {
            return;
        };
        let answer = daemon.change_profiles(Change::Remove(id.to_owned()));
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
fn show_saved(host: HostId, profile: AgentProfile, cx: &mut Context<Screens>) {
    let screens = cx.weak_entity();
    let home = host.clone();
    let (id, name) = (profile.id.clone(), profile.name.clone());
    let edited = screens.clone();
    let edit = Button::new(names::PROFILE_EDIT, "Edit", move |shown, window, cx| {
        toast::dismiss(shown, cx);
        let profile = profile.clone();
        // The app may be closing.
        let _ = edited.update(cx, |screens, cx| {
            screens.edit_profile(&home, profile, window, cx);
        });
    });
    let undo = Button::new(names::PROFILE_UNDO, "Undo", move |shown, window, cx| {
        toast::dismiss(shown, cx);
        // The app may be closing.
        let _ = screens.update(cx, |screens, cx| {
            screens.remove_profile(&host, &id, window, cx);
        });
    });
    let saved = Toast::success(format!("Saved \"{name}\""))
        .named(names::PROFILE_SAVED)
        .stays(SAVED_STAYS)
        .button(edit)
        .button(undo.says("Undo saving profile").outlined());
    toast::show(saved, cx);
}

fn tell_failure(why: &Failure, cx: &mut Context<Screens>) {
    toast::show(Toast::error(why.to_string()), cx);
}
