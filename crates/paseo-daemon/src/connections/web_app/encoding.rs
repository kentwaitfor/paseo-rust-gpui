//! Which packed form of a file a browser takes. Follows the `Accept-Encoding` header the way
//! Paseo's web framework does.

/// How a file is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Brotli,
    Gzip,
    /// Not packed at all.
    Plain,
}

impl Encoding {
    /// The daemon's own order of preference.
    const ALL: [Self; 3] = [Self::Brotli, Self::Gzip, Self::Plain];

    pub fn name(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Gzip => "gzip",
            Self::Plain => "identity",
        }
    }

    /// What the name of a file packed like this ends with.
    pub fn ending(self) -> &'static str {
        match self {
            Self::Brotli => ".br",
            Self::Gzip => ".gz",
            Self::Plain => "",
        }
    }

    /// The forms that a client takes, the best one first.
    pub fn accepted(header: &str) -> Vec<Self> {
        let offers = offers(header);
        // Browsers list gzip first without meaning it, so only weights change the daemon's order.
        if !header.contains(';') {
            let named = |encoding: &Self| {
                let fits = |offer: &Offer| offer.names(*encoding) || offer.name == "*";
                offers.iter().any(fits)
            };
            return Self::ALL.into_iter().filter(named).collect();
        }
        let mut accepted: Vec<_> = Self::ALL
            .into_iter()
            .filter_map(|encoding| Some((encoding, best(&offers, encoding)?)))
            .filter(|(_, offer)| offer.weight > 0.0)
            .collect();
        accepted.sort_by(|(a, one), (b, other)| {
            let by_weight = other.weight.total_cmp(&one.weight);
            let by_name = other.names(*b).cmp(&one.names(*a));
            by_weight.then(by_name).then(one.place.cmp(&other.place))
        });
        accepted.into_iter().map(|(encoding, _)| encoding).collect()
    }
}

/// One entry of the header.
struct Offer {
    name: String,
    weight: f64,
    place: usize,
}

impl Offer {
    fn names(&self, encoding: Encoding) -> bool {
        self.name == encoding.name()
    }
}

/// The entry that counts for an encoding: its own one before `*`, then the one with more weight.
fn best(offers: &[Offer], encoding: Encoding) -> Option<&Offer> {
    let fit = |offer: &&Offer| offer.names(encoding) || offer.name == "*";
    offers.iter().filter(fit).max_by(|one, other| {
        let by_name = one.names(encoding).cmp(&other.names(encoding));
        let by_weight = one.weight.total_cmp(&other.weight);
        by_name.then(by_weight).then(one.place.cmp(&other.place))
    })
}

fn offers(header: &str) -> Vec<Offer> {
    let mut offers: Vec<_> = header
        .split(',')
        .enumerate()
        .filter_map(|(place, text)| {
            let (name, rest) = text.split_once(';').unwrap_or((text, ""));
            let name = name.trim();
            if name.is_empty() || name.contains(char::is_whitespace) {
                return None;
            }
            Some(Offer {
                name: name.to_lowercase(),
                weight: weight(rest),
                place,
            })
        })
        .collect();
    // A client that says nothing about unpacked files takes them last.
    if !offers
        .iter()
        .any(|offer| offer.names(Encoding::Plain) || offer.name == "*")
    {
        let weights = offers.iter().map(|offer| offer.weight);
        offers.push(Offer {
            name: Encoding::Plain.name().into(),
            weight: weights.filter(|&weight| weight > 0.0).fold(1.0, f64::min),
            place: header.split(',').count(),
        });
    }
    offers
}

/// The number behind `q=`. 1 if there is none.
fn weight(parameters: &str) -> f64 {
    let mut parameters = parameters.split(';').filter_map(|one| one.split_once('='));
    let Some((_, value)) = parameters.find(|(name, _)| name.trim().eq_ignore_ascii_case("q"))
    else {
        return 1.0;
    };
    let value = value.trim();
    let end = value.find(|c: char| !c.is_ascii_digit() && c != '.');
    value[..end.unwrap_or(value.len())].parse().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::Encoding::{Brotli, Gzip, Plain};
    use super::*;

    #[test]
    fn without_weights_the_daemon_chooses_the_smallest() {
        let all = [
            ("gzip, deflate, br, zstd", vec![Brotli, Gzip, Plain]),
            ("GZIP", vec![Gzip, Plain]),
            ("*", vec![Brotli, Gzip, Plain]),
            ("deflate", vec![Plain]),
            ("identity", vec![Plain]),
        ];
        for (header, wanted) in all {
            assert_eq!(Encoding::accepted(header), wanted, "{header}");
        }
    }

    #[test]
    fn weights_change_the_order_and_can_refuse() {
        let all = [
            ("gzip;q=1, br;q=0.5", vec![Gzip, Brotli, Plain]),
            ("gzip; Q=0.2, br;q=0.5", vec![Brotli, Gzip, Plain]),
            ("br;q=0, gzip", vec![Gzip, Plain]),
            ("br;q=0, *;q=0.3", vec![Gzip, Plain]),
            ("gzip;q=0.5, *;q=0", vec![Gzip]),
            ("identity;q=0, br;q=0, gzip;q=0", vec![]),
            ("*;q=0", vec![]),
            ("gzip;q=0.5, identity;q=1", vec![Plain, Gzip]),
        ];
        for (header, wanted) in all {
            assert_eq!(Encoding::accepted(header), wanted, "{header}");
        }
    }
}
