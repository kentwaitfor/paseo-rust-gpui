//! What this app is, and where to find the people behind Paseo.
//!
//! Not there yet: the news in a sheet of their own, the test of the audio and the updates of the desktop app.

use gpui::prelude::*;
use gpui::{Context, Div, WeakEntity, Window, div};
use paseo_ui::card::{Density, Detail, Room, detail_row, line, round, row, rows, section};
use paseo_ui::control::Press;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::names;

const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
const NEWS: &str = "https://paseo.sh/changelog";

const COMMUNITY: [(Name, &str, Icon, &str); 3] = [
    (
        names::STAR,
        "Star",
        Icon::GitHub,
        "https://github.com/getpaseo/paseo",
    ),
    (
        names::SPONSOR,
        "Sponsor",
        Icon::Heart,
        "https://github.com/sponsors/boudra",
    ),
    (
        names::COMMUNITY,
        "Community",
        Icon::Discord,
        "https://discord.gg/jz8T2uahpH",
    ),
];

fn open(page: &'static str) -> Press {
    Box::new(move |_, _, cx| cx.open_url(page))
}

pub(crate) struct About {
    shell: WeakEntity<Shell>,
    sizing: Sizing,
}

impl About {
    pub(crate) const fn new(shell: WeakEntity<Shell>) -> Self {
        Self {
            shell,
            sizing: Sizing::Pointer,
        }
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    fn app(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let version = div()
            .named(names::APP_VERSION)
            .text_size(size)
            .line_height(line(size, window))
            .text_color(theme.colors.foreground_muted)
            .child(VERSION);
        let version = row(
            ("App version".into(), Some("This device".into())),
            (version.into_any_element(), Room::Own),
            self.sizing,
            theme,
            window,
        );
        let news = Detail {
            label: "What's new".into(),
            hint: Some("Release notes for every version".into()),
            ..Detail::default()
        };
        let density = Density::Page(self.sizing);
        let news = detail_row(
            names::WHATS_NEW,
            news,
            Some(open(NEWS)),
            density,
            theme,
            window,
        );
        let own = [
            version.into_any_element(),
            round(news, (false, true)).into_any_element(),
        ];
        section("About", rows(own, theme), theme, window)
    }

    fn diagnostics(&self, window: &Window, cx: &Context<Self>) -> Div {
        let row = |(name, label),
                   title: &'static str,
                   hint: Option<&'static str>,
                   press: Option<Press>| {
            let button = TextButton::new(name, label, Look::Second).disabled(press.is_none());
            let button = button.draw(self.sizing, window, cx);
            let button = match press {
                Some(press) => button.on_click(press),
                None => button,
            };
            row(
                (title.into(), hint.map(Into::into)),
                (button.into_any_element(), Room::Own),
                self.sizing,
                cx.theme(),
                window,
            )
        };
        let hint = "Collect connection, daemon, provider, desktop, and log details";
        let shell = self.shell.clone();
        let run: Press = Box::new(move |_, _, cx| {
            // Without a shell there is nothing over which it could open.
            let _ = shell.update(cx, |_, cx| cx.emit(Asked::Diagnostics));
        });
        let app = row(
            (names::RUN_DIAGNOSTIC, "Run"),
            "App diagnostic",
            Some(hint),
            Some(run),
        );
        let own = [
            app.named(names::DIAGNOSTIC).into_any_element(),
            // There is no sound yet.
            row((names::TEST_AUDIO, "Play test"), "Test audio", None, None).into_any_element(),
        ];
        let theme = cx.theme();
        section("Diagnostics", rows(own, theme), theme, window)
    }
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let community = COMMUNITY.map(|(name, label, icon, page)| {
            let button = TextButton::new(name, label, Look::Bare).icon(icon);
            button.draw(self.sizing, window, cx).on_click(open(page))
        });
        let community = div()
            .mt_4()
            .flex()
            .flex_wrap()
            .justify_center()
            .items_center()
            .children(community);
        div()
            .flex()
            .flex_col()
            .child(self.app(window, cx))
            .child(self.diagnostics(window, cx))
            .child(community)
    }
}
