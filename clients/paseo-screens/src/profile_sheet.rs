//! The form for an agent profile over a chat. The settings have the same one on a page.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Subscription, Task, Window};
use paseo_composer::profiles::roster::Change;
use paseo_composer::{Available, Setup};
use paseo_profiles_view::{
    ProfileForm, ProfileSheet, ProfileStore, Saved, SheetWish, names, remove_question,
    unable_to_save,
};
use paseo_protocol::AgentProfile;
use paseo_ui::question::ask;
use paseo_workspaces::{Folder, HostId};

use crate::daemon::{Answer, Daemon};
use crate::screens::Screens;

/// The profiles of a daemon.
struct Store(Rc<dyn Daemon>);

fn told<T: 'static>(answer: Answer<T>, cx: &App) -> Task<Result<T, String>> {
    cx.spawn(async move |_| answer.await.map_err(|why| why.to_string()))
}

impl ProfileStore for Store {
    fn new_id(&self) -> String {
        self.0.new_profile_id()
    }

    fn change(&self, change: Change, cx: &App) -> Task<Result<bool, String>> {
        told(self.0.change_profiles(change), cx)
    }

    fn options(&self, setup: Setup, cx: &App) -> Task<Result<Available, String>> {
        told(self.0.options(setup), cx)
    }

    fn look_again(&self, provider: &str, cx: &App) -> Task<Result<(), String>> {
        told(self.0.retry_provider(&Folder::new(""), provider), cx)
    }
}

pub(crate) struct Editor {
    /// The daemon that keeps the profile.
    pub(crate) host: HostId,
    profile: AgentProfile,
    pub(crate) form: Entity<ProfileForm>,
    sheet: Entity<ProfileSheet>,
    _heard: [Subscription; 2],
}

impl Screens {
    /// Opens the form. As in Paseo, closing it loses what was written without a question.
    pub(crate) fn edit_profile(
        &mut self,
        host: &HostId,
        profile: AgentProfile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(own) = self.hosts.at(host) else {
            return;
        };
        let store = Rc::new(Store(own.daemon.clone()));
        let providers = own.profiles.providers.clone();
        let form = cx.new(|cx| ProfileForm::new(Some(&profile), providers, store, window, cx));
        let sheet = cx.new(|cx| ProfileSheet::new(form.clone(), cx));
        let saved = cx.subscribe(&form, |screens, form, Saved, cx| {
            screens.close_profile(&form, cx);
        });
        let heard = cx.subscribe_in(&sheet, window, Self::hear_profile_sheet);
        let shown = sheet.clone();
        let opened = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::SHEET, shown, window, cx);
        });
        // Without the shell there is nothing to show it in.
        self.profile_editor = opened.is_ok().then(|| Editor {
            host: host.clone(),
            profile,
            form,
            sheet,
            _heard: [saved, heard],
        });
    }

    fn close_profile(&mut self, form: &Entity<ProfileForm>, cx: &mut Context<Self>) {
        let editor = &mut self.profile_editor;
        if let Some(editor) = editor.take_if(|editor| editor.form == *form) {
            editor.sheet.update(cx, ProfileSheet::leave);
        }
    }

    fn hear_profile_sheet(
        &mut self,
        sheet: &Entity<ProfileSheet>,
        wish: &SheetWish,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self.profile_editor.as_ref();
        let Some(editor) = editor.filter(|editor| editor.sheet == *sheet) else {
            return;
        };
        let form = editor.form.clone();
        match wish {
            SheetWish::Close | SheetWish::Left => self.close_profile(&form, cx),
            SheetWish::Remove => {
                let (host, profile) = (editor.host.clone(), editor.profile.clone());
                self.ask_to_remove_profile(&host, &profile, form, window, cx);
            }
        }
    }

    fn ask_to_remove_profile(
        &self,
        host: &HostId,
        profile: &AgentProfile,
        form: Entity<ProfileForm>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Somebody may have renamed it since.
        let own = self.hosts.at(host);
        let own = own.and_then(|own| Some((&own.daemon, own.profiles.get(&profile.id)?)));
        let Some((daemon, profile)) = own else {
            return;
        };
        let answer = ask(remove_question(&profile.name), window, cx);
        let (daemon, id) = (daemon.clone(), profile.id.clone());
        cx.spawn(async move |screens, cx| {
            if !answer.await {
                return;
            }
            let removed = daemon.change_profiles(Change::Remove(id)).await;
            // The app may be closing.
            let _ = screens.update(cx, |screens, cx| match removed {
                Ok(true) => screens.close_profile(&form, cx),
                Ok(false) => {}
                Err(why) => unable_to_save(&why.to_string(), cx),
            });
        })
        .detach();
    }
}
