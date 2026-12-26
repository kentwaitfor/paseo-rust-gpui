//! Keys, as they are pressed and as they are written down.

use std::fmt;

/// The keys that a shortcut can have.
#[derive(Debug, PartialEq, Eq)]
struct Key {
    /// How it is written down.
    name: &'static str,
    /// How a browser calls its place on an American keyboard.
    place: &'static str,
    /// What it writes, or how a browser calls it. Without this, only the place counts.
    letter: Option<&'static str>,
    /// What it writes with Shift.
    shifted: Option<&'static str>,
    /// The place counts as well.
    has_place: bool,
}

const fn named(name: &'static str) -> Key {
    Key {
        name,
        place: name,
        letter: None,
        shifted: None,
        has_place: false,
    }
}

const fn letter(name: &'static str, place: &'static str, letter: &'static str) -> Key {
    Key {
        letter: Some(letter),
        place,
        ..named(name)
    }
}

const fn sign(sign: &'static str, place: &'static str, shifted: &'static str) -> Key {
    Key {
        shifted: Some(shifted),
        ..letter(sign, place, sign)
    }
}

/// Any number from 1 to 9.
const ANY_DIGIT: &str = "Digit";

/// The first with a place is how that place is written down.
static KEYS: [Key; 76] = [
    letter("A", "KeyA", "a"),
    letter("B", "KeyB", "b"),
    letter("C", "KeyC", "c"),
    letter("D", "KeyD", "d"),
    letter("E", "KeyE", "e"),
    letter("F", "KeyF", "f"),
    letter("G", "KeyG", "g"),
    letter("H", "KeyH", "h"),
    letter("I", "KeyI", "i"),
    letter("J", "KeyJ", "j"),
    letter("K", "KeyK", "k"),
    letter("L", "KeyL", "l"),
    letter("M", "KeyM", "m"),
    letter("N", "KeyN", "n"),
    letter("O", "KeyO", "o"),
    letter("P", "KeyP", "p"),
    letter("Q", "KeyQ", "q"),
    letter("R", "KeyR", "r"),
    letter("S", "KeyS", "s"),
    letter("T", "KeyT", "t"),
    letter("U", "KeyU", "u"),
    letter("V", "KeyV", "v"),
    letter("W", "KeyW", "w"),
    letter("X", "KeyX", "x"),
    letter("Y", "KeyY", "y"),
    letter("Z", "KeyZ", "z"),
    sign("0", "Digit0", ")"),
    sign("1", "Digit1", "!"),
    sign("2", "Digit2", "@"),
    sign("3", "Digit3", "#"),
    sign("4", "Digit4", "$"),
    sign("5", "Digit5", "%"),
    sign("6", "Digit6", "^"),
    sign("7", "Digit7", "&"),
    sign("8", "Digit8", "*"),
    sign("9", "Digit9", "("),
    named(ANY_DIGIT),
    sign("-", "Minus", "_"),
    sign("=", "Equal", "+"),
    sign("\\", "Backslash", "|"),
    sign("[", "BracketLeft", "{"),
    sign("]", "BracketRight", "}"),
    sign(";", "Semicolon", ":"),
    sign("'", "Quote", "\""),
    sign(",", "Comma", "<"),
    sign(".", "Period", ">"),
    sign("`", "Backquote", "~"),
    sign("/", "Slash", "?"),
    letter("?", "Slash", "?"),
    Key {
        has_place: true,
        ..letter("Space", "Space", " ")
    },
    Key {
        has_place: true,
        ..letter("Enter", "Enter", "Enter")
    },
    named("Backspace"),
    named("Escape"),
    named("ArrowLeft"),
    named("ArrowRight"),
    named("ArrowUp"),
    named("ArrowDown"),
    named("Tab"),
    named("Delete"),
    named("Home"),
    named("End"),
    named("PageUp"),
    named("PageDown"),
    named("Insert"),
    named("F1"),
    named("F2"),
    named("F3"),
    named("F4"),
    named("F5"),
    named("F6"),
    named("F7"),
    named("F8"),
    named("F9"),
    named("F10"),
    named("F11"),
    named("F12"),
];

/// A key that is pressed, with the names of a browser.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Press {
    /// What it writes, or its name, such as `ArrowLeft`.
    pub key: String,
    /// Its place on an American keyboard, such as `KeyA`. Empty if nobody knows.
    pub place: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Command, or the key with the Windows sign.
    pub meta: bool,
    /// It is held, and comes again.
    pub repeats: bool,
}

/// A number from 1 to 9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digit(u8);

impl Digit {
    pub const fn get(self) -> usize {
        self.0 as usize
    }

    fn read(text: &str) -> Option<Self> {
        match text.as_bytes() {
            [digit @ b'1'..=b'9'] => Some(Self(digit - b'0')),
            _ => None,
        }
    }
}

