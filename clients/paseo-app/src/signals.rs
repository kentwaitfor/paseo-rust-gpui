//! The system, or somebody in a terminal, asks the app to end. Then it quits as from its menu.

use gpui::App;
use tokio::signal::unix::{SignalKind, signal};

pub(crate) fn follow(cx: &App) {
    for kind in [
        SignalKind::hangup(),
        SignalKind::interrupt(),
        SignalKind::terminate(),
    ] {
        match signal(kind) {
            Ok(mut asked) => cx
                .spawn(async move |cx| {
                    asked.recv().await;
                    cx.update(|cx| {
                        // As in Paseo, only the first signal counts.
                        if !crate::local_daemon::is_quitting(cx) {
                            crate::local_daemon::quit(cx);
                        }
                    });
                })
                .detach(),
            Err(why) => crate::say(&format!("The app can't be asked to end: {why}")),
        }
    }
}
