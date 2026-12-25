//! What a pressed key is called, such as `a` or `<C-a>`.

use std::collections::HashMap;

/// A key as a browser reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyPress {
    /// A letter, or a name such as `ArrowLeft`.
    pub key: String,
    /// Where it is on an American keyboard, such as `KeyA`.
    pub code: String,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
    pub shift: bool,
}

impl KeyPress {
    pub fn new(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            ..Self::default()
        }
    }

    /// Whether it is one letter, as far as the original can tell.
    pub fn letter(&self) -> Option<char> {
        only_letter(&self.key)
    }
}

/// The letter, if there is one only and it takes one unit.
pub fn only_letter(text: &str) -> Option<char> {
    let mut letters = text.chars();
    let first = letters.next()?;
    (letters.next().is_none() && first.len_utf16() == 1).then_some(first)
}

const NAMES: [(&str, &str); 11] = [
    ("Return", "CR"),
    ("Backspace", "BS"),
    ("Delete", "Del"),
    ("Escape", "Esc"),
    ("Insert", "Ins"),
    ("ArrowLeft", "Left"),
    ("ArrowRight", "Right"),
    ("ArrowUp", "Up"),
    ("ArrowDown", "Down"),
    ("Enter", "CR"),
    (" ", "Space"),
];

const IGNORED: [&str; 8] = [
    "Shift",
    "Alt",
    "Command",
    "Control",
    "CapsLock",
    "AltGraph",
    "Dead",
    "Unidentified",
];

/// The key of the browser that a name in angle brackets stands for.
pub fn browser_key(name: &str) -> Option<&'static str> {
    let same = [
        "End",
        "Home",
        "Return",
        "Backspace",
        "Delete",
        "Escape",
        "Insert",
        "Enter",
    ];
    let short = NAMES
        .iter()
        .rev()
        .find(|(_, short)| short.eq_ignore_ascii_case(name));
    let long = NAMES.iter().find(|(key, _)| key.eq_ignore_ascii_case(name));
    let same = same.into_iter().find(|key| key.eq_ignore_ascii_case(name));
    short.or(long).map(|(key, _)| *key).or(same)
}

/// Keys of another keyboard that mean what other ones mean.
#[derive(Debug, Default)]
pub struct Langmap {
    pub text: String,
    keys: HashMap<char, char>,
    /// Keys that somebody mapped keep their own meaning.
    used: HashMap<String, usize>,
}

impl Langmap {
    pub fn set(&mut self, text: &str) {
        if self.text == text {
            return;
        }
        self.text = text.to_owned();
        self.keys.clear();
        for part in parts(text, ',') {
            let halves = parts(&part, ';');
            if let [from, to] = &halves[..] {
                let (from, to) = (unescaped(from), unescaped(to));
                if from.len() == to.len() {
                    self.keys.extend(from.into_iter().zip(to));
                }
            } else if halves.len() == 1 {
                let pairs = unescaped(&part);
                if pairs.len().is_multiple_of(2) {
                    self.keys
                        .extend(pairs.chunks(2).map(|pair| (pair[0], pair[1])));
                }
            }
        }
    }

    pub fn use_key(&mut self, key: &str) {
        *self.used.entry(key.to_owned()).or_default() += 1;
    }

    pub fn free_key(&mut self, key: &str) {
        if let Some(count) = self.used.get_mut(key) {
            *count = count.saturating_sub(1);
        }
    }

    fn is_used(&self, key: &str) -> bool {
        self.used.get(key).is_some_and(|count| *count > 0)
    }
}

/// Cuts at every separator that has something before it and is not escaped.
fn parts(text: &str, separator: char) -> Vec<String> {
    let (mut all, mut part) = (Vec::new(), String::new());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter == separator && !part.is_empty() {
            all.push(std::mem::take(&mut part));
            continue;
        }
        part.push(letter);
        if letter == '\\' {
            part.extend(letters.next());
        }
    }
    if !part.is_empty() {
        all.push(part);
    }
    all
}

fn unescaped(text: &str) -> Vec<char> {
    let mut all = Vec::new();
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        all.push(if letter == '\\' {
            letters.next().unwrap_or(letter)
        } else {
            letter
        });
    }
    all
}

/// What the key is called. A langmap is not asked if the next letter is meant as it is.
pub fn name(press: &KeyPress, langmap: Option<&Langmap>, is_mac: bool) -> Option<String> {
    if press.key.is_empty() || IGNORED.contains(&press.key.as_str()) {
        return None;
    }
    let mut key = press.key.clone();
    if only_letter(&key).is_none() && key.starts_with('n') {
        key = key.replacen("Numpad", "", 1);
    }
    if let Some((_, name)) = NAMES.iter().find(|(long, _)| *long == key) {
        key = (*name).to_owned();
    }
    let mut held = String::new();
    for (is_held, name) in [(press.ctrl, "C-"), (press.alt, "A-"), (press.meta, "M-")] {
        if is_held {
            held += name;
        }
    }
    let is_letter = only_letter(&key).is_some();
    // On a Mac many letters are typed with the option key.
    if is_mac && held == "A-" && is_letter {
        held.clear();
    }
    if press.shift && (!held.is_empty() || !is_letter) {
        held += "S-";
    }
    if let (Some(langmap), Some(letter)) = (langmap, only_letter(&key)) {
        if let Some(meant) = langmap.keys.get(&letter) {
            key = meant.to_string();
        } else if letter as u32 > 128 && !langmap.is_used(&key) {
            let mut code = press.code.chars().last();
            if !press.shift {
                code = code.map(|code| code.to_ascii_lowercase());
            }
            if let Some(code) = code {
                key = code.to_string();
                if held.is_empty() && press.alt {
                    held += "A-";
                }
            }
        }
    }
    let name = held + &key;
    Some(if only_letter(&name).is_some() {
        name
    } else {
        format!("<{name}>")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_names() {
        let press = |key: &str, ctrl, shift| KeyPress {
            ctrl,
            shift,
            ..KeyPress::new(key)
        };
        let named = |press: KeyPress| name(&press, None, false).unwrap_or_default();
        assert_eq!(named(press("a", false, false)), "a");
        assert_eq!(named(press("A", false, true)), "A");
        assert_eq!(named(press("a", true, false)), "<C-a>");
        assert_eq!(named(press("ArrowUp", true, true)), "<C-S-Up>");
        assert_eq!(named(press(" ", false, false)), "<Space>");
        assert_eq!(named(press("Shift", false, true)), "");
    }

    #[test]
    fn a_langmap_changes_letters() {
        let mut langmap = Langmap::default();
        langmap.set("ab,cde;fgh,\\,x");
        let named = |key| name(&KeyPress::new(key), Some(&langmap), false);
        let all = ["a", "c", "e", ",", "z"].map(|key| named(key).unwrap_or_default());
        assert_eq!(all, ["b", "f", "h", "x", "z"]);
    }

    #[test]
    fn names_stand_for_keys() {
        let all = ["cr", "bs", "space", "left", "end", "f1"].map(browser_key);
        let known = ["Enter", "Backspace", " ", "ArrowLeft", "End"];
        assert_eq!(all[..5], known.map(Some));
        assert_eq!(all[5], None);
    }
}