impl Press {
    pub fn digit(&self) -> Option<Digit> {
        let place = &self.place;
        let on_pad = || place.strip_prefix("Numpad");
        Digit::read(match place.strip_prefix(ANY_DIGIT).or_else(on_pad) {
            Some(digit) => digit,
            None => &self.key,
        })
    }

    /// How a person's choice of keys is written down. `None` if no shortcut can have the key.
    pub fn written(&self) -> Option<String> {
        let letter = self.key.to_lowercase();
        let is_letter = |key: &&Key| {
            let is_shifted = self.shift && key.shifted == Some(&*self.key);
            key.letter.is_some_and(|known| known.len() == 1)
                && (key.letter == Some(&*letter) || is_shifted)
        };
        let is_place = |key: &&Key| key.place == self.place && !self.place.is_empty();
        let key = KEYS.iter().find(is_letter);
        let key = key.or_else(|| KEYS.iter().find(is_place))?;
        let held = self.held();
        Some(match held.is_empty() {
            true => key.name.to_owned(),
            false => format!("{held}+{}", key.name),
        })
    }

    /// The modifiers that are held.
    pub fn held(&self) -> String {
        let modifiers = [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
            (self.meta, "Cmd"),
        ];
        let held = modifiers.into_iter().filter(|(is_held, _)| *is_held);
        held.map(|(_, name)| name).collect::<Vec<_>>().join("+")
    }
}

/// What is written down is no shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable(pub String);

impl fmt::Display for Unreadable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "\"{}\" is no shortcut", self.0)
    }
}

impl std::error::Error for Unreadable {}

/// A key with the modifiers that are held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Combo {
    key: &'static Key,
    /// Command on a Mac, and Control elsewhere.
    is_main: bool,
    meta: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

/// A modifier that is held for as long as something goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modifier {
    Alt,
    /// Command, or the key with the Windows sign.
    Meta,
    Control,
}

impl Modifier {
    /// As people read it.
    pub fn shown(self, is_mac: bool) -> &'static str {
        let part = match self {
            Self::Alt => Part::Alt,
            // Also where there is no Command key.
            Self::Meta => Part::Main,
            Self::Control => Part::Ctrl,
        };
        part.sign(is_mac)
    }
}

/// A key without modifiers, as people read it.
pub fn shown_key(key: &str) -> &str {
    Part::Key(key).sign(false)
}

impl Combo {
    fn read(text: &str) -> Option<Self> {
        let mut key = None;
        let mut combo = Self {
            key: &KEYS[0],
            is_main: false,
            meta: false,
            ctrl: false,
            alt: false,
            shift: false,
        };
        for part in text.split('+') {
            match part {
                "" => return None,
                "Cmd" => combo.meta = true,
                "Ctrl" => combo.ctrl = true,
                "Alt" => combo.alt = true,
                "Shift" => combo.shift = true,
                "Mod" => combo.is_main = true,
                _ if key.is_some() => return None,
                _ => key = Some(part),
            }
        }
        combo.key = KEYS.iter().find(|known| Some(known.name) == key)?;
        Some(combo)
    }

    pub fn is_any_digit(&self) -> bool {
        self.key.name == ANY_DIGIT
    }

    /// Whether it writes something in a text.
    pub fn writes(&self) -> bool {
        let is_letter = self.key.letter.is_some_and(|letter| letter.len() == 1);
        !self.has_modifier() && (self.is_any_digit() || is_letter)
    }

    /// Whether it needs more than Shift.
    pub const fn has_modifier(&self) -> bool {
        self.is_main || self.meta || self.ctrl || self.alt
    }

    /// Whether browsers on a Mac go a page back or forward with it.
    fn goes_through_pages(&self, is_mac: bool) -> bool {
        let is_alone = self.main_keys(true) == (true, false) && !self.alt && !self.shift;
        is_mac && is_alone && matches!(self.key.place, "BracketLeft" | "BracketRight")
    }

    /// Whether it may leave a web page that has no use for it. What one can write with stays there.
    pub fn leaves_page(&self, is_mac: bool) -> bool {
        self.has_modifier() && !self.goes_through_pages(is_mac)
    }

    /// Command and Control, as they are pressed.
    const fn main_keys(&self, is_mac: bool) -> (bool, bool) {
        (
            self.meta || self.is_main && is_mac,
            self.ctrl || self.is_main && !is_mac,
        )
    }

    pub fn is_pressed(&self, press: &Press, is_mac: bool) -> bool {
        self.main_keys(is_mac) == (press.meta, press.ctrl)
            && (self.alt, self.shift) == (press.alt, press.shift)
            && match self.is_any_digit() {
                true => press.digit().is_some(),
                false => self.has_key(press),
            }
    }

