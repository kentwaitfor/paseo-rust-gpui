//! What modes, models and levels are called. Providers often only give their short names.

/// Makes words of a name such as `read_only` or `acceptEdits`.
fn words(name: &str, splits_hyphens: bool) -> String {
    let splits = |letter: char| letter == '_' || splits_hyphens && letter == '-';
    let letters: Vec<char> = name
        .chars()
        .map(|letter| if splits(letter) { ' ' } else { letter })
        .collect();
    let mut spaced = String::new();
    for (at, letter) in letters.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| letters[at]);
        let after = letters.get(at + 1);
        let starts_word = letter.is_ascii_uppercase()
            && before.is_some_and(|before| {
                before.is_ascii_lowercase()
                    || before.is_ascii_uppercase() && after.is_some_and(char::is_ascii_lowercase)
            });
        if starts_word {
            spaced.push(' ');
        }
        spaced.push(*letter);
    }
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn sentence(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters.flat_map(char::to_lowercase)).collect()
}

pub fn mode_label(id: &str, label: Option<&str>) -> String {
    sentence(&words(label.unwrap_or(id).trim(), label.is_none()))
}

pub fn thinking_label(id: &str, label: Option<&str>) -> String {
    let name = label.unwrap_or(id).trim();
    let is_part = |letter: &char| !letter.is_whitespace() && !matches!(letter, '_' | '-');
    let bare: String = name.chars().filter(is_part).collect();
    if matches!(bare.to_lowercase().as_str(), "xhigh" | "extrahigh") {
        return "Extra high".into();
    }
    sentence(&words(name, true))
}

/// Leaves out where a model comes from, as in `openrouter/gpt-5.5`. That part has no spaces, so
/// slashes in a name for people stay.
pub fn short_model_label(label: &str) -> &str {
    let mut rest = label;
    while let Some((from, name)) = rest.split_once('/') {
        let is_place = !from.is_empty() && !from.contains(char::is_whitespace);
        if !is_place || name.is_empty() || name.starts_with(char::is_whitespace) {
            break;
        }
        // Of two slashes in a row, the second belongs to the name.
        rest = name;
    }
    rest
}

/// These are Paseo's own cases.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_is_a_short_sentence() {
        let said = |label| mode_label("id", Some(label));
        assert_eq!(said("Plan"), "Plan");
        assert_eq!(said("Full Access"), "Full access");
        assert_eq!(said("Auto-review"), "Auto-review");
        assert_eq!(said("read_only"), "Read only");
        assert_eq!(said("acceptEdits"), "Accept edits");
        assert_eq!(mode_label("auto-review", None), "Auto review");
    }

    #[test]
    fn a_level_is_a_short_sentence() {
        let said = |label| thinking_label("id", Some(label));
        assert_eq!(said("none"), "None");
        assert_eq!(said("medium"), "Medium");
        assert_eq!(said("think-hard"), "Think hard");
        for name in ["xhigh", "XHigh", "extra_high", "Extra high"] {
            assert_eq!(said(name), "Extra high");
        }
        assert_eq!(thinking_label("xhigh", None), "Extra high");
        assert_eq!(said("XHigh (56 | 8m)"), "X high (56 | 8m)");
    }

    #[test]
    fn a_model_does_not_say_where_it_comes_from() {
        for (label, short) in [
            ("openrouter/gpt-5.5", "gpt-5.5"),
            ("openrouter/google/gemini-2.5-flash", "gemini-2.5-flash"),
            (
                "DeepSeek V4.1 Flash (~6-7 tok/s, 56/56)",
                "DeepSeek V4.1 Flash (~6-7 tok/s, 56/56)",
            ),
            (
                "llama-swap/DeepSeek V4.1 Flash (56/56)",
                "DeepSeek V4.1 Flash (56/56)",
            ),
            ("ends/", "ends/"),
        ] {
            assert_eq!(short_model_label(label), short);
        }
    }
}
