//! The skills that come with Paseo: whether a host has them, and which.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, SharedString, Task, WeakEntity, Window, div};
use paseo_settings::skills::{Saved, Selection, Skills};
use paseo_ui::card::{Beside, Room, card, line, row, rows, section, section_with, text_name};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::question::{Question, ask};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::shell::Shell;
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};

use crate::heading::link;
use crate::names;
use crate::tools::HostStore;

const PAGE: &str = "https://paseo.sh/docs/skills";
const TITLE: &str = "Paseo skills";

/// The part of the page about them.
pub(crate) struct SkillsCard {
    shell: WeakEntity<Shell>,
    store: Option<Rc<dyn HostStore>>,
    is_online: bool,
    /// Whether the daemon can do it.
    has_skills: bool,
    is_shown: bool,
    skills: Option<Skills>,
    reading: Option<Task<()>>,
    /// What changes them now.
    working: Option<Task<()>>,
    sizing: Sizing,
}

impl SkillsCard {
    pub(crate) fn new(shell: &Entity<Shell>) -> Self {
        Self {
            shell: shell.downgrade(),
            store: None,
            is_online: false,
            has_skills: false,
            is_shown: false,
            skills: None,
            reading: None,
            working: None,
            sizing: Sizing::Pointer,
        }
    }

    pub(crate) fn set_store(&mut self, store: Option<Rc<dyn HostStore>>, cx: &mut Context<Self>) {
        self.store = store;
        self.skills = None;
        self.reading = None;
        self.working = None;
        self.read(cx);
        cx.notify();
    }

    pub(crate) fn set_online(&mut self, is_online: bool, has_skills: bool, cx: &mut Context<Self>) {
        if (self.is_online, self.has_skills) != (is_online, has_skills) {
            (self.is_online, self.has_skills) = (is_online, has_skills);
            self.read(cx);
            cx.notify();
        }
    }

