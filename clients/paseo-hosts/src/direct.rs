//! What the form for a direct connection holds.

use std::fmt;
use std::ops::Range;

use url::form_urlencoded;

use crate::address::{Draft, Endpoint, NotATcpUri, Pasted, TcpUri, Typed};
use crate::javascript::trim;
use crate::offer::{Offer, is_pairing_link};
use crate::{Password, RemoteSsh};

const DEFAULT_PORT: &str = "6767";

/// The form has two ways to say where the daemon is. The hidden one keeps nothing, so that
/// Connect only reads what the person sees.
#[derive(Clone, PartialEq, Eq)]
pub enum DirectConnection {
    Form(DirectForm),
    Uri(DirectUri),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Form,
    Uri,
}

/// The texts of the fields as they stand. The host can hold a whole address, until the person
/// leaves the field.
#[derive(Clone, PartialEq, Eq)]
pub struct DirectForm {
    pub host: String,
    pub port: String,
    pub use_tls: bool,
    pub password: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct DirectUri {
    pub uri: String,
    /// Only after a daemon has asked for a password.
    pub prompt: Option<Prompt>,
}

/// A daemon asked for a password.
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    pub host: String,
    pub password: String,
}

/// How a text changed, which tells a paste from typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// It stays as it is, also when it looks like an address.
    Literal,
    /// What was selected before, in units of UTF-16, where that is known.
    From(Option<Range<usize>>),
}

/// What Connect dials.
#[derive(Clone, PartialEq, Eq)]
pub enum Target {
    Direct {
        /// Without the password, to show it.
        uri: String,
        endpoint: Endpoint,
        use_tls: bool,
        password: Option<Password>,
    },
    /// A link for pairing. Whoever has it can pair.
    Relay {
        link: String,
        password: Option<Password>,
    },
    /// The password is the daemon's. SSH asks for none.
    Ssh {
        way: RemoteSsh,
        password: Option<Password>,
    },
}

/// Any text here can hold a password, so none of them shows.
macro_rules! hide {
    ($($name:ident),*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
hide!(DirectConnection, DirectForm, DirectUri, Prompt, Target);

impl Default for DirectForm {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: DEFAULT_PORT.into(),
            use_tls: false,
            password: String::new(),
        }
    }
}

impl Default for DirectConnection {
    fn default() -> Self {
        Self::Form(DirectForm::default())
    }
}

impl DirectConnection {
    pub fn mode(&self) -> Mode {
        match self {
            Self::Form(_) => Mode::Form,
            Self::Uri(_) => Mode::Uri,
        }
    }

    /// A link for pairing has no fields to put it in.
    pub fn can_switch_to_form(&self) -> bool {
        match self {
            Self::Form(_) => true,
            Self::Uri(uri) => !is_pairing_link(&uri.uri),
        }
    }

    pub fn switch(self, mode: Mode) -> Self {
        match (self, mode) {
            (Self::Form(form), Mode::Uri) => Self::uri(form.to_uri()),
            (Self::Uri(uri), Mode::Form) if !is_pairing_link(&uri.uri) => {
                Self::Form(DirectForm::from_uri(&uri.uri))
            }
            (same, _) => same,
        }
    }

    /// When the person leaves the host: an address in it goes to the fields.
    pub fn commit_host(self) -> Self {
        match self {
            Self::Form(form) => form.paste(&form.host).unwrap_or(Self::Form(form)),
            uri => uri,
        }
    }

    /// Puts an address into the fields. Nothing when it has to stay a text in the field.
    pub fn paste(&self, text: &str) -> Option<Self> {
        match self {
            Self::Form(form) => form.paste(text),
            Self::Uri(_) => None,
        }
    }

    pub fn edit_host(self, text: String, edit: &Edit) -> Self {
        self.edit(|form| {
            if replaces_all(&form.host, &text, edit)
                && let Some(pasted) = form.paste(&text)
            {
                return pasted;
            }
            Self::Form(DirectForm { host: text, ..form })
        })
    }

    pub fn edit_port(self, text: String, edit: &Edit) -> Self {
        self.edit(|form| {
            if replaces_all(&form.port, &text, edit)
                && let Some(pasted) = form.paste(&text)
            {
                return pasted;
            }
            Self::Form(DirectForm {
                port: text,
                ..form.with_host_committed()
            })
        })
    }

    pub fn edit_password(self, password: String) -> Self {
        self.edit(|form| {
            Self::Form(DirectForm {
                password,
                ..form.with_host_committed()
            })
        })
    }

    pub fn set_tls(self, use_tls: bool) -> Self {
        self.edit(|form| {
            Self::Form(DirectForm {
                use_tls,
                ..form.with_host_committed()
            })
        })
    }

    fn edit(self, change: impl FnOnce(DirectForm) -> Self) -> Self {
        match self {
            Self::Form(form) => change(form),
            uri => uri,
        }
    }

    fn uri(uri: String) -> Self {
        Self::Uri(DirectUri { uri, prompt: None })
    }

    /// Another daemon doesn't get the password that was typed for the one before.
    pub fn edit_uri(self, text: String) -> Self {
        match self {
            Self::Uri(DirectUri { prompt, .. }) => {
                let host = host_label(&text);
                let stays = |prompt: &Prompt| host.is_none_or(|host| host == prompt.host);
                Self::Uri(DirectUri {
                    prompt: prompt.filter(stays),
                    uri: text,
                })
            }
            form => form,
        }
    }

