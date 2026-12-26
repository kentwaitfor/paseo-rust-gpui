//! The choices, and what they are when nobody chose.

use serde_json::{Map, Value, json};

use crate::choice::{
    ChatDisplay, ContentWidth, PullRequestPlace, SendBehavior, SendShortcut, ServiceUrls,
    SyntaxTheme, ThemeChoice, TitleSource, Trailing, Width,
};
use crate::font::{FontFamily, FontSize, SizeOf};
use crate::notifications::Notifications;
use crate::number::whole;
use crate::sidebar::SidebarFooter;

/// Paseo's apps for phones and tablets start with larger fonts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Phone,
    /// A computer, or any browser.
    Desk,
}

/// Everything but chats and code.
#[derive(Debug)]
pub struct Interface;

impl SizeOf for Interface {
    const LEAST: u32 = 10;
    const MOST: u32 = 21;
}

/// The text of chats.
#[derive(Debug)]
pub struct Content;

impl SizeOf for Content {
    const LEAST: u32 = 10;
    const MOST: u32 = 21;
}

#[derive(Debug)]
pub struct Code;

impl SizeOf for Code {
    const LEAST: u32 = 9;
    const MOST: u32 = 22;
}

/// How many lines a terminal keeps above what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scrollback(u32);

impl Scrollback {
    const MOST: u32 = 1_000_000;

    /// What somebody typed, or nothing if it is no number.
    pub fn typed(text: &str) -> Option<Self> {
        Self::read(&Value::from(text))
    }

    fn read(value: &Value) -> Option<Self> {
        whole(value, 0, Self::MOST).map(Self)
    }

    pub const fn lines(self) -> u32 {
        self.0
    }
}

/// What opens beside the chat instead of over it, in Paseo's desktop app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SidePane {
    pub explorer_files: bool,
    pub diffs: bool,
    pub chat_files: bool,
    pub diff_files: bool,
    pub subagents: bool,
}

/// What a person can choose for the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub interface_font: FontFamily,
    pub code_font: FontFamily,
    pub interface_size: FontSize<Interface>,
    pub content_size: FontSize<Content>,
    pub code_size: FontSize<Code>,
    pub content_width: ContentWidth,
    pub syntax_theme: SyntaxTheme,
    pub send_behavior: SendBehavior,
    pub send_shortcut: SendShortcut,
    pub service_urls: ServiceUrls,
    pub scrollback: Scrollback,
    pub title_source: TitleSource,
    pub trailing: Trailing,
    pub expands_thoughts: bool,
    pub chat_display: ChatDisplay,
    pub has_outline: bool,
    pub has_vim_keys: bool,
    pub side_pane: SidePane,
    pub pull_request_place: PullRequestPlace,
    pub sidebar_footer: SidebarFooter,
    /// How the usage of accounts is shown, for the part that shows it. Null if nobody chose.
    pub usage: Value,
    pub notifications: Notifications,
}

impl Settings {
    /// What Paseo has before anybody chooses.
    pub fn new(device: Device) -> Self {
        let (interface, content) = match device {
            Device::Phone => (15, 16),
            Device::Desk => (14, 15),
        };
        Self {
            theme: ThemeChoice::Auto,
            interface_font: FontFamily::default(),
            code_font: FontFamily::default(),
            interface_size: FontSize::nearest(interface),
            content_size: FontSize::nearest(content),
            code_size: FontSize::nearest(12),
            content_width: ContentWidth::Chosen(Width::Default),
            syntax_theme: SyntaxTheme::One,
            send_behavior: SendBehavior::Steer,
            send_shortcut: SendShortcut::Enter,
            service_urls: ServiceUrls::Ask,
            scrollback: Scrollback(10_000),
            title_source: TitleSource::Title,
            trailing: Trailing::Timestamp,
            expands_thoughts: false,
            chat_display: ChatDisplay::CollapseTurns,
            has_outline: true,
            has_vim_keys: false,
            side_pane: SidePane::default(),
            pull_request_place: PullRequestPlace::Explorer,
            sidebar_footer: SidebarFooter::default(),
            usage: Value::Null,
            notifications: Notifications::default(),
        }
    }

