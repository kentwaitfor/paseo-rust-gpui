//! Opens the app's links from outside, such as `paseo-rs://settings/general`.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::App;
use paseo_content::links::{Address, Place, SCHEME};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{Kept, front, open, say};

/// The link that waits for a window, and whether one is about to open.
#[derive(Clone, Default)]
pub(crate) struct Waiting(Rc<RefCell<State>>);

#[derive(Default)]
struct State {
    link: Option<Place>,
    is_opening: bool,
}

impl Waiting {
    pub(crate) fn set(&self, link: Option<Place>) {
        self.0.borrow_mut().link = link;
    }

    pub(crate) fn window_opens(&self) {
        self.0.borrow_mut().is_opening = true;
    }

    /// The window is there, or it could not open. Gives the link that waited for it.
    pub(crate) fn window_is_done(&self) -> Option<Place> {
        let mut state = self.0.borrow_mut();
        state.is_opening = false;
        state.link.take()
    }

    /// Keeps the link if a window is about to open, and gives it back otherwise.
    fn keep(&self, link: Place) -> Option<Place> {
        let mut state = self.0.borrow_mut();
        if !state.is_opening {
            return Some(link);
        }
        state.link = Some(link);
        None
    }
}

/// Only the app's own scheme leads into it from outside. Paseo's belongs to Paseo.
pub(crate) fn read(link: &str) -> Option<Place> {
    match Address::of(link) {
        Address::Internal { url, place } => {
            let is_own = url
                .split_once(':')
                .is_some_and(|(scheme, _)| scheme == SCHEME);
            is_own.then_some(place)
        }
        _ => None,
    }
}

/// The first link in the arguments that the app was started with.
pub(crate) fn in_arguments(arguments: impl IntoIterator<Item = String>) -> Option<Place> {
    arguments.into_iter().find_map(|argument| read(&argument))
}

/// Opens what the system hands over while the app runs.
pub(crate) fn follow(mut links: UnboundedReceiver<Vec<String>>, cx: &App) {
    cx.spawn(async move |cx| {
        while let Some(links) = links.recv().await {
            cx.update(|cx| {
                for link in links {
                    match read(&link) {
                        Some(to) => go(to, cx),
                        // It may hold a secret.
                        None => say("A link from outside leads nowhere."),
                    }
                }
            });
        }
    })
    .detach();
}

/// As in Paseo, in the window with the focus or another one, and in a new one if there is none.
fn go(to: Place, cx: &mut App) {
    let Some(kept) = cx.try_global::<Kept>().cloned() else {
        return;
    };
    let Some(to) = kept.link.keep(to) else {
        return;
    };
    match front::bring(None, cx) {
        Some(window) => kept.windows.open_link(window, to, cx),
        None => {
            kept.link.set(Some(to));
            open(kept, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::tests::{open as open_window, start};

    #[test]
    fn only_the_own_scheme_leads_into_the_app() {
        assert_eq!(read("paseo-rs://new"), Some(Place::New));
        assert_eq!(read("PASEO-RS://sessions/"), Some(Place::Sessions));
        for link in [
            "paseo://new",
            "https://new",
            "paseo-rs://pair#offer=x",
            "/new",
        ] {
            assert_eq!(read(link), None, "{link}");
        }
        let arguments = [
            "paseo-app",
            "--flag",
            "paseo-rs://nowhere",
            "paseo-rs://new",
        ];
        assert_eq!(in_arguments(arguments.map(Into::into)), Some(Place::New));
    }

    #[test]
    fn a_link_waits_for_a_window_that_is_about_to_open() {
        let waiting = Waiting::default();
        assert_eq!(waiting.keep(Place::New), Some(Place::New));
        waiting.window_opens();
        assert_eq!(waiting.keep(Place::New), None);
        assert_eq!(waiting.keep(Place::Sessions), None);
        assert_eq!(
            waiting.window_is_done(),
            Some(Place::Sessions),
            "the newest"
        );
        assert_eq!(waiting.keep(Place::New), Some(Place::New));
    }

    #[test]
    fn a_link_opens_the_settings_and_one_for_an_agent_waits_for_a_daemon() {
        let mut app = TestAppContext::single();
        let kept = start(&mut app);
        let (hand_over, links) = unbounded_channel();
        app.update(|cx| {
            cx.set_global(kept.clone());
            follow(links, cx);
        });
        let (_, daemons) = open_window(&kept, &mut app);
        let send = |link: &str| {
            hand_over.send(vec![link.to_owned()]).unwrap();
            app.run_until_parked();
            daemons
                .read_with(&app, |daemons, cx| daemons.link_state(cx))
                .unwrap()
        };
        assert_eq!(send("paseo://settings"), (false, None), "it is Paseo's");
        let agent = Place::Agent {
            server: "one".into(),
            agent: "a".into(),
        };
        assert_eq!(send("paseo-rs://h/one/agent/a"), (false, Some(agent)));
        assert_eq!(send("paseo-rs://settings/about"), (true, None));
    }
}
