/// How the message of a stash begins if Paseo made it.
const MARK: &str = "paseo-auto-stash:";

/// Changes that were put aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    /// Its place in the list. It changes when another stash comes or goes.
    pub index: i64,
    pub message: String,
    pub made_by: Maker,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Maker {
    Paseo { branch: Option<String> },
    Other,
}

impl Stash {
    /// What to ask `git stash list` for.
    pub const FORMAT: &str = "--format=%gd%x00%s";

    /// The message for changes of a branch.
    pub fn message(branch: Option<&str>) -> String {
        let branch = branch.map(str::trim).filter(|branch| !branch.is_empty());
        format!("{MARK} {}", branch.unwrap_or("unnamed"))
    }

    pub fn read(printed: &str) -> Vec<Self> {
        let lines = printed.trim().lines();
        let stashes = lines.filter_map(|line| {
            let (place, message) = line.split_once('\0')?;
            let (_, index) = place.split_once('{')?;
            let made_by = match message.split_once(MARK) {
                Some((_, branch)) => Maker::Paseo {
                    branch: Some(branch.trim().to_owned()).filter(|branch| !branch.is_empty()),
                },
                None => Maker::Other,
            };
            Some(Self {
                index: index.split_once('}')?.0.parse().ok()?,
                message: message.to_owned(),
                made_by,
            })
        });
        stashes.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_who_made_a_stash() {
        let message = Stash::message(Some(" side "));
        assert_eq!(message, "paseo-auto-stash: side");
        assert_eq!(Stash::message(Some(" ")), "paseo-auto-stash: unnamed");
        let printed = format!("stash@{{0}}\0On main: {message}\nstash@{{12}}\0WIP on main\nodd\n");
        let found = Stash::read(&printed);
        let branch = Some("side".into());
        assert_eq!(found[0].made_by, Maker::Paseo { branch });
        assert_eq!((found[1].index, &found[1].made_by), (12, &Maker::Other));
        assert_eq!(found.len(), 2);
    }
}
