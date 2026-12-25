//! Presses the same keys as `compare/vim-original.mjs` did in the package that Paseo uses.

use std::fmt::Write;
use std::time::Duration;

use paseo_vim::{Dialog, Editor, KeyPress, Mode, Press, Selected, Shared, Update, Vim};
use serde_json::{Map, Value, json};

use stand::{Letters, Stand};

mod stand;

/// What a browser calls these keys.
const NAMES: [(&str, &str); 16] = [
    ("Esc", "Escape"),
    ("CR", "Enter"),
    ("BS", "Backspace"),
    ("Del", "Delete"),
    ("Left", "ArrowLeft"),
    ("Up", "ArrowUp"),
    ("Right", "ArrowRight"),
    ("Down", "ArrowDown"),
    ("Home", "Home"),
    ("End", "End"),
    ("Tab", "Tab"),
    ("Ins", "Insert"),
    ("PageUp", "PageUp"),
    ("PageDown", "PageDown"),
    ("Space", " "),
    ("lt", "<"),
];

/// The first key, and the rest.
fn split(keys: &str) -> (&str, &str) {
    let named = keys.strip_prefix('<').and_then(|rest| {
        let is_deed = |name: &str| {
            let deeds = ["wait-", "paste-", "select-"];
            deeds.iter().any(|deed| name.starts_with(deed))
        };
        let mut name = rest;
        while let Some(rest) = name.strip_prefix(['C', 'S', 'A', 'M']) {
            let Some(rest) = rest.strip_prefix('-') else {
                break;
            };
            name = rest;
        }
        let end = name.find('>')?;
        let last = &name[..end];
        let is_word = !last.is_empty() && last.bytes().all(|byte| byte.is_ascii_alphanumeric());
        let is_letter = last.chars().count() == 1 && last != " ";
        (is_deed(name) || is_word || is_letter).then_some(keys.len() - name.len() + end + 1)
    });
    let first = keys.chars().next().map_or(0, char::len_utf8);
    keys.split_at(named.unwrap_or(first))
}

fn press(name: &str) -> KeyPress {
    let inner = name
        .strip_prefix('<')
        .and_then(|name| name.strip_suffix('>'));
    let Some(inner) = inner.filter(|inner| !inner.is_empty()) else {
        return KeyPress {
            shift: name.bytes().all(|byte| byte.is_ascii_uppercase()),
            ..KeyPress::new(name)
        };
    };
    let (held, last) = inner.rsplit_once('-').unwrap_or(("", inner));
    let known = NAMES.iter().find(|(name, _)| *name == last);
    let is_held = |key: &str| held.split('-').any(|held| held == key);
    KeyPress {
        ctrl: is_held("C"),
        alt: is_held("A"),
        meta: is_held("M"),
        shift: is_held("S"),
        ..KeyPress::new(known.map_or(last, |(_, key)| key))
    }
}

/// A field that somebody writes in. The caret counts letters.
#[derive(Default)]
struct Field {
    id: u64,
    value: Vec<char>,
    caret: usize,
}

struct Person {
    shared: Shared,
    vim: Vim,
    stand: Stand,
    field: Option<Field>,
    fault: Option<String>,
    /// Somebody clicked beside the field.
    clicked: bool,
    /// Until then, Tab leaves the text.
    leaves: Option<Duration>,
    /// The editor did something that the stand-in cannot do.
    is_lost: bool,
}

impl Person {
    fn new(text: &str, letters: &Letters) -> Self {
        let mut shared = Shared::new(false);
        Self {
            vim: Vim::new(&mut shared),
            shared,
            stand: Stand::new(text, letters),
            field: None,
            fault: None,
            clicked: false,
            leaves: None,
            is_lost: false,
        }
    }

    fn heard<T>(&mut self, result: paseo_vim::Outcome<T>) -> Option<T> {
        result
            .map_err(|fault| self.fault.get_or_insert(fault.0).clone())
            .ok()
    }

    fn wait(&mut self, millis: u64) {
        if std::mem::take(&mut self.clicked) {
            self.vim.close_dialog(&mut self.shared, &mut self.stand);
        }
        let end = self.stand.now + Duration::from_millis(millis);
        while let Some(due) = self.vim.next_tick(&self.shared).filter(|due| *due <= end) {
            self.stand.now = self.stand.now.max(due);
            self.vim.tick(&mut self.shared, &mut self.stand);
        }
        self.stand.now = end;
        self.see_field();
    }

