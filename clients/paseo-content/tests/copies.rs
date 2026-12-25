//! Selects what `clients/compare/markdown-copies.ts` selected in the original, and copies it.

use paseo_content::markdown::copy::{Plain, Spot, selection};
use paseo_content::markdown::prepare::{ImageState, Options, prepare};
use paseo_content::markdown::{Breaks, Kind, Node, parse};
use serde_json::Value;

fn shown(source: &str) -> Node {
    let prepared = prepare(source, Options::default());
    let mut node = parse(&prepared.render(|_| ImageState::Pending), Breaks::Hard);
    prepared.links.apply(&mut node);
    node
}

/// The text of each leaf as the original's page has it.
fn leaves(node: &Node, into: &mut Vec<String>) {
    if node.is_leaf() {
        into.push(match &node.kind {
            Kind::Text(text) => text.clone(),
            Kind::Admonition(kind) => kind.title().to_owned(),
            _ => String::new(),
        });
    }
    if node.holding_leaves().is_empty() {
        return;
    }
    let first = into.len();
    node.children.iter().for_each(|child| leaves(child, into));
    if matches!(node.kind, Kind::Code { .. })
        && let Some(last) = into[first..].last_mut()
        && last.ends_with('\n')
    {
        last.pop();
    }
}

fn spot(leaves: &[String], place: &Value) -> Spot {
    let mut rest = place[0].as_u64().unwrap() as usize;
    let is_end = place[1] == "end";
    for (leaf, text) in leaves.iter().enumerate() {
        let length = text.encode_utf16().count();
        if length > 0 && (rest < length || rest == length && is_end) {
            let mut at = 0;
            for c in text.chars() {
                if rest == 0 {
                    break;
                }
                rest -= c.len_utf16();
                at += c.len_utf8();
            }
            return Spot { leaf, at };
        }
        rest -= length;
    }
    panic!("a place after the end");
}

fn compare(recorded: &str) -> (usize, Vec<String>) {
    let (mut count, mut differ) = (0, Vec::new());
    for line in recorded.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let source = case["source"].as_str().unwrap();
        let node = shown(source);
        let mut said = Vec::new();
        leaves(&node, &mut said);
        if said.concat() != case["said"] {
            differ.push(format!("shows {:?}\n  not {}", said.concat(), case["said"]));
            continue;
        }
        for copy in case["copies"].as_array().unwrap() {
            count += 1;
            let range = spot(&said, &copy["from"])..spot(&said, &copy["to"]);
            let copied = selection(&node, range.clone());
            if copied.as_deref() != copy["copied"].as_str() {
                differ.push(format!(
                    "{source}\n---- {range:?} is\n{}\n---- not\n{}\n====\n",
                    copied.unwrap_or_default(),
                    copy["copied"].as_str().unwrap_or("nothing"),
                ));
            }
        }
    }
    (count, differ)
}

#[test]
fn a_selection_is_copied_as_in_the_original() {
    let (count, differ) = compare(include_str!("original-copies.jsonl"));
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ.concat()
    );
}

/// `COPIES=<file> cargo test -p paseo-content --test copies -- --ignored`
#[test]
#[ignore = "needs a file that markdown-copies.ts made"]
fn more_selections_are_copied_as_in_the_original() {
    let file = std::env::var("COPIES").expect("a file");
    let (count, differ) = compare(&std::fs::read_to_string(file).unwrap());
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ.concat()
    );
}

/// What Chromium copies of this in a reply of the original, together with the reply after it.
#[test]
fn a_selection_of_several_messages_is_copied_as_a_browser_does() {
    let source = "# Top\n\nFirst line  \nsecond line\nsoft *it* and [a link](https://a.b) `code`\n\n\
        Another paragraph\n\n1. one\n2. two\n   - inner\n   - inner two\n3. three\n\n\
        - loose\n\n  more\n\n- other\n\n- [x] done\n- [ ] open\n\n> quote one\n>\n> quote two\n\n---\n\n\
        ```ts\nlet a = 1;\n\n  let b = 2;\n```\n\n| A | B |\n| - | - |\n| c | d |\n| e | f |\n\n\
        > [!NOTE]\n> Said\n\nLast";
    let everything = Spot::default()..Spot {
        leaf: usize::MAX,
        at: 0,
    };
    let mut plain = Plain::default();
    plain.text("First prompt\n\n  with  spaces");
    plain.document(&shown(source), everything.clone());
    plain.document(&shown("Next"), everything.clone());
    let expected = "First prompt\n\n  with  spaces\nTop\nFirst line\nsecond line\nsoft it and a link code\n\n\
        Another paragraph\n\none\ntwo\ninner\ninner two\nthree\nloose\nmore\n\nother\ndone\nopen\n\n\
        quote one\n\nquote two\n\nlet a = 1;\n\n  let b = 2;\n\nA\tB\nc\td\ne\tf\nNote\nSaid\n\nLast\n\nNext";
    assert_eq!(plain.finish().as_deref(), Some(expected));

    let source = "Para\n\n> after para\n>\n> > nested\n>\n> - in list\n\n# Head\n\n> after head\n\nPara\n\n\
        ```\nafter para\n```\n\n```\nafter code\n```\n\n> after code\n\n\
        - item\n\n  > in item\n\n  ```\n  code in item\n  ```\n- next\n\n![alt](https://a.b/c.png)\n\nEnd";
    let mut plain = Plain::default();
    plain.document(&shown(source), everything);
    let expected = "Para\n\n\nafter para\n\n\nnested\n\nin list\nHead\n\nafter head\n\nPara\n\nafter para\n\n\
        after code\n\n\nafter code\n\nitem\n\nin item\n\ncode in item\n\nnext\n\nEnd";
    assert_eq!(plain.finish().as_deref(), Some(expected));
}

