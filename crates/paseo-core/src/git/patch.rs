//! The changed lines of a file, as `git diff` prints them.

/// Some lines that changed, with a few unchanged ones around them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub old: Span,
    pub new: Span,
    pub lines: Vec<Line>,
}

/// The lines of one side that a hunk is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// The first line of a hunk, which says where it is.
    Header,
    Unchanged,
    Added,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

impl Hunk {
    /// The hunks of one file's part of a patch.
    pub fn read(section: &str) -> Vec<Self> {
        let mut hunks: Vec<Self> = Vec::new();
        for line in section.split('\n') {
            if let Some(hunk) = Self::start(line) {
                hunks.push(hunk);
                continue;
            }
            let (Some(hunk), Some(first)) = (hunks.last_mut(), line.chars().next()) else {
                continue;
            };
            let kind = match first {
                '+' => LineKind::Added,
                '-' => LineKind::Removed,
                ' ' => LineKind::Unchanged,
                // Git's own remark, such as that the file does not end with a new line.
                _ => continue,
            };
            hunk.lines.push(Line {
                kind,
                text: line[1..].to_owned(),
            });
        }
        hunks
    }

    /// Reads a line such as `@@ -1,2 +3,4 @@ fn main()`.
    fn start(line: &str) -> Option<Self> {
        let (places, _) = line.strip_prefix("@@ -")?.split_once(" @@")?;
        let (old, new) = places.split_once(" +")?;
        let header = Line {
            kind: LineKind::Header,
            text: format!("@@ -{places} @@"),
        };
        Some(Self {
            old: Span::read(old)?,
            new: Span::read(new)?,
            lines: vec![header],
        })
    }

    /// Each line with its number on the old side and on the new side.
    pub fn numbered(&self) -> impl Iterator<Item = (&Line, Option<u32>, Option<u32>)> {
        let (mut old, mut new) = (self.old.start, self.new.start);
        let next = |number: &mut u32| {
            *number += 1;
            Some(*number - 1)
        };
        self.lines.iter().map(move |line| match line.kind {
            LineKind::Header => (line, None, None),
            LineKind::Unchanged => (line, next(&mut old), next(&mut new)),
            LineKind::Added => (line, None, next(&mut new)),
            LineKind::Removed => (line, next(&mut old), None),
        })
    }

    /// The lines of one side with their numbers.
    pub fn side(&self, side: Side) -> impl Iterator<Item = (u32, &str)> {
        self.numbered().filter_map(move |(line, old, new)| {
            let number = match side {
                Side::Old => old,
                Side::New => new,
            };
            Some((number?, line.text.as_str()))
        })
    }
}

impl Span {
    fn read(text: &str) -> Option<Self> {
        let (start, count) = text.split_once(',').unwrap_or((text, "1"));
        Some(Self {
            start: start.parse().ok()?,
            count: count.parse().ok()?,
        })
    }
}

/// The parts of a patch, one for each file. A file that became a link has two.
pub fn sections(patch: &str) -> impl Iterator<Item = &str> {
    const START: &str = "diff --git ";
    let mut rest = patch;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        // The lines of a file never start like this, because each has a sign in front.
        let next = rest.find(&format!("\n{START}"));
        let (section, others) = rest.split_at(next.map_or(rest.len(), |end| end + 1));
        rest = others;
        Some(section)
    })
}

/// Which file a part of a patch is about. `None` if no line changed. The patch must have been made with
/// the prefixes `a/` and `b/`.
pub fn path_of(section: &str) -> Option<String> {
    let head = section.lines().take_while(|line| !line.starts_with("@@ "));
    let mut old = None;
    for line in head {
        if let Some(path) = line.strip_prefix("--- ") {
            old = path_on_side(path);
        } else if let Some(path) = line.strip_prefix("+++ ") {
            return path_on_side(path).or(old);
        }
    }
    None
}