    /// There may be another field now, or none.
    fn see_field(&mut self) {
        let Some(Dialog::Prompt(prompt)) = self.vim.dialog() else {
            self.field = None;
            return;
        };
        if self
            .field
            .as_ref()
            .is_none_or(|field| field.id != prompt.id)
        {
            let value: Vec<_> = prompt.value.chars().collect();
            self.field = Some(Field {
                id: prompt.id,
                caret: value.len(),
                value,
            });
        }
    }

    fn tell_field(&mut self, what: Press, press: &KeyPress) -> bool {
        let Some(field) = &self.field else {
            return true;
        };
        let value: String = field.value.iter().collect();
        let before = field.value[..field.caret].iter();
        let caret = before.map(|letter| letter.len_utf16()).sum();
        let (shared, stand) = (&mut self.shared, &mut self.stand);
        let reply = self
            .vim
            .prompt(shared, stand, what, press, &value, Some(caret));
        let reply = self.heard(reply).unwrap_or_default();
        if let (Some(value), Some(field)) = (reply.value, &mut self.field) {
            field.value = value.chars().collect();
            field.caret = reply
                .caret
                .unwrap_or(field.value.len())
                .min(field.value.len());
        }
        reply.is_taken
    }

    fn type_in_field(&mut self, press: &KeyPress) {
        let Some(field) = self.field.as_mut().filter(|_| !press.ctrl) else {
            return;
        };
        match press.key.as_str() {
            "Backspace" if field.caret > 0 => {
                field.caret -= 1;
                field.value.remove(field.caret);
            }
            "ArrowLeft" => field.caret = field.caret.saturating_sub(1),
            "ArrowRight" => field.caret = field.value.len().min(field.caret + 1),
            key if key.chars().count() == 1 => {
                field.value.splice(field.caret..field.caret, key.chars());
                field.caret += 1;
            }
            _ => {}
        }
    }

    fn press(&mut self, name: &str) {
        self.wait(100);
        let inner = name.trim_start_matches('<').trim_end_matches('>');
        if let Some(millis) = inner.strip_prefix("wait-") {
            self.wait(millis.parse().unwrap());
        } else if let Some(text) = inner.strip_prefix("paste-") {
            let begun = self.vim.pastes(&mut self.shared, &mut self.stand);
            self.heard(begun);
            let update = self.stand.paste(text);
            self.vim.changed(&mut self.shared, &mut self.stand, &update);
        } else if let Some(places) = inner.strip_prefix("select-") {
            let (anchor, head) = places.split_once(',').unwrap();
            let place = |place: &str| self.place(place.parse().unwrap());
            let selected = Selected {
                anchor: place(anchor),
                head: place(head),
            };
            self.clicked = self.field.is_some();
            let update = self.stand.point(selected);
            self.vim.changed(&mut self.shared, &mut self.stand, &update);
        } else {
            self.press_key(&press(name));
        }
        if let Some(pasting) = self.vim.wants_clipboard() {
            let text = self.stand.clipboard.clone();
            let pasted = self
                .vim
                .paste(&mut self.shared, &mut self.stand, &pasting, &text);
            self.heard(pasted);
        }
        self.see_field();
    }

    fn press_key(&mut self, press: &KeyPress) {
        if self.field.is_some() {
            if !self.tell_field(Press::Down, press) {
                self.type_in_field(press);
            }
        } else {
            let leaves = self
                .leaves
                .filter(|_| ["Escape", "Tab"].contains(&&*press.key));
            self.leaves = leaves.filter(|_| press.key == "Escape");
            let result = self.vim.press(&mut self.shared, &mut self.stand, press);
            if !self.heard(result).unwrap_or_default() {
                // The stand-in does not take back what was selected, nor select the next one.
                self.is_lost |= press.ctrl && ["u", "d"].contains(&&*press.key);
                let now = self.stand.now;
                let update = match press.key.as_str() {
                    "Tab" if leaves.is_some_and(|until| now <= until) => Update::default(),
                    _ => self.stand.press_key(press),
                };
                if press.key == "Escape" {
                    self.leaves = Some(now + Duration::from_secs(2));
                }
                if !update.changes.is_empty() || update.selects {
                    self.vim.changed(&mut self.shared, &mut self.stand, &update);
                }
            }
            self.vim.pressed(&mut self.shared, &mut self.stand, press);
            let copied = self.vim.copied(&mut self.shared, &mut self.stand);
            self.heard(copied);
        }
        self.see_field();
        self.tell_field(Press::Up, press);
    }

