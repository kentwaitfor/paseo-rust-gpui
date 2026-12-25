use crate::languages::embedded::{self, read_text, value, whole};
use crate::lezer::{At, Nested};

/// The attributes of the first tag in an element.
struct Attributes(Vec<(String, String)>);

impl Attributes {
    fn of(element: At, text: &[u16]) -> Self {
        let tag = element.children().next();
        let attributes = tag.into_iter().flat_map(At::children);
        let attributes = attributes.filter(|attribute| attribute.name() == "Attribute");
        let all = attributes.filter_map(|attribute| {
            let name = attribute.child("AttributeName")?;
            let value = value(attribute).map(|value| {
                let mut range = value.range();
                if value.name() == "AttributeValue" {
                    range = range.start + 1..range.end - 1;
                }
                read_text(text, range)
            });
            Some((read_text(text, name.range()), value.unwrap_or_default()))
        });
        Self(all.collect())
    }

    /// Empty if there is none.
    fn get(&self, name: &str) -> &str {
        let found = self.0.iter().rfind(|(known, _)| known == name);
        found.map_or("", |(_, value)| value)
    }
}

fn is_javascript(kind: &str) -> bool {
    let kind = kind.to_ascii_lowercase();
    let of_text = kind.strip_prefix("text/");
    let name = of_text.or_else(|| kind.strip_prefix("application/"));
    let name = name.map(|name| name.strip_prefix("x-").unwrap_or(name));
    matches!(name, Some("javascript" | "ecmascript")) || matches!(&*kind, "" | "module")
}

fn is_css(kind: &str) -> bool {
    let kind = kind.to_ascii_lowercase();
    let name = kind.strip_prefix("text/").unwrap_or(&kind);
    let name = name.strip_prefix("x-").unwrap_or(name);
    kind.is_empty() || matches!(name, "stylesheet" | "css" | "scss")
}

pub fn nested(at: At, around: Option<At>, text: &[u16]) -> Option<Nested> {
    match at.name() {
        "LongExpression" | "ShortExpression" => Some(whole(embedded::expression)),
        "ScriptText" => {
            let attributes = Attributes::of(around?, text);
            let kind = attributes.get("type");
            if kind == "text/typescript" || attributes.get("lang") == "ts" {
                Some(whole(embedded::typescript))
            } else {
                is_javascript(kind).then(|| whole(embedded::javascript))
            }
        }
        "StyleText" => {
            let attributes = Attributes::of(around?, text);
            let is_known = matches!(attributes.get("lang"), "" | "css" | "scss");
            (is_known && is_css(attributes.get("type"))).then(|| whole(embedded::css))
        }
        _ => None,
    }
}
