//! Texts as JavaScript handles them.

/// Without the spaces around it. JavaScript counts others than Rust.
pub fn trim(text: &str) -> &str {
    text.trim_matches(|char: char| char == '\u{feff}' || (char.is_whitespace() && char != '\u{85}'))
}

pub fn is_blank(text: &str) -> bool {
    trim(text).is_empty()
}

/// How long ago something was. Both times are in milliseconds.
pub fn age(then: f64, now: f64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let seconds = ((now - then).max(0.) / 1000.) as u64;
    let days = seconds / DAY;
    match seconds {
        0..MINUTE => "just now".into(),
        MINUTE..HOUR => format!("{}m ago", seconds / MINUTE),
        HOUR..DAY => format!("{}h ago", seconds / HOUR),
        _ if days < 30 => format!("{days}d ago"),
        _ if days < 365 => format!("{}mo ago", days / 30),
        _ => format!("{}y ago", days / 365),
    }
}