const REPLY: &str = r#"# P1 — High-value UI behavior

5. Preferences

   - Switch models.
   - Cover drafts.

6. Stability

Direct matches:

Formatted **strong prose**, _emphasized prose_, and ~~struck prose~~.

- **[First issue](https://example.com/issues/1)**: exact `apply_patch` failure.
- [Second issue](https://example.com/issues/2): repeated sandbox setup.

5. Fifth item
6. Sixth item
7. Seventh item
8. Eighth item

Nested list:

3. Outer three

   7. Inner seven
   8. Inner eight
   9. Inner nine

A hard break  
stays hard.

www.example.com stays plain Markdown text.

[docs](https://docs.example.com "Reference") and <https://autolink.example.com>.

[workspace file](file:///tmp/paseo%20notes.md#L4)

`https://example.com/generated` stays code, not a generated link.

```typescript
const answer = "yes";
  return answer;
```

After code.

```bash
echo trailing

```

````text
before
```
after
````

| Left | Right | Center |
| :-- | --: | :-: |
| Current \| active | ~~obsolete~~ | ready |"#;

/// Copies from where `from` begins to the next end of `to`.
fn copied(node: &Node, from: &str, to: &str) -> String {
    let mut said = Vec::new();
    leaves(node, &mut said);
    let whole = said.concat();
    let from = whole.find(from).expect("the start");
    let to = from + whole[from..].find(to).expect("the end") + to.len();
    let spot = |place: usize, is_end: bool| {
        let mut rest = place;
        for (leaf, text) in said.iter().enumerate() {
            if rest < text.len() || is_end && rest == text.len() {
                return Spot { leaf, at: rest };
            }
            rest -= text.len();
        }
        panic!("it is after the end")
    };
    selection(node, spot(from, false)..spot(to, true)).expect("something is selected")
}

/// These are from a browser test of the original, `assistant-selection-copy.spec.ts`.
#[test]
fn parts_of_a_reply_are_copied_as_the_original_wants_it() {
    let node = shown(REPLY);
    let whole = REPLY
        .split_once("6. Stability\n\n")
        .expect("the start")
        .1
        .replace(
            "www.example.com stays",
            "[www.example.com](http://www.example.com) stays",
        )
        .replace(
            "<https://autolink.example.com>",
            "[https://autolink.example.com](https://autolink.example.com)",
        )
        .replace("three\n\n   7.", "three\n    7.")
        .replace("   8. I", "    8. I")
        .replace("   9. I", "    9. I")
        .replace("trailing\n\n", "trailing\n");
    let cases = [
        ("Direct matches:", "ready", &*whole),
        (
            "P1 —",
            "Cover drafts.",
            "P1 — High-value UI behavior\n===========================\n\n5. Preferences\n    \
             - Switch models.\n    - Cover drafts.",
        ),
        ("First", "First", "First"),
        ("docs", "docs", "docs"),
        ("workspace file", "workspace file", "workspace file"),
        (
            "https://autolink.example.com",
            "https://autolink.example.com",
            "https://autolink.example.com",
        ),
        (
            "Seventh item",
            "Eighth item",
            "Seventh item\n\n8. Eighth item",
        ),
        ("Inner eight", "Inner nine", "Inner eight\n\n9. Inner nine"),
        (
            "Seventh item",
            "Nested list:",
            "Seventh item\n\n8. Eighth item\n\nNested list:",
        ),
        ("Current", "Current", "Current"),
        ("const", "return", "const answer = \"yes\";\n  return"),
        (
            "const",
            "return answer;",
            "const answer = \"yes\";\n  return answer;",
        ),
        (
            "const",
            "After code.",
            "```typescript\nconst answer = \"yes\";\n  return answer;\n```\n\nAfter code.",
        ),
        (
            "not a generated link.",
            "return",
            "not a generated link.\n\n```typescript\nconst answer = \"yes\";\n  return\n```",
        ),
        (
            "answer =",
            "After code.",
            "```typescript\nanswer = \"yes\";\n  return answer;\n```\n\nAfter code.",
        ),
        // A line break at the end would start the line in a terminal.
        ("const", "\n", "const answer = \"yes\";"),
    ];
    for (from, to, expected) in cases {
        assert_eq!(copied(&node, from, to), expected, "from {from:?} to {to:?}");
    }
}