/// `None` if there is no file on this side.
fn path_on_side(printed: &str) -> Option<String> {
    // Git puts a tab behind a name with a space.
    let printed = printed.split('\t').next().unwrap_or_default();
    if printed == "/dev/null" {
        return None;
    }
    let path = unquoted(printed);
    path.get(2..).map(str::to_owned)
}

/// Undoes how Git writes a path with a quote, a backslash or a control character in it.
fn unquoted(printed: &str) -> String {
    let inside = printed.strip_prefix('"');
    let Some(inside) = inside.and_then(|inside| inside.strip_suffix('"')) else {
        return printed.to_owned();
    };
    let mut path = Vec::new();
    let mut bytes = inside.bytes().peekable();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            path.push(byte);
            continue;
        }
        path.push(match bytes.next() {
            Some(b'a') => 7,
            Some(b'b') => 8,
            Some(b't') => b'\t',
            Some(b'n') => b'\n',
            Some(b'v') => 11,
            Some(b'f') => 12,
            Some(b'r') => b'\r',
            Some(first @ b'0'..=b'7') => {
                let mut code = first - b'0';
                for _ in 0..2 {
                    let digit = bytes.next_if(|byte| (b'0'..=b'7').contains(byte));
                    code = digit.map_or(code, |digit| {
                        code.wrapping_mul(8).wrapping_add(digit - b'0')
                    });
                }
                code
            }
            Some(other) => other,
            None => b'\\',
        });
    }
    String::from_utf8_lossy(&path).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/a b.txt b/a b.txt\nindex 1..2 100644\n--- a/a b.txt\t\n\
        +++ b/a b.txt\t\n@@ -1,3 +1,2 @@ fn a()\n same\n--- gone\n-too\n+new\r\n\
        \\ No newline at end of file\n@@ -9 +8,0 @@\n-last\n\
        diff --git \"a/x\\ty\\303\\244\" \"b/x\\ty\\303\\244\"\nnew file mode 100644\n--- /dev/null\n\
        +++ \"b/x\\ty\\303\\244\"\n@@ -0,0 +1 @@\n+diff --git \n\
        diff --git a/gone b/gone\ndeleted file mode 100644\n--- a/gone\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n\
        diff --git a/run b/run\nold mode 100644\nnew mode 100755\n";

    #[test]
    fn finds_the_part_of_each_file() {
        let paths: Vec<_> = sections(PATCH).map(path_of).collect();
        let named = |name: &str| Some(name.to_owned());
        assert_eq!(
            paths,
            [named("a b.txt"), named("x\tyä"), named("gone"), None]
        );
        assert_eq!(sections(PATCH).collect::<String>(), PATCH);
    }

    #[test]
    fn reads_the_changed_lines() {
        let hunks = Hunk::read(sections(PATCH).next().unwrap());
        let line = |kind, text: &str| Line {
            kind,
            text: text.into(),
        };
        let expected = [
            line(LineKind::Header, "@@ -1,3 +1,2 @@"),
            line(LineKind::Unchanged, "same"),
            line(LineKind::Removed, "-- gone"),
            line(LineKind::Removed, "too"),
            line(LineKind::Added, "new\r"),
        ];
        assert_eq!(hunks[0].lines, expected);
        assert_eq!(hunks[1].old, Span { start: 9, count: 1 });
        assert_eq!(hunks[1].new, Span { start: 8, count: 0 });
    }

    #[test]
    fn numbers_the_lines_of_each_side() {
        let hunks = Hunk::read(sections(PATCH).next().unwrap());
        let side = |side| -> Vec<_> { hunks.iter().flat_map(|hunk| hunk.side(side)).collect() };
        let old = [(1, "same"), (2, "-- gone"), (3, "too"), (9, "last")];
        assert_eq!(side(Side::Old), old);
        assert_eq!(side(Side::New), [(1, "same"), (2, "new\r")]);
    }
}
