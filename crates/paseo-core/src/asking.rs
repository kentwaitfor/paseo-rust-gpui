//! What the daemon asks a small model has a fixed form, and so has the answer. The words are Paseo's.

use serde_json::Value;

/// Instructions that say something.
pub(crate) fn words(text: Option<&String>) -> Option<&str> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty())
}

/// The user's instructions for all projects. A project can have its own ones too.
pub(crate) fn for_all_projects(text: Option<&String>, has_own: bool) -> Option<String> {
    let label = match has_own {
        true => {
            "Additional host instructions (follow these too, unless the style above says otherwise)"
        }
        false => "Additional instructions",
    };
    words(text).map(|text| format!("{label}:\n{text}"))
}

/// Asks again after an answer that has another form.
pub fn ask_again(question: &str, issues: &[String]) -> String {
    let issues: Vec<_> = issues.iter().map(|issue| format!("- {issue}")).collect();
    let issues = issues.join("\n");
    format!(
        "{question}\n\nPrevious response was invalid with validation errors:\n{issues}\n\n\
         Respond again with JSON only that matches the schema."
    )
}

/// Reads the texts of an answer, and notes what is wrong with them.
pub(crate) struct Form {
    answer: Value,
    issues: Vec<String>,
}

impl Form {
    pub fn read(answer: &str) -> Result<Self, Vec<String>> {
        let Some(answer) = first_json(answer) else {
            return Err(vec!["Invalid JSON: there is none in the response".into()]);
        };
        if !answer.is_object() {
            return Err(vec!["(root): Invalid input: expected object".into()]);
        }
        let issues = vec![];
        Ok(Self { answer, issues })
    }

    /// A text with at least one letter.
    pub fn text(&mut self, name: &str, longest: Option<usize>) -> String {
        let Some(text) = self.answer[name].as_str() else {
            let why = "Invalid input: expected string";
            self.issues.push(format!("{name}: {why}"));
            return String::new();
        };
        let length = text.encode_utf16().count();
        if length == 0 {
            let why = "Too small: expected string to have >=1 characters";
            self.issues.push(format!("{name}: {why}"));
        } else if let Some(longest) = longest.filter(|longest| length > *longest) {
            let why = format!("Too big: expected string to have <={longest} characters");
            self.issues.push(format!("{name}: {why}"));
        }
        text.to_owned()
    }

    pub fn check(self) -> Result<(), Vec<String>> {
        match self.issues.is_empty() {
            true => Ok(()),
            false => Err(self.issues),
        }
    }
}

/// Models like to add words or a code block around what they were asked for.
fn first_json(text: &str) -> Option<Value> {
    let starts = text.match_indices(['{', '[']);
    let mut found = starts.map(|(at, _)| {
        let mut values = serde_json::Deserializer::from_str(&text[at..]).into_iter();
        values.next()?.ok()
    });
    found.find_map(|value| value)
}
