//! Saves pictures of the ways to add a host and of their forms. No window opens.
//!
//!   cargo run -p paseo-hosts-view --example add-host-pictures -- <folder>

use std::path::PathBuf;

use gpui::prelude::*;
use gpui::{Context, Window, px, size};
use paseo_hosts::{About, Endpoint, NoLink, Question, Refusal, ServerId};
use paseo_hosts_view::{AddHost, Connecting, PairLink, Trust, Ways, names};
use paseo_ui::driver::picture;
use paseo_ui::shell::Shell;
use paseo_ui::theme::{Preference, ThemeName};

const FAILURE: &str = "We failed to connect to tcp://127.0.0.1:1.
Unable to connect. Check the host/port and that the daemon is reachable.
Details: Transport closed (code 0)";

type Open = fn(&mut Shell, &mut Window, &mut Context<Shell>);

fn ask(about: About, shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) {
    let question = Question {
        server_id: ServerId::new("srv_a").expect("an id"),
        fingerprint: "AAAA BBBB … CCCC DDDD".into(),
        relay: Endpoint::read("relay.example:443").expect("an address"),
        about,
    };
    let trust = cx.new(|_| Trust(question));
    shell.open_sheet(names::TRUST, trust, window, cx);
}

fn main() {
    let folder: PathBuf = std::env::args().nth(1).expect("a folder").into();
    std::fs::create_dir_all(&folder).expect("a folder to write to");
    for (wide, area) in [("wide", (1200., 800.)), ("phone", (390., 844.))] {
        for theme in [ThemeName::Light, ThemeName::Dark] {
            let take = |state: &str, open: Open| {
                let file = folder.join(format!("{wide}-{theme:?}-{state}.png").to_lowercase());
                let area = size(px(area.0), px(area.1));
                let shell = |window: &mut Window, cx: &mut Context<Shell>| {
                    let mut shell = Shell::new(window, cx);
                    shell.welcome(cx);
                    open(&mut shell, window, cx);
                    shell
                };
                picture(&file, area, Preference::Always(theme), shell);
            };
            take("form", |shell, window, cx| {
                let form = cx.new(|cx| AddHost::new(window, cx));
                shell.open_sheet(names::ADD_HOST, form, window, cx);
            });
            take("error", |shell, window, cx| {
                let form = cx.new(|cx| AddHost::new(window, cx));
                form.update(cx, |form, cx| form.fail(FAILURE, cx));
                shell.open_sheet(names::ADD_HOST, form, window, cx);
            });
            take("link", |shell, window, cx| {
                let form = cx.new(|cx| PairLink::new(window, cx));
                shell.open_sheet(names::PAIR, form, window, cx);
            });
            take("link-missing", |shell, window, cx| {
                let form = cx.new(|cx| PairLink::new(window, cx));
                form.update(cx, |form, cx| form.fail(NoLink::Missing.to_string(), cx));
                shell.open_sheet(names::PAIR, form, window, cx);
            });
            take("link-refused", |shell, window, cx| {
                let form = cx.new(|cx| PairLink::new(window, cx));
                let takes = ["password".to_owned()];
                let refusal = Refusal::new("password_required", &takes, None, "host");
                shell.open_sheet(names::PAIR, form.clone(), window, cx);
                window.defer(cx, move |window, cx| {
                    form.update(cx, |form, cx| form.refuse(refusal, window, cx));
                });
            });
            take("trust-new", |shell, window, cx| {
                ask(About::NewHost, shell, window, cx)
            });
            take("trust-other-key", |shell, window, cx| {
                let (label, fingerprint) = ("Box".into(), "CCCC DDDD … EEEE FFFF".into());
                let about = About::KeyChanged { label, fingerprint };
                ask(about, shell, window, cx);
            });
            take("ways", |shell, window, cx| {
                let ways = cx.new(|_| Ways);
                shell.open_sheet(names::WAYS, ways, window, cx);
            });
        }
    }
}
