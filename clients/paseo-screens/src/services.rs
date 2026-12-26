//! Where the address of a script's service opens: in a browser tab, or in the browser of the system.

use std::rc::Rc;

use gpui::{App, Context, Global, Window};
use paseo_settings::ServiceUrls;
use paseo_ui::question::{self, Question};

use crate::screens::Screens;

type Keep = dyn Fn(ServiceUrls, &mut App);

/// Set this whenever the user chooses something else. Without it, each address is asked about.
#[derive(Clone)]
pub struct Services {
    chosen: ServiceUrls,
    keep: Rc<Keep>,
}

impl Global for Services {}

impl Services {
    /// `keep` hears what the user does not want to be asked about again.
    pub fn new(chosen: ServiceUrls, keep: impl Fn(ServiceUrls, &mut App) + 'static) -> Self {
        let keep = Rc::new(keep);
        Self { chosen, keep }
    }

    pub fn set(self, cx: &mut App) {
        cx.set_global(self);
    }
}

impl Screens {
    /// Opens it where the user wants it, and asks if nobody knows that. Without browser tabs, there is nothing to ask.
    pub(crate) fn open_service(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.browsing.is_possible(cx) {
            return self.follow_link(url, window, cx);
        }
        let chosen = cx.try_global::<Services>().map(|own| own.chosen);
        match chosen.unwrap_or(ServiceUrls::Ask) {
            ServiceUrls::InApp => self.new_browser(Some(url), window, cx),
            ServiceUrls::External => self.follow_link(url, window, cx),
            ServiceUrls::Ask => self.ask_about_service(url, window, cx),
        }
    }

    fn ask_about_service(&self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = format!("Open {url}?");
        let question = Question::new("Open service URL", text, "In Paseo").no("External browser");
        let answer = question::ask_with_tick(question, "Don't ask again", window, cx);
        let url = url.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            let (is_here, is_last) = answer.await;
            // There may be no window any more.
            let _ = screens.update_in(cx, |screens, window, cx| {
                if is_last && let Some(own) = cx.try_global::<Services>().cloned() {
                    let chosen = match is_here {
                        true => ServiceUrls::InApp,
                        false => ServiceUrls::External,
                    };
                    (own.keep)(chosen, cx);
                }
                match is_here {
                    true => screens.new_browser(Some(&url), window, cx),
                    false => screens.follow_link(&url, window, cx),
                }
            });
        })
        .detach();
    }
}