    fn has_key(&self, press: &Press) -> bool {
        let key = self.key;
        let is_there = press.place == key.place;
        let Some(letter) = key.letter else {
            return is_there;
        };
        let pressed = press.key.to_lowercase();
        if pressed == letter || self.shift && key.shifted == Some(&*pressed) {
            return true;
        }
        let is_latin = |text: &str| matches!(text.as_bytes(), [b'a'..=b'z']);
        let mut letters = press.key.chars();
        let is_one_letter =
            letters.next().is_some_and(char::is_alphabetic) && letters.next().is_none();
        if is_latin(letter) && is_one_letter && !is_latin(&pressed) {
            // Such as on a Russian keyboard.
            return is_there;
        }
        // A Mac writes something else while Option is held.
        (self.alt || key.has_place) && is_there
    }

    /// Whether there may be a key that is both.
    fn meets(&self, other: &Self, is_mac: bool) -> bool {
        let held = |combo: &Self| (combo.main_keys(is_mac), combo.alt, combo.shift);
        if held(self) != held(other) {
            return false;
        }
        let is_digit = |combo: &Self| Digit::read(combo.key.name).is_some();
        if self.is_any_digit() && (other.is_any_digit() || is_digit(other))
            || other.is_any_digit() && is_digit(self)
        {
            return true;
        }
        let by_place =
            |combo: &Self| combo.key.letter.is_none() || combo.alt || combo.key.has_place;
        let letters = |combo: &Self| {
            let shifted = combo.key.shifted.filter(|_| combo.shift);
            [combo.key.letter, shifted]
        };
        let is_same_letter = || {
            let others = letters(other);
            let mut own = letters(self).into_iter().flatten();
            own.any(|letter| others.contains(&Some(letter)))
        };
        self.key.place == other.key.place && (by_place(self) || by_place(other) || is_same_letter())
    }

    /// The only modifier, if there is one alone.
    fn only_modifier(&self, is_mac: bool) -> Option<Modifier> {
        let held = [self.is_main, self.meta, self.ctrl, self.alt, self.shift];
        if held.into_iter().filter(|is_held| *is_held).count() != 1 || self.shift {
            return None;
        }
        Some(match self.main_keys(is_mac) {
            (true, _) => Modifier::Meta,
            (_, true) => Modifier::Control,
            _ => Modifier::Alt,
        })
    }

    fn first_modifier(&self, is_mac: bool) -> Option<Modifier> {
        match self.main_keys(is_mac) {
            (_, true) => Some(Modifier::Control),
            _ if self.alt => Some(Modifier::Alt),
            (true, _) => Some(Modifier::Meta),
            _ => None,
        }
    }
}

/// One or more keys after each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
    text: String,
    combos: Vec<Combo>,
}

impl Keys {
    pub fn read(text: &str) -> Result<Self, Unreadable> {
        let combos = text.split(' ').map(Combo::read).collect::<Option<_>>();
        let combos = combos.ok_or_else(|| Unreadable(text.to_owned()))?;
        Ok(Self {
            text: text.to_owned(),
            combos,
        })
    }

    /// As it is kept.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub(crate) fn combos(&self) -> &[Combo] {
        &self.combos
    }

    /// Whether these ask for any number from 1 to 9.
    pub(crate) fn has_any_digit(&self) -> bool {
        self.combos.iter().any(Combo::is_any_digit)
    }

    pub(crate) fn meets(&self, other: &Self, is_mac: bool) -> Option<Meeting> {
        let mut both = self.combos.iter().zip(&other.combos);
        both.all(|(one, other)| one.meets(other, is_mac)).then_some(
            match self.combos.len() == other.combos.len() {
                true => Meeting::Same,
                false => Meeting::Begins,
            },
        )
    }

    /// The modifier to hold for a list of numbers. `None` if there is more to press than that and a number.
    pub(crate) fn held_for_numbers(&self, is_mac: bool) -> Option<Modifier> {
        match &*self.combos {
            [combo] if combo.is_any_digit() => combo.only_modifier(is_mac),
            _ => None,
        }
    }

    /// The modifier that ends something when it comes up.
    pub(crate) fn held_until(&self, is_mac: bool) -> Option<Modifier> {
        match &*self.combos {
            [combo] => combo.first_modifier(is_mac),
            _ => None,
        }
    }

    /// Each of the keys after each other, as people read them.
    pub fn shown(&self, is_mac: bool) -> Vec<String> {
        let combos = self.text.split(' ');
        combos.map(|combo| written(combo, is_mac)).collect()
    }

    /// The key without its modifiers.
    pub(crate) fn only_key(&self) -> Option<String> {
        let [_] = &*self.combos else { return None };
        parts(&self.text).into_iter().find_map(|part| match part {
            Part::Key(key) => Some(key.to_owned()),
            _ => None,
        })
    }

    /// Everything that somebody may write to find these.
    pub(crate) fn searched(&self, is_mac: bool) -> String {
        let combos = self.text.split(' ').flat_map(|combo| {
            let parts = parts(combo);
            let own = parts.iter().map(|part| part.name());
            let own = own.collect::<Vec<_>>().join(" ");
            [own, shown(&parts, is_mac), spelled(&parts, is_mac)]
        });
        combos.collect::<Vec<_>>().join(" ")
    }
}