    /// What was kept, with Paseo's own choice for whatever is missing or no good. The second part
    /// says whether it was kept in an older way.
    pub(crate) fn read(kept: &Map<String, Value>, device: Device) -> (Self, bool) {
        let own = Self::new(device);
        let get = |name: &str| kept.get(name).unwrap_or(&Value::Null);
        let is = |name: &str, own: bool| get(name).as_bool().unwrap_or(own);
        let font = |name: &str| {
            let text = get(name).as_str().and_then(FontFamily::new);
            text.unwrap_or_default()
        };

        let scale = whole(get("uiFontSize"), 11, 24);
        let interface_size = FontSize::read(get("uiBaseFontSize"));
        let is_scaled = interface_size.is_none() && scale.is_some();
        let interface_size = interface_size.unwrap_or_else(|| {
            scale.map_or(own.interface_size, |scale| {
                // Rounded as in JavaScript, where a half goes up.
                FontSize::unbounded((14 * scale + 8) / 16)
            })
        });
        let content_size = match kept.get("contentFontSize") {
            Some(size) => FontSize::read(size).unwrap_or(own.content_size),
            None => FontSize::unbounded(interface_size.pixels()),
        };

        let pixels = |name| whole(get(name), 600, 4000).map(ContentWidth::Pixels);
        let content_width = Width::read(get("contentWidth"))
            .map(ContentWidth::Chosen)
            .or_else(|| pixels("contentWidth"))
            .or_else(|| pixels("contentMaxWidth"));

        let chat_display = kept.get("chatDisplay").map_or_else(
            || match get("toolCallDetailLevel").as_str() {
                Some("overview" | "concise") => ChatDisplay::CollapseToolCalls,
                Some("detailed") => ChatDisplay::Full,
                _ if is("compactToolCalls", false) => ChatDisplay::CollapseToolCalls,
                _ => ChatDisplay::Full,
            },
            |display| ChatDisplay::read(display).unwrap_or(ChatDisplay::Full),
        );
        let (side_pane, had_pull_requests) = read_side_pane(get("openInSidePane"));

        let settings = Self {
            theme: ThemeChoice::read(get("theme")).unwrap_or(own.theme),
            interface_font: font("uiFontFamily"),
            code_font: font("monoFontFamily"),
            interface_size,
            content_size,
            code_size: FontSize::read(get("codeFontSize")).unwrap_or(own.code_size),
            content_width: content_width.unwrap_or(own.content_width),
            syntax_theme: SyntaxTheme::read(get("syntaxTheme")).unwrap_or(own.syntax_theme),
            send_behavior: SendBehavior::read(get("sendBehavior")).unwrap_or(own.send_behavior),
            send_shortcut: SendShortcut::read(get("sendShortcut")).unwrap_or(own.send_shortcut),
            service_urls: ServiceUrls::read(get("serviceUrlBehavior")).unwrap_or(own.service_urls),
            scrollback: Scrollback::read(get("terminalScrollbackLines")).unwrap_or(own.scrollback),
            title_source: TitleSource::read(get("workspaceTitleSource"))
                .unwrap_or(own.title_source),
            trailing: Trailing::read(get("sidebarWorkspaceTrailing")).unwrap_or(own.trailing),
            expands_thoughts: is("autoExpandReasoning", own.expands_thoughts),
            chat_display,
            has_outline: is("chatOutlineEnabled", own.has_outline),
            has_vim_keys: is("vimKeybindings", own.has_vim_keys),
            side_pane,
            pull_request_place: PullRequestPlace::read(get("pullRequestOpenLocation")).unwrap_or(
                if had_pull_requests {
                    PullRequestPlace::Side
                } else {
                    own.pull_request_place
                },
            ),
            sidebar_footer: SidebarFooter::read(get("sidebarFooterItems")),
            usage: get("usage").clone(),
            notifications: Notifications::read(get("notifications")),
        };
        let had_most = kept.get("contentMaxWidth").is_some_and(Value::is_null)
            || pixels("contentMaxWidth").is_some();
        let is_old = had_most || is_scaled || !kept.contains_key("contentFontSize");
        (settings, is_old)
    }

    /// Puts the choices over what is kept.
    pub(crate) fn write(&self, kept: &mut Map<String, Value>) {
        let side = &self.side_pane;
        let own = json!({
            "theme": self.theme.as_str(),
            "uiFontFamily": self.interface_font.as_str(),
            "monoFontFamily": self.code_font.as_str(),
            "uiBaseFontSize": self.interface_size.pixels(),
            "contentFontSize": self.content_size.pixels(),
            "codeFontSize": self.code_size.pixels(),
            "contentWidth": self.content_width.to_value(),
            "syntaxTheme": self.syntax_theme.as_str(),
            "sendBehavior": self.send_behavior.as_str(),
            "sendShortcut": self.send_shortcut.as_str(),
            "serviceUrlBehavior": self.service_urls.as_str(),
            "terminalScrollbackLines": self.scrollback.lines(),
            "workspaceTitleSource": self.title_source.as_str(),
            "sidebarWorkspaceTrailing": self.trailing.as_str(),
            "autoExpandReasoning": self.expands_thoughts,
            "chatDisplay": self.chat_display.as_str(),
            "chatOutlineEnabled": self.has_outline,
            "vimKeybindings": self.has_vim_keys,
            "openInSidePane": {
                "explorerFiles": side.explorer_files,
                "diffs": side.diffs,
                "chatFiles": side.chat_files,
                "diffFiles": side.diff_files,
                "subagents": side.subagents,
            },
            "pullRequestOpenLocation": self.pull_request_place.as_str(),
            "sidebarFooterItems": self.sidebar_footer.to_value(),
            "notifications": self.notifications.to_value(),
        });
        let Value::Object(own) = own else {
            unreachable!("it is written as an object above")
        };
        kept.remove("contentMaxWidth");
        kept.extend(own);
        if !self.usage.is_null() {
            kept.insert("usage".into(), self.usage.clone());
        }
    }
}

/// The second part says whether pull requests opened there too, which is a choice of its own now.
fn read_side_pane(value: &Value) -> (SidePane, bool) {
    let own = (SidePane::default(), false);
    let Some(kept) = value.as_object() else {
        return own;
    };
    // One of these that is neither yes nor no spoils them all.
    let strict = ["diffs", "explorerChanges", "changesLinks", "pullRequests"];
    if strict
        .iter()
        .any(|name| kept.get(*name).is_some_and(|value| !value.is_boolean()))
    {
        return own;
    }
    let get = |name: &str| kept.get(name).and_then(Value::as_bool);
    let is = |name: &str| get(name).unwrap_or(false);
    let diffs = strict[..3].iter().find_map(|name| get(name));
    let pane = SidePane {
        explorer_files: is("explorerFiles"),
        diffs: diffs.unwrap_or(false),
        chat_files: is("chatFiles"),
        diff_files: is("diffFiles"),
        subagents: is("subagents"),
    };
    (pane, is("pullRequests"))
}