    /// The daemon refused without a password, or with a wrong one.
    pub fn ask_for_password(self) -> Self {
        match self {
            Self::Uri(DirectUri { uri, prompt: None }) => {
                let host = host_label(&uri).unwrap_or_else(|| "host".into());
                let password = String::new();
                let prompt = Some(Prompt { host, password });
                Self::Uri(DirectUri { uri, prompt })
            }
            same => same,
        }
    }

    pub fn answer_prompt(mut self, password: String) -> Self {
        if let Self::Uri(DirectUri {
            prompt: Some(prompt),
            ..
        }) = &mut self
        {
            prompt.password = password;
        }
        self
    }

    /// What Connect dials.
    pub fn target(&self) -> Result<Target, NotATcpUri> {
        match self.clone().commit_host() {
            Self::Form(form) => dial(&form.draft().to_uri()?, None),
            Self::Uri(DirectUri { uri, prompt }) => {
                let password = prompt.and_then(|prompt| Password::new(prompt.password));
                let uri = trim(&uri);
                if is_pairing_link(uri) {
                    let link = uri.to_owned();
                    return Ok(Target::Relay { link, password });
                }
                dial(uri, password)
            }
        }
    }
}

fn dial(uri: &str, password: Option<Password>) -> Result<Target, NotATcpUri> {
    let read = TcpUri::read(uri)?;
    Ok(Target::Direct {
        uri: read.to_text()?,
        endpoint: read.endpoint,
        use_tls: read.use_tls,
        password: password.or(read.password),
    })
}

impl DirectForm {
    fn paste(&self, text: &str) -> Option<DirectConnection> {
        if is_pairing_link(text) {
            return Some(DirectConnection::uri(trim(text).to_owned()));
        }
        let pasted = Pasted::read(text)?;
        Some(DirectConnection::Form(Self {
            host: pasted.host,
            port: pasted.port.unwrap_or_else(|| self.port.clone()),
            use_tls: pasted.use_tls.unwrap_or(self.use_tls),
            password: pasted.password.unwrap_or_else(|| self.password.clone()),
        }))
    }

    /// Not when it would leave the form.
    fn with_host_committed(self) -> Self {
        match self.paste(&self.host) {
            Some(DirectConnection::Form(form)) => form,
            _ => self,
        }
    }

    fn draft(&self) -> Draft {
        Draft::new(&self.host, &self.port, self.use_tls, &self.password)
    }

    /// As a text, so that a bad port goes along and Connect can say so.
    fn to_uri(&self) -> String {
        if is_pairing_link(&self.host) {
            return trim(&self.host).to_owned();
        }
        let draft = self.clone().with_host_committed().draft();
        if draft.typed.host.is_empty() {
            return String::new();
        }
        let mut query = form_urlencoded::Serializer::new(String::new());
        if draft.use_tls {
            query.append_pair("ssl", "true");
        }
        if !draft.password.is_empty() {
            query.append_pair("password", &draft.password);
        }
        let query = query.finish();
        let mark = if query.is_empty() { "" } else { "?" };
        let (host, port) = (draft.typed.host_in_uri(), draft.port);
        format!("tcp://{host}:{port}{mark}{query}")
    }

    fn from_uri(uri: &str) -> Self {
        let typed = Typed::read(uri);
        if typed.host.is_empty() {
            return Self::default();
        }
        let port = typed.typed_port().or(typed.default_port());
        Self {
            port: port.unwrap_or(DEFAULT_PORT).to_owned(),
            use_tls: typed.use_tls().unwrap_or(false),
            password: typed.password.unwrap_or_default(),
            host: typed.host,
        }
    }
}

/// The name for a daemon in the question for its password.
fn host_label(uri: &str) -> Option<String> {
    if is_pairing_link(uri) {
        return uri
            .parse()
            .ok()
            .map(|offer: Offer| offer.server_id.as_str().to_owned());
    }
    let typed = Typed::read(uri);
    let port = typed.typed_port()?;
    (!typed.host.is_empty()).then(|| format!("{}:{port}", typed.host_in_uri()))
}

/// Whether a change put an address in the place of all that was there.
fn replaces_all(before: &str, after: &str, edit: &Edit) -> bool {
    let Edit::From(selection) = edit else {
        return false;
    };
    if after == before {
        return false;
    }
    let is_delimiter = |unit: &u16| b":[]/".iter().any(|it| u16::from(*it) == *unit);
    let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
    let (before, now) = (units(before), units(after));
    let is_address = || now.len() >= 2 && (is_pairing_link(after) || now.iter().any(is_delimiter));
    if before.is_empty() {
        return is_address();
    }
    if let Some(selection) = selection {
        let start = selection.start.min(selection.end).min(before.len());
        let end = selection.start.max(selection.end).min(before.len());
        if start == 0 && end == before.len() {
            return is_address();
        }
        let (kept, tail) = (&before[..start], &before[end..]);
        let fits = now.len() >= kept.len() + tail.len();
        if fits && now.starts_with(kept) && now.ends_with(tail) {
            return false;
        }
    }
    let same = |pairs: &mut dyn Iterator<Item = (&u16, &u16)>| {
        pairs.take_while(|(one, other)| one == other).count()
    };
    let start = same(&mut before.iter().zip(&now));
    let least = before.len().min(now.len());
    let end = same(&mut before.iter().rev().zip(now.iter().rev())).min(least - start);
    let inserted = &now[start..now.len() - end];
    inserted.len() >= 2
        && (start == 0 || end == 0)
        && (is_pairing_link(after) || inserted.iter().any(is_delimiter))
}