    /// JavaScript counts in UTF-16.
    fn place(&self, units: usize) -> usize {
        let mut at = 0;
        for (start, letter) in self.stand.text().char_indices() {
            if at >= units {
                return start;
            }
            at += letter.len_utf16();
        }
        self.stand.text().len()
    }

    fn state(&mut self) -> Map<String, Value> {
        let text = self.stand.text();
        let units = |at: usize| text[..at].encode_utf16().count();
        let Selected { anchor, head } = self.stand.selected();
        let mode = match self.vim.mode() {
            Mode::Normal => "normal",
            Mode::Insert => "insert",
            Mode::Visual => "visual",
            Mode::Replace => "replace",
        };
        let field = self.field.as_ref();
        let said = match self.vim.dialog() {
            Some(Dialog::Notice(notice)) if notice.is_long => Some(format!(
                "{}\nPress ENTER or type command to continue",
                notice.text
            )),
            Some(Dialog::Notice(notice)) => Some(notice.text.clone()),
            Some(Dialog::Recording { register, .. }) => Some(format!("recording @{register}")),
            _ => None,
        };
        let state = json!({
            "text": text,
            "selected": [units(anchor), units(head)],
            "mode": mode,
            "status": self.vim.status(),
            "prompt": field.map(|field| field.value.iter().collect::<String>()),
            "said": said,
            "query": self.vim.shown().map(|pattern| pattern.source()),
            "scroll": self.stand.scroll(),
            "registers": self.shared.registers(),
            "fault": self.fault.take(),
        });
        let Value::Object(state) = state else {
            unreachable!()
        };
        state
    }
}

/// Whether both say the same, as far as both can know it.
fn is_same(name: &str, ours: &Value, theirs: &Value) -> bool {
    match name {
        "view" => true,
        "scroll" => {
            let top = theirs[1].as_f64().unwrap_or_default();
            (top - ours.as_f64().unwrap_or_default()).abs() < 1.5
        }
        "said" => {
            let plain = |value: &Value| value.as_str().map(|text| text.trim_end().to_owned());
            plain(ours) == plain(theirs)
        }
        _ => ours == theirs,
    }
}

#[test]
fn the_keys_do_what_they_do_in_the_original() {
    let own = std::env::var("VIM_CASES").ok();
    let cases = own.map(|path| std::fs::read_to_string(path).unwrap());
    let cases = cases.unwrap_or_else(|| include_str!("original.jsonl").to_owned());
    let mut lines = cases.lines();
    let letters: Letters = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut wrong = Vec::new();
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let (text, keys) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        let mut person = Person::new(text, &letters);
        let (mut rest, mut expected) = (keys, Map::new());
        for news in case[2].as_array().unwrap() {
            let (key, after) = split(rest);
            let before = person.state();
            expected.extend(news.as_object().unwrap().clone());
            let view = expected["view"].as_f64().unwrap();
            if matches!(person.vim.dialog(), Some(Dialog::Notice(notice)) if notice.is_long) {
                // The key takes the notice away first.
                person.stand.see(view);
            }
            person.press(key);
            if person.is_lost {
                break;
            }
            person.stand.see(view);
            let state = person.state();
            if std::env::var_os("VIM_TRACE").is_some() {
                let mut news = state.clone();
                news.retain(|name, value| before.get(name) != Some(value));
                println!("{key} {}", Value::Object(news));
            }
            let different = expected.iter().filter(|(name, value)| {
                !is_same(name, state.get(*name).unwrap_or(&Value::Null), value)
            });
            let different: Vec<_> = different.collect();
            if !different.is_empty() {
                let done = &keys[..keys.len() - rest.len()];
                let mut report = format!("{text:?}\n  after {done} | {key}\n");
                let (text, at) = (&before["text"], &before["selected"]);
                writeln!(report, "  there was {text} {at} {}", before["mode"]).unwrap();
                for (name, value) in different {
                    let ours = state.get(name).unwrap_or(&Value::Null);
                    writeln!(report, "  {name}: {ours}\n  not {value}").unwrap();
                }
                wrong.push(report);
                break;
            }
            rest = after;
        }
    }
    let shown: Vec<_> = wrong.iter().take(12).cloned().collect();
    assert!(
        wrong.is_empty(),
        "{} are wrong\n{}",
        wrong.len(),
        shown.join("\n")
    );
}
