//! What the app prints when the shell starts it.

use crate::Variables;

pub(crate) const FLAG: &str = "--print-environment";

/// If the shell started this program to [ask](crate::of_shell) for its variables, prints them and
/// returns `true`. The program has nothing else to do then.
///
/// Each app that uses [`of_shell`](crate::of_shell) has to call this first.
pub fn print_if_asked() -> bool {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_none_or(|first| first != FLAG) {
        return false;
    }
    let mark = arguments.next().unwrap_or_default();
    println!("{}", marked(&own(), &mark.to_string_lossy()));
    true
}

/// The variables of this process.
pub(crate) fn own() -> Variables {
    let all = std::env::vars_os();
    let text = |text: std::ffi::OsString| text.to_string_lossy().into_owned();
    all.map(|(name, value)| (text(name), text(value))).collect()
}

pub(crate) fn marked(variables: &Variables, mark: &str) -> String {
    let variables = serde_json::json!(variables);
    format!("{mark}{variables}{mark}")
}

/// The object between two of these marks, both on one line.
pub(crate) fn find<'a>(output: &'a str, mark: &str) -> Option<&'a str> {
    let ends_line = ['\n', '\r', '\u{2028}', '\u{2029}'];
    output.split(ends_line).find_map(|line| {
        let start = line.find(&format!("{mark}{{"))? + mark.len();
        let end = line.rfind(&format!("}}{mark}"))? + 1;
        line.get(start..end)
    })
}
