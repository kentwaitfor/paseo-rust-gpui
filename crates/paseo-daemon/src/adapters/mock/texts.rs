//! What a model of the test provider says when a message asks for nothing special: the same piece
//! of work on a chat view, again and again.

use serde_json::{Value, json};

/// One thing that the provider sends.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Said(String),
    Thought(String),
    /// A tool call that starts, or one that ended.
    Tool {
        name: &'static str,
        detail: Value,
        ended: bool,
    },
    Used,
}

/// Everything from one round, in order.
pub fn round(number: u32) -> Vec<Piece> {
    let said = |text: &str| tokens(text).into_iter().map(Piece::Said);
    let mut pieces: Vec<_> = said(&intro(number)).collect();
    pieces.extend(tokens(THOUGHTS).into_iter().map(Piece::Thought));

    let read = json!({ "type": "read", "filePath": LIST_FILE });
    let mut read_file = read.clone();
    read_file["content"] = LIST_CONTENT.into();
    let search = json!({
        "type": "search",
        "query": "scrollToEnd",
        "toolName": "grep",
        "mode": "files_with_matches",
    });
    let mut found = search.clone();
    found["filePaths"] = json!([LIST_FILE, HOOK_FILE]);
    found["numFiles"] = 2.into();
    found["numMatches"] = 5.into();
    pieces.extend(tool("read", read, read_file));
    pieces.extend(tool("grep", search, found));

    pieces.extend(said(MIDDLE));

    let edit = json!({
        "type": "edit",
        "filePath": HOOK_FILE,
        "oldString": "const NEAR_BOTTOM_PX = 80;",
        "newString": "const NEAR_BOTTOM_PX = 160;",
        "unifiedDiff": DIFF,
    });
    let shell = json!({
        "type": "shell",
        "command": "node scripts/simulate-stream-burst.mjs",
        "cwd": super::FOLDER,
        "output": SHELL_OUTPUT,
        "exitCode": 0,
    });
    pieces.extend(tool("edit", edit.clone(), edit));
    pieces.extend(tool("bash", shell.clone(), shell));

    pieces.extend(said(CLOSING));
    pieces.push(Piece::Used);
    pieces
}

/// The same round for a model that only writes.
pub fn written_round(number: u32) -> Vec<Piece> {
    let text = [&*intro(number), MIDDLE, CLOSING].join("\n\n");
    tokens(&text).into_iter().map(Piece::Said).collect()
}

fn tool(name: &'static str, starts: Value, ends: Value) -> [Piece; 2] {
    [(starts, false), (ends, true)].map(|(detail, ended)| Piece::Tool {
        name,
        detail,
        ended,
    })
}

fn intro(number: u32) -> String {
    format!("## Cycle {number}\n\n{INTRO}")
}

const LIST_FILE: &str = "packages/app/src/components/conversation-list.tsx";
const HOOK_FILE: &str = "packages/app/src/hooks/use-scroll-anchor.ts";

const LIST_CONTENT: &str = r"export function ConversationList() {
  const ref = useRef<FlatList>(null);
  // ...
}";

const SHELL_OUTPUT: &str = "\
[burst] tick 1 userIsAtBottom=true
[burst] tick 2 userIsAtBottom=true
[burst] drag-start isDragging=true
[burst] tick 3 suppressed
[burst] drag-end isDragging=false
";

const INTRO: &str = "\
I'll take a look at the scroll anchor behavior you described. Let me start by walking \
through how the conversation list currently handles streaming updates and where the \
auto-scroll logic actually lives. My instinct is that the anchor is supposed to pin to the \
bottom only when the user is already there, but I want to confirm that against the code \
rather than guess. This kind of behavior is usually a thin layout effect over a ref, and the \
bugs tend to come from event ordering rather than the math itself, so the first useful step \
is to read the relevant files.";

const THOUGHTS: &str = "\
Need to find the scroll container, the layout effect that watches for new messages, and any \
gesture handler that might fight with programmatic scrolling. Probably a ref on the FlatList \
plus a near-bottom threshold.";

const MIDDLE: &str = "\
Now I have a clearer picture. The auto-scroll uses a ref on the FlatList and tracks whether \
the user has scrolled away from the bottom by comparing the offset against the content size. \
There are a few subtle issues worth flagging before we change anything:

