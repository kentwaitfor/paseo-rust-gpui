//! The hosts on which the user signed in with `tea`.

use std::net::Ipv6Addr;

use paseo_core::remotes::plain_host;
use serde::Deserialize;
use url::Url;

use crate::adapters::host_program::not_null;

#[derive(Deserialize)]
struct Login {
    #[serde(default, deserialize_with = "not_null")]
    name: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    url: Option<String>,
    #[serde(default, deserialize_with = "not_null")]
    ssh_host: Option<String>,
}

/// The name of the login for a host in what `tea login list` printed.
pub fn login_for(printed: &str, host: &str) -> Option<String> {
    let logins: Vec<Login> = serde_json::from_str(printed).ok()?;
    let host = comparable(host);
    let is_there = |login: &Login| {
        let url = login.url.as_deref().and_then(|url| Url::parse(url).ok());
        let of_url = url.as_ref().and_then(Url::host_str);
        let known = [login.ssh_host.as_deref(), login.name.as_deref(), of_url];
        let mut known = known.into_iter().flatten().filter(|one| !one.is_empty());
        known.any(|one| comparable(one) == host)
    };
    logins.into_iter().find(is_there)?.name
}

/// The name of the login for exactly this address of Gitea.
pub fn login_at(printed: &str, base: &str) -> Option<String> {
    let logins: Vec<Login> = serde_json::from_str(printed).ok()?;
    let is_there = |login: &Login| {
        let url = login.url.as_deref().and_then(|url| Url::parse(url).ok());
        let has_name = login.name.as_ref().is_some_and(|name| !name.is_empty());
        has_name
            && url.is_some_and(|url| {
                let path = url.path().trim_end_matches('/');
                format!("{}{path}", url.origin().ascii_serialization()) == base
            })
    };
    logins.into_iter().find(is_there)?.name
}

/// The same address has many forms in IPv6, with brackets or without.
fn comparable(host: &str) -> String {
    let host = plain_host(host);
    let within = host.strip_prefix('[').and_then(|rest| rest.split_once(']'));
    let host = within.map_or(&*host, |(address, _)| address);
    match host.parse::<Ipv6Addr>() {
        Ok(address) => address.to_string(),
        Err(_) => host.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_is_found_by_any_of_its_names() {
        let printed = r#"[
            {"name": "one", "url": "https://git.example.com:3000/below", "ssh_host": ""},
            {"name": "two", "url": "no address", "ssh_host": "SSH.example.com."},
            {"name": "[::1]:2222", "user": "ann"},
            {"url": "https://unnamed.example.com"}
        ]"#;
        let found = |host| login_for(printed, host);
        assert_eq!(found("git.example.com").as_deref(), Some("one"));
        assert_eq!(found("ssh.example.com").as_deref(), Some("two"));
        assert_eq!(found("two").as_deref(), Some("two"));
        assert_eq!(found("0:0:0:0:0:0:0:1").as_deref(), Some("[::1]:2222"));
        assert_eq!(found("unnamed.example.com"), None);
        assert_eq!(found("example.com"), None);
        assert_eq!(login_for(r#"[{"name": "a"}, {"name": null}]"#, "a"), None);
        assert_eq!(login_for("No logins", "a"), None);
    }
}