/// How the keys of two shortcuts are in each other's way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meeting {
    Same,
    /// One is how the other begins.
    Begins,
}

/// A part of what is shown to people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part<'a> {
    Main,
    Ctrl,
    Alt,
    Shift,
    Key(&'a str),
}

fn parts(combo: &str) -> Vec<Part<'_>> {
    let last = combo.rsplit('+').next().unwrap_or_default();
    // Such as `?`, where everybody knows about Shift.
    let is_shifted = KEYS.iter().any(|key| key.shifted == Some(last));
    let parts = combo.split('+').filter_map(|part| match part {
        "Shift" if is_shifted => None,
        // Also where there is no Command key.
        "Cmd" | "Mod" => Some(Part::Main),
        "Ctrl" => Some(Part::Ctrl),
        "Alt" => Some(Part::Alt),
        "Shift" => Some(Part::Shift),
        ANY_DIGIT => Some(Part::Key("1-9")),
        "ArrowLeft" => Some(Part::Key("Left")),
        "ArrowRight" => Some(Part::Key("Right")),
        "ArrowUp" => Some(Part::Key("Up")),
        "ArrowDown" => Some(Part::Key("Down")),
        "Escape" => Some(Part::Key("Esc")),
        key => Some(Part::Key(key)),
    });
    parts.collect()
}

impl<'a> Part<'a> {
    const fn name(&self) -> &'a str {
        match self {
            Self::Main => "mod",
            Self::Ctrl => "ctrl",
            Self::Alt => "alt",
            Self::Shift => "shift",
            Self::Key(key) => key,
        }
    }

    fn sign(&self, is_mac: bool) -> &'a str {
        match (self, is_mac) {
            (Self::Main, true) => "⌘",
            (Self::Ctrl, true) => "⌃",
            (Self::Alt, true) => "⌥",
            (Self::Shift, true) => "⇧",
            (Self::Main | Self::Ctrl, false) => "Ctrl",
            (Self::Alt, false) => "Alt",
            (Self::Shift, false) => "Shift",
            (Self::Key(key), _) => match *key {
                "Backspace" => "⌫",
                "Enter" => "⏎",
                "Space" => "␣",
                "Left" => "←",
                "Right" => "→",
                "Up" => "↑",
                "Down" => "↓",
                key => key,
            },
        }
    }

    const fn spellings(&self, is_mac: bool) -> &[&'a str] {
        match (self, is_mac) {
            (Self::Main, true) => &["cmd", "command"],
            (Self::Alt, true) => &["alt", "option"],
            (Self::Main | Self::Ctrl, false) => &["ctrl", "control"],
            (Self::Ctrl, true) => &["ctrl"],
            (Self::Alt, false) => &["alt"],
            (Self::Shift, _) => &["shift"],
            (Self::Key(key), _) => std::slice::from_ref(key),
        }
    }
}

/// How people read a key with its modifiers, or modifiers alone.
pub fn written(combo: &str, is_mac: bool) -> String {
    shown(&parts(combo), is_mac)
}

fn shown(parts: &[Part], is_mac: bool) -> String {
    if !is_mac {
        let signs = parts.iter().map(|part| part.sign(false));
        return signs.collect::<Vec<_>>().join("+");
    }
    let modifiers = [Part::Ctrl, Part::Alt, Part::Shift, Part::Main];
    let modifiers = modifiers.iter().filter(|part| parts.contains(part));
    let keys = parts.iter().filter(|part| matches!(part, Part::Key(_)));
    modifiers.chain(keys).map(|part| part.sign(true)).collect()
}

fn spelled(parts: &[Part], is_mac: bool) -> String {
    let mut all = vec![Vec::new()];
    for part in parts {
        let longer = all.iter().flat_map(|before: &Vec<&str>| {
            let spellings = part.spellings(is_mac).iter();
            spellings.map(|spelling| [&**before, &[*spelling]].concat())
        });
        all = longer.collect();
    }
    let all = all.iter().flat_map(|one| [one.join(" "), one.join("+")]);
    all.collect::<Vec<_>>().join(" ")
}