    pub(crate) fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        self.read(cx);
    }

    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    /// Asks the daemon each time that somebody comes to the page.
    fn read(&mut self, cx: &mut Context<Self>) {
        if !(self.is_shown && self.is_online && self.has_skills) {
            self.reading = None;
            return;
        }
        let Some(store) = &self.store else { return };
        let skills = store.skills(cx);
        self.reading = Some(cx.spawn(async move |card, cx| {
            let skills = skills.await;
            let _ = card.update(cx, |card, cx| match skills {
                Ok(skills) => card.take(skills, cx),
                Err(_) => fail("Unable to check orchestration skills status.", cx),
            });
        }));
    }

    pub(crate) fn take(&mut self, skills: Skills, cx: &mut Context<Self>) {
        self.skills = Some(skills);
        cx.notify();
    }

    /// Installs or updates what is selected, or removes all.
    fn work(&mut self, installs: bool, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let (done, problem) = if installs {
            let problem = "Unable to update orchestration skills.";
            (store.install_skills(cx), problem)
        } else {
            let problem = "Unable to uninstall orchestration skills.";
            (store.uninstall_skills(cx), problem)
        };
        self.working = Some(cx.spawn(async move |card, cx| {
            let done = done.await;
            let _ = card.update(cx, |card, cx| {
                match done {
                    Ok(skills) => card.take(skills, cx),
                    Err(_) => fail(problem, cx),
                }
                if let Some(done) = card.working.take() {
                    done.detach();
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn work_if(question: Question, installs: bool, window: &mut Window, cx: &mut Context<Self>) {
        let answer = ask(question, window, cx);
        cx.spawn(async move |card, cx| {
            if answer.await {
                let _ = card.update(cx, |card, cx| {
                    if card.working.is_none() {
                        card.work(installs, cx);
                    }
                });
            }
        })
        .detach();
    }

    fn turn(&mut self, are_installed: bool, window: &mut Window, cx: &mut Context<Self>) {
        if are_installed {
            let text = "Removes all Paseo orchestration skills from ~/.agents, ~/.claude, ~/.codex, and ~/.gemini/config on this host.";
            let question = Question::new("Uninstall Paseo skills?", text, "Uninstall");
            Self::work_if(question, false, window, cx);
        } else {
            self.work(true, cx);
        }
    }

    fn choose(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(store), Some(skills)) = (self.store.clone(), self.skills.clone()) else {
            return;
        };
        let card = cx.weak_entity();
        let sheet = cx.new(|_| SkillSheet {
            draft: skills.selection.clone(),
            skills,
            store,
            card,
            is_saving: false,
            has_failed: false,
        });
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_sheet(names::SKILLS_SHEET, sheet, window, cx);
        });
    }

    fn row(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let is_working = self.working.is_some();
        let may_work = !is_working && self.skills.is_some();
        let skills = self.skills.as_ref();
        let are_installed = skills.is_some_and(Skills::are_installed);
        let has_wanted = skills.is_some_and(Skills::has_wanted);
        let update = skills.and_then(Skills::update);
        let hint = match update {
            Some(_) => "Update available",
            None => "Install bundled help, plugin, and orchestration skills",
        };
        let update = update.map(|update| {
            let label = if is_working { "Working..." } else { "Update" };
            TextButton::new(names::UPDATE_SKILLS, label, Look::Outlined)
                .disabled(is_working)
                .draw(self.sizing, window, cx)
                .on_click(Box::new(cx.listener(move |_, _, window, cx| {
                    let question = Question::new("Update Paseo skills?", update.clone(), "Update");
                    Self::work_if(question, true, window, cx);
                })))
        });
        let choose = TextButton::of_icon(names::CHOOSE_SKILLS, "Choose skills", Icon::Sliders)
            .disabled(!may_work)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, window, cx| {
                this.choose(window, cx);
            })));
        let turn = cx.listener(move |this, _, window, cx| this.turn(are_installed, window, cx));
        let may_turn = may_work && (are_installed || has_wanted);
        let turn = switch(
            names::SKILLS_SWITCH,
            TITLE,
            are_installed,
            may_turn.then(|| Box::new(turn) as _),
            self.sizing,
            window,
            cx,
        );
        let controls = div().flex().items_center().gap_2();
        let controls = controls.children(update).child(choose).child(turn);
        row(
            (TITLE.into(), Some(hint.into())),
            (controls.into_any_element(), Room::Own),
            self.sizing,
            cx.theme(),
            window,
        )
    }

    fn unavailable(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let text = if self.is_online {
            "Update this host to manage orchestration skills"
        } else {
            "Connect to this host to manage orchestration skills"
        };
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        let text = div()
            .named(text_name(text))
            .text_size(size)
            .line_height(line(size, window))
            .text_color(theme.colors.foreground_muted)
            .child(text);
        card(theme)
            .p_4()
            .child(text)
            .named(names::SKILLS_UNAVAILABLE)
    }
}

fn fail(text: &'static str, cx: &mut gpui::App) {
    toast::show(Toast::error(text), cx);
}

impl Render for SkillsCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = if self.is_online && self.has_skills {
            let row = self.row(window, cx);
            let card = rows([row], cx.theme()).named(names::SKILLS_CARD);
            card.into_any_element()
        } else {
            self.unavailable(window, cx).into_any_element()
        };
        let beside = Beside {
            end: Some(link(names::SKILLS_PAGE, "Skills", PAGE, None, window, cx)),
            ..Beside::default()
        };
        section_with("Skills", beside, content, cx.theme(), window)
    }
}

/// Where a person chooses which skills a host has.
struct SkillSheet {
    /// As they were when it opened.
    skills: Skills,
    draft: Selection,
    store: Rc<dyn HostStore>,
    card: WeakEntity<SkillsCard>,
    is_saving: bool,
    has_failed: bool,
}

impl EventEmitter<Done> for SkillSheet {}

