//! Which proxies may say how a client reached them.

use std::net::IpAddr;

use anyhow::{Context, bail};
use serde_json::Value;

use super::{is_off, is_on};

/// Names for several ranges at once.
const NAMED: [(&str, &[&str]); 3] = [
    ("loopback", &["127.0.0.1/8", "::1/128"]),
    ("linklocal", &["169.254.0.0/16", "fe80::/10"]),
    (
        "uniquelocal",
        &["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "fc00::/7"],
    ),
];

/// The proxies whose `X-Forwarded-*` headers count.
#[derive(Debug, PartialEq, Eq)]
pub enum Proxies {
    All,
    These(Vec<Range>),
}

/// All addresses that begin with the same bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    start: IpAddr,
    bits: u32,
}

impl Proxies {
    /// `variable` wins over what `config.json` says. Without both, programs on this machine count.
    pub(super) fn read(variable: Option<&str>, saved: Option<&Value>) -> anyhow::Result<Self> {
        let text = variable.map(str::trim).filter(|text| !text.is_empty());
        match (text, saved) {
            (Some(text), _) if is_on(text) => Ok(Self::All),
            (Some(text), _) if is_off(text) => Ok(Self::These(Vec::new())),
            (Some(text), _) => {
                let names = text.split(',').map(str::trim);
                Self::of(names.filter(|name| !name.is_empty()))
            }
            (None, None) => Self::of(["loopback"]),
            (None, Some(Value::Bool(true))) => Ok(Self::All),
            (None, Some(Value::Array(names))) => {
                let names: Option<Vec<_>> = names.iter().map(Value::as_str).collect();
                Self::of(names.context("every trusted proxy must be text")?)
            }
            (None, Some(_)) => bail!("trusted proxies must be `true` or a list"),
        }
    }

    fn of<'a>(names: impl IntoIterator<Item = &'a str>) -> anyhow::Result<Self> {
        let mut ranges = Vec::new();
        for name in names {
            match NAMED.iter().find(|(known, _)| *known == name) {
                Some((_, several)) => {
                    for one in *several {
                        ranges.push(Range::read(one)?);
                    }
                }
                None => ranges.push(Range::read(name)?),
            }
        }
        Ok(Self::These(ranges))
    }

    /// `None` is a client that did not come over a network.
    pub fn trust(&self, address: Option<IpAddr>) -> bool {
        match self {
            Self::All => true,
            Self::These(ranges) => address.is_some_and(|address| {
                let address = address.to_canonical();
                ranges.iter().any(|range| range.has(address))
            }),
        }
    }
}

impl Range {
    /// Reads `10.0.0.1`, `10.0.0.0/8` or `10.0.0.0/255.0.0.0`.
    fn read(text: &str) -> anyhow::Result<Self> {
        let wrong = || format!("not an address of a proxy: {text}");
        let (start, bits) = match text.rsplit_once('/') {
            Some((start, bits)) => (start, Some(bits)),
            None => (text, None),
        };
        let mut start: IpAddr = start.parse().with_context(wrong)?;
        if bits.is_none() {
            start = start.to_canonical();
        }
        let most = if start.is_ipv4() { 32 } else { 128 };
        let bits = match bits {
            None => most,
            Some(bits) => match (bits.parse(), bits.parse()) {
                (Ok(count), _) => count,
                (_, Ok(IpAddr::V4(mask))) if start.is_ipv4() => {
                    let mask = u32::from(mask);
                    let ones = mask.leading_ones();
                    // The ones must all come first.
                    if ones == mask.count_ones() { ones } else { 0 }
                }
                _ => 0,
            },
        };
        if bits == 0 || bits > most {
            bail!(wrong());
        }
        Ok(Self { start, bits })
    }

    fn has(self, address: IpAddr) -> bool {
        let differ = match (self.start, address) {
            (IpAddr::V4(start), IpAddr::V4(address)) => {
                (u32::from(start) ^ u32::from(address)).leading_zeros()
            }
            (IpAddr::V6(start), IpAddr::V6(address)) => {
                (u128::from(start) ^ u128::from(address)).leading_zeros()
            }
            _ => return false,
        };
        differ >= self.bits
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn trusts(proxies: &Proxies, address: &str) -> bool {
        proxies.trust(Some(address.parse().unwrap()))
    }

    #[test]
    fn this_machine_is_trusted_unless_the_user_says_otherwise() {
        let usual = Proxies::read(None, None).unwrap();
        for address in ["127.0.0.1", "127.9.9.9", "::1", "::ffff:127.0.0.1"] {
            assert!(trusts(&usual, address), "{address}");
        }
        for address in ["10.0.0.1", "::2", "128.0.0.1"] {
            assert!(!trusts(&usual, address), "{address}");
        }
        assert!(!usual.trust(None));

        let none = Proxies::read(Some("off"), Some(&json!(true))).unwrap();
        assert!(!trusts(&none, "127.0.0.1"));
        assert_eq!(Proxies::read(Some("yes"), None).unwrap(), Proxies::All);
        let saved = Proxies::read(Some(" "), Some(&json!(true))).unwrap();
        assert!(saved.trust(None));
    }

    #[test]
    fn ranges_can_be_written_in_several_ways() {
        let saved = json!([
            "10.0.0.0/8",
            "192.168.1.0/255.255.255.0",
            "fd00::/8",
            "1.2.3.4"
        ]);
        let proxies = Proxies::read(None, Some(&saved)).unwrap();
        for address in ["10.200.0.1", "192.168.1.77", "fd12::1", "1.2.3.4"] {
            assert!(trusts(&proxies, address), "{address}");
        }
        for address in ["11.0.0.1", "192.168.2.1", "fe00::1", "1.2.3.5"] {
            assert!(!trusts(&proxies, address), "{address}");
        }
        let several = Proxies::read(Some("uniquelocal, linklocal"), None).unwrap();
        assert!(trusts(&several, "172.31.0.1"));
        assert!(trusts(&several, "169.254.0.1"));
    }

    #[test]
    fn what_is_no_address_is_refused() {
        for text in [
            "proxy.example",
            "10.0.0.0/33",
            "10.0.0.0/0",
            "::1/a",
            "10.0.0.0/255.0.255.0",
        ] {
            assert!(Proxies::read(Some(text), None).is_err(), "{text}");
        }
        for saved in [json!(false), json!([1]), json!("loopback")] {
            assert!(Proxies::read(None, Some(&saved)).is_err(), "{saved}");
        }
    }
}
