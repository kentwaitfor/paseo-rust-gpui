//! The diagrams that were drawn last, so that they are there at once when they are seen again.

use std::collections::VecDeque;

use super::preview::{Drawn, Scheme};

const MOST: usize = 50;

#[derive(Debug)]
pub struct Recent<P>(VecDeque<Drawn<P>>);

impl<P> Default for Recent<P> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<P: Clone> Recent<P> {
    pub fn get(&self, source: &str, scheme: Scheme) -> Option<Drawn<P>> {
        let mut drawn = self.0.iter();
        drawn
            .find(|drawn| drawn.scheme == scheme && drawn.source == source)
            .cloned()
    }

    /// The oldest one goes if there are too many.
    pub fn add(&mut self, drawn: Drawn<P>) {
        let is_same =
            |known: &&mut Drawn<P>| known.scheme == drawn.scheme && known.source == drawn.source;
        if let Some(known) = self.0.iter_mut().find(is_same) {
            *known = drawn;
            return;
        }
        if self.0.len() == MOST {
            self.0.pop_front();
        }
        self.0.push_back(drawn);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(source: usize, scheme: Scheme, picture: u8) -> Drawn<u8> {
        Drawn {
            source: source.to_string(),
            scheme,
            picture,
        }
    }

    #[test]
    fn the_oldest_is_forgotten_first() {
        let mut recent = Recent::default();
        for source in 0..=MOST {
            recent.add(drawn(source, Scheme::Dark, 1));
        }
        assert_eq!(recent.get("0", Scheme::Dark), None);
        assert!(recent.get("1", Scheme::Dark).is_some());
    }

    #[test]
    fn each_scheme_has_its_own_and_only_the_newest() {
        let mut recent = Recent::default();
        recent.add(drawn(1, Scheme::Dark, 1));
        recent.add(drawn(1, Scheme::Dark, 2));
        assert_eq!(recent.get("1", Scheme::Light), None);
        assert_eq!(recent.get("1", Scheme::Dark).unwrap().picture, 2);
    }
}