impl SkillSheet {
    fn save(&mut self, agreed: Vec<String>, window: &Window, cx: &mut Context<Self>) {
        let was_asked = !agreed.is_empty();
        let saved = self.store.select_skills(self.draft.clone(), agreed, cx);
        (self.is_saving, self.has_failed) = (true, false);
        cx.spawn_in(window, async move |sheet, cx| {
            let saved = saved.await;
            let _ = sheet.update_in(cx, |sheet, window, cx| {
                sheet.is_saving = false;
                match saved {
                    Ok(Saved::Done(skills)) => {
                        let _ = sheet.card.update(cx, |card, cx| card.take(skills, cx));
                        cx.emit(Done);
                    }
                    Ok(Saved::Deletes(skills)) if !was_asked => {
                        Self::ask_to_delete(skills, window, cx);
                    }
                    // Something else changed them again while the question was there.
                    Ok(Saved::Deletes(_)) => sheet.has_failed = true,
                    Err(_) => {
                        sheet.has_failed = true;
                        fail("Unable to save the orchestration skills selection.", cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn ask_to_delete(skills: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let text = format!(
            "{} will be deleted from ~/.agents, ~/.claude, ~/.codex, and ~/.gemini/config on this host. Anything you added inside those skill folders is deleted too.",
            skills.join(", ")
        );
        let answer = ask(
            Question::new("Remove deselected skills?", text, "Remove"),
            window,
            cx,
        );
        cx.spawn_in(window, async move |sheet, cx| {
            if answer.await {
                let _ = sheet.update_in(cx, |sheet, window, cx| sheet.save(skills, window, cx));
            }
        })
        .detach();
    }

    fn all(&self, sizing: Sizing, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        const TITLE: &str = "All skills";
        let takes_all = self.draft == Selection::All;
        let turn = cx.listener(move |this, _, _, cx| {
            this.draft = if takes_all {
                this.skills.each()
            } else {
                Selection::All
            };
            cx.notify();
        });
        let turn = switch(
            names::ALL_SKILLS,
            TITLE,
            takes_all,
            (!self.is_saving).then(|| Box::new(turn) as _),
            sizing,
            window,
            cx,
        );
        let hint = "Keep every bundled skill installed, including ones added later.";
        row(
            (TITLE.into(), Some(hint.into())),
            (turn.into_any_element(), Room::Own),
            sizing,
            cx.theme(),
            window,
        )
    }

    fn skill(
        &self,
        name: &str,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let may_turn = self.draft != Selection::All && !self.is_saving;
        let own = name.to_owned();
        let turn = cx.listener(move |this, _, _, cx| {
            this.draft.turn(&own);
            cx.notify();
        });
        let title: SharedString = name.to_owned().into();
        let turn = switch(
            names::skill(name),
            title.clone(),
            self.draft.has(name),
            may_turn.then(|| Box::new(turn) as _),
            sizing,
            window,
            cx,
        );
        let turn = (turn.into_any_element(), Room::Own);
        row((title, None), turn, sizing, cx.theme(), window)
    }
}

impl Filling for SkillSheet {
    fn title(&self) -> SharedString {
        "Choose skills".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let all = self.all(sizing, window, cx);
        let names = &self.skills.available;
        let each: Vec<_> = names
            .iter()
            .map(|name| self.skill(name, sizing, window, cx))
            .collect();
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        let text = |text: &'static str| {
            div()
                .named(text_name(text))
                .text_size(size)
                .line_height(line(size, window))
                .child(text)
        };
        let all = rows([all], theme).named(names::ALL_SKILLS_CARD);
        let each = if each.is_empty() {
            let none = text("This host bundles no skills.");
            let none = none.text_color(theme.colors.foreground_muted);
            card(theme).p_4().child(none)
        } else {
            rows(each, theme)
        };
        let each = each.named(names::EACH_SKILL_CARD);
        let problem = self.has_failed.then(|| {
            text("Could not save your skill selection.")
                .mt_1()
                .text_color(theme.colors.signals.status_danger)
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(all)
            .child(section("Bundled skills", each, theme, window).mb_0())
            .children(problem)
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cancel = TextButton::new(names::CANCEL_SKILLS, "Cancel", Look::Second)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let label = if self.is_saving { "Saving..." } else { "Save" };
        let save = TextButton::new(names::SAVE_SKILLS, label, Look::Main)
            .running(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, window, cx| {
                this.save(vec![], window, cx);
            })));
        div()
            .flex()
            .gap_3()
            .child(cancel.flex_1())
            .child(save.flex_1())
    }

    fn may_close(&self) -> bool {
        !self.is_saving
    }
}
