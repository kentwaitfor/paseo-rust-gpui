//! A way to a daemon through the user's own SSH.

use std::num::NonZeroU16;

use serde_json::{Value, json};
use url::Url;

use crate::javascript::{decode_uri_component, encode_uri_component, is_space, trim};

/// Where a daemon listens on the other machine if nobody says it.
const USUAL_PORT: NonZeroU16 = NonZeroU16::new(6869).unwrap();

/// What SSH calls the other machine: a name or an address, or one from the user's own settings for
/// SSH. The name of a user can stand before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshHost(String);

impl SshHost {
    /// Nothing for what SSH would take for an option, or for more than one word.
    pub fn new(text: &str) -> Option<Self> {
        let text = trim(text);
        let is_good = !text.is_empty() && !text.contains(is_space) && !text.starts_with('-');
        is_good.then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A daemon that listens only on its own machine, where SSH leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteSsh {
    pub host: SshHost,
    /// Without one, SSH decides.
    pub ssh_port: Option<NonZeroU16>,
    pub daemon_port: NonZeroU16,
}

/// Why a text leads nowhere, in Paseo's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotSsh {
    #[error("SSH host is required")]
    Empty,
    #[error("Enter a valid ssh:// host")]
    Invalid,
}

impl std::str::FromStr for RemoteSsh {
    type Err = NotSsh;

    /// Reads `ssh://user@host:22?daemonPort=6869`.
    fn from_str(text: &str) -> Result<Self, NotSsh> {
        let text = trim(text);
        if text.is_empty() {
            return Err(NotSsh::Empty);
        }
        read(text).ok_or(NotSsh::Invalid)
    }
}

fn read(text: &str) -> Option<RemoteSsh> {
    let url = Url::parse(text).ok()?;
    let has_password = url.password().is_some_and(|it| !it.is_empty());
    let has_more =
        !matches!(url.path(), "" | "/") || url.fragment().is_some_and(|it| !it.is_empty());
    if url.scheme() != "ssh" || has_password || has_more {
        return None;
    }
    let mut daemon_port = None;
    for (name, value) in url.query_pairs() {
        if name != "daemonPort" || daemon_port.is_some() {
            return None;
        }
        daemon_port = Some(port(&value)?);
    }
    let machine = url.host_str().unwrap_or_default();
    let inner = machine
        .strip_prefix('[')
        .and_then(|it| it.strip_suffix(']'));
    let machine = SshHost::new(inner.unwrap_or(machine))?;
    let user = decode_uri_component(url.username())?;
    let host = if user.is_empty() {
        machine
    } else {
        SshHost::new(&format!("{user}@{}", machine.0))?
    };
    let ssh_port = match url.port() {
        Some(port) => Some(NonZeroU16::new(port)?),
        None => None,
    };
    Some(RemoteSsh {
        host,
        ssh_port,
        daemon_port: daemon_port.unwrap_or(USUAL_PORT),
    })
}

/// JavaScript takes more than digits for a number, such as ` 7e3 `.
fn port(text: &str) -> Option<NonZeroU16> {
    of_number(trim(text).parse().ok()?)
}

/// A port as a kept list can have it.
pub(crate) fn of_number(number: f64) -> Option<NonZeroU16> {
    let is_port = number.fract() == 0. && (1. ..=65535.).contains(&number);
    is_port.then(|| NonZeroU16::new(number as u16)).flatten()
}

impl RemoteSsh {
    /// The port of the daemon, if it isn't the usual one.
    fn own_daemon_port(&self) -> Option<NonZeroU16> {
        (self.daemon_port != USUAL_PORT).then_some(self.daemon_port)
    }

    pub(crate) fn id(&self) -> String {
        let text = |port: Option<NonZeroU16>| port.map(|port| port.to_string()).unwrap_or_default();
        let host = encode_uri_component(&self.host.0);
        let [ssh, daemon] = [self.ssh_port, self.own_daemon_port()].map(text);
        format!("ssh:{host}:{ssh}:{daemon}")
    }

    pub(crate) fn to_value(&self) -> Value {
        let mut value = json!({ "id": self.id(), "type": "remoteSsh", "host": self.host.0 });
        for (name, port) in [
            ("sshPort", self.ssh_port),
            ("daemonPort", self.own_daemon_port()),
        ] {
            if let Some(port) = port {
                value[name] = port.get().into();
            }
        }
        value
    }

    /// A kept one, or nothing if it leads nowhere.
    pub(crate) fn kept(host: &str, ssh: Option<f64>, daemon: Option<f64>) -> Option<Self> {
        let read = |port: Option<f64>| match port {
            Some(port) => of_number(port).map(Some),
            None => Some(None),
        };
        Some(Self {
            host: SshHost::new(host)?,
            ssh_port: read(ssh)?,
            daemon_port: read(daemon)?.unwrap_or(USUAL_PORT),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(text: &str) -> Option<(String, Option<u16>, u16)> {
        let read: RemoteSsh = text.parse().ok()?;
        let ssh_port = read.ssh_port.map(NonZeroU16::get);
        Some((read.host.0, ssh_port, read.daemon_port.get()))
    }

    // The cases are Paseo's own, with this app's usual port.
    #[test]
    fn it_says_the_machine_and_the_ports() {
        for (text, host, ssh_port, daemon_port) in [
            (
                "ssh://deploy@example.com:2222",
                "deploy@example.com",
                Some(2222),
                6869,
            ),
            ("ssh://build-box?daemonPort=7777", "build-box", None, 7777),
            (
                "ssh://deploy@[2001:db8::1]:2222",
                "deploy@2001:db8::1",
                Some(2222),
                6869,
            ),
            (
                " ssh://first.last%2Bci@box/ ",
                "first.last+ci@box",
                None,
                6869,
            ),
        ] {
            assert_eq!(
                told(text),
                Some((host.into(), ssh_port, daemon_port)),
                "{text}"
            );
        }
    }

    #[test]
    fn what_could_mislead_ssh_is_refused() {
        for text in [
            "box",
            "http://build-box",
            "ssh://build-box/path",
            "ssh://build-box#more",
            "ssh://build-box?unknown=true",
            "ssh://build-box?daemonPort=0",
            "ssh://build-box?daemonPort=1&daemonPort=2",
            "ssh://build-box:0",
            "ssh://user:secret@build-box",
            "ssh://-oProxyCommand=bad",
            "ssh://-oProxyCommand=bad@box",
            "ssh://two%20words@box",
        ] {
            assert_eq!(text.parse::<RemoteSsh>(), Err(NotSsh::Invalid), "{text}");
        }
        assert_eq!(" ".parse::<RemoteSsh>(), Err(NotSsh::Empty));
    }
}