- The threshold for 'near the bottom' is hardcoded at 80px, which feels too tight on dense \
content where headers and tool calls take up a lot of vertical space.
- We rely on `onContentSizeChange` to detect new content, but that fires after layout, not \
as the streaming delta arrives, so we end up scrolling one frame late on fast streams.
- The gesture handler does not pause scroll-to-bottom while the user is actively dragging, \
which means a drag in progress can be visually overridden mid-frame.
- Coalescing happens upstream, so the FlatList sees fewer updates than the wire — but each \
batch can still cause a relayout.

Let me make a small adjustment to the threshold and add a flag for active gestures, then run \
a quick command to confirm the order of events when streaming is fast.";

const CLOSING: &str = "\
The change should keep scroll-to-bottom working when the user is at the bottom while not \
yanking the viewport when they are reading earlier messages. The bash output confirms the \
`userIsAtBottom` flag flips correctly during a simulated streaming burst, and the gesture \
flag suppresses scroll while a drag is active. If you want, I can follow up with a \
regression test that drives the FlatList with synthetic deltas at high frequency to lock in \
the behavior. For now, I'll stop here so you can take a look.";

const DIFF: &str = r"diff --git a/packages/app/src/hooks/use-scroll-anchor.ts b/packages/app/src/hooks/use-scroll-anchor.ts
--- a/packages/app/src/hooks/use-scroll-anchor.ts
+++ b/packages/app/src/hooks/use-scroll-anchor.ts
@@ -42,7 +42,9 @@
   const ref = useRef<FlatList>(null);
   const [userIsAtBottom, setUserIsAtBottom] = useState(true);
-  const NEAR_BOTTOM_PX = 80;
+  const NEAR_BOTTOM_PX = 160;
+  const isDraggingRef = useRef(false);

-  if (userIsAtBottom) ref.current?.scrollToEnd({ animated: true });
+  if (userIsAtBottom && !isDraggingRef.current) {
+    ref.current?.scrollToEnd({ animated: true });
+  }";

/// Splits text the way a model streams it: short words whole, longer ones in pieces of four
/// characters. Spaces stay in front of the word after them.
pub fn tokens(text: &str) -> Vec<String> {
    let mut tokens = vec![];
    let mut rest = text;
    while !rest.is_empty() {
        let word_start = rest
            .find(|c: char| !c.is_whitespace())
            .unwrap_or(rest.len());
        let (space, after) = rest.split_at(word_start);
        let word_end = after.find(char::is_whitespace).unwrap_or(after.len());
        let (word, after) = after.split_at(word_end);
        rest = after;
        // The original counts UTF-16 units.
        if word.encode_utf16().count() <= 5 {
            tokens.push(format!("{space}{word}"));
            continue;
        }
        let chars: Vec<char> = word.chars().collect();
        for (index, piece) in chars.chunks(4).enumerate() {
            let piece: String = piece.iter().collect();
            tokens.push(if index == 0 {
                format!("{space}{piece}")
            } else {
                piece
            });
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_splits_into_pieces_that_make_the_same_text() {
        assert_eq!(
            tokens("## Reply\n\nstreaming it"),
            ["##", " Reply", "\n\nstre", "amin", "g", " it"]
        );
        let odd = " leading, caf\u{e9}s and \u{1f642}\u{1f642}\u{1f642} end \n";
        assert_eq!(tokens(odd).concat(), odd);
    }

    #[test]
    fn a_round_has_all_kinds_of_pieces() {
        let pieces = round(3);
        let said = pieces.iter().filter_map(|piece| match piece {
            Piece::Said(text) => Some(&**text),
            _ => None,
        });
        assert_eq!(
            said.collect::<String>(),
            format!("## Cycle 3\n\n{INTRO}{MIDDLE}{CLOSING}")
        );
        let tools = pieces
            .iter()
            .filter(|piece| matches!(piece, Piece::Tool { .. }));
        assert_eq!(tools.count(), 8);
        assert_eq!(pieces.last(), Some(&Piece::Used));
        let all_said = |piece: &Piece| matches!(piece, Piece::Said(_));
        assert!(written_round(1).iter().all(all_said));
    }
}
