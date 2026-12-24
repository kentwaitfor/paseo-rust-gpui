//! What a file holds, told from its name and its bytes, and which files no client may see.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    Binary,
}

const IMAGES: [(&str, &str); 6] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("svg", "image/svg+xml"),
];

const BINARIES: [(&str, &str); 6] = [
    ("pdf", "application/pdf"),
    ("zip", "application/zip"),
    ("gz", "application/gzip"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("woff2", "font/woff2"),
];

/// What the name alone says, or `None` if the bytes have to tell. `extension` is in small letters
/// and without its dot.
pub fn named(extension: &str) -> Option<(Kind, &'static str)> {
    let find = |list: &[(&str, &'static str)]| {
        let mut list = list.iter();
        list.find(|(name, _)| *name == extension).map(|one| one.1)
    };
    let image = find(&IMAGES).map(|mime| (Kind::Image, mime));
    image.or_else(|| find(&BINARIES).map(|mime| (Kind::Binary, mime)))
}

/// What a file is whose name said nothing.
pub fn scanned(extension: &str, binary: bool) -> (Kind, &'static str) {
    match extension {
        _ if binary => (Kind::Binary, "application/octet-stream"),
        "json" => (Kind::Text, "application/json"),
        _ => (Kind::Text, "text/plain"),
    }
}

/// Reads a file piece by piece, to tell whether it is text.
#[derive(Default)]
pub struct Scan {
    seen: usize,
    odd: usize,
    /// The start of a letter whose other bytes are in the next piece.
    cut: Vec<u8>,
    binary: bool,
}

impl Scan {
    /// `false` if this is no text, and the rest cannot change that.
    pub fn read(&mut self, bytes: &[u8]) -> bool {
        self.seen += bytes.len();
        for byte in bytes {
            match byte {
                0 => self.binary = true,
                b'\t' | b'\n' | b'\r' => {}
                1..32 | 127 => self.odd += 1,
                _ => {}
            }
        }
        // Only the few bytes around the cut are copied.
        let mut rest = bytes;
        while let Some((next, later)) = rest.split_first().filter(|_| !self.cut.is_empty()) {
            self.cut.push(*next);
            rest = later;
            match std::str::from_utf8(&self.cut) {
                Ok(_) => self.cut.clear(),
                Err(error) if error.error_len().is_some() => {
                    self.binary = true;
                    return false;
                }
                Err(_) => {}
            }
        }
        if let Err(error) = std::str::from_utf8(rest) {
            self.binary |= error.error_len().is_some();
            self.cut = rest[error.valid_up_to()..].to_vec();
        }
        !self.binary
    }

    /// Whether the whole file is binary.
    pub fn whole(&self) -> bool {
        !self.cut.is_empty() || self.part()
    }

    /// Whether it is binary as far as was read. A part may end inside a letter.
    pub fn part(&self) -> bool {
        self.binary || self.odd * 10 > self.seen * 3
    }
}

/// Files in the daemon's own folder that no client may read, not even the owner: keys, passwords
/// and links to other machines. `path` starts below that folder.
pub fn is_secret(path: &str) -> bool {
    const NAMES: [&str; 5] = [
        "local-credential",
        "daemon-keypair.json",
        "hub-relationship",
        "hub-credentials.json",
        "hosts.json",
    ];
    let first = path.split('/').next().unwrap_or_default().to_lowercase();
    // Half-written ones start with a dot.
    let name = first.strip_prefix('.').unwrap_or(&first);
    let copy_of = |secret: &str| {
        let rest = name.strip_prefix(secret);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    first == "terminal-worker" || name.starts_with("hosts-") || NAMES.iter().any(|n| copy_of(n))
}

/// Folders in the daemon's own folder that hold what users made.
const OF_USERS: [&str; 6] = [
    "worktrees",
    "uploads",
    "paseo-attachments",
    "desktop-attachments",
    "plans",
    "workspaces",
];

/// Files in the daemon's own folder that only its owner may read, such as its settings and logs.
/// `path` starts below that folder.
pub fn is_for_owner(path: &str) -> bool {
    let first = path.split('/').next().unwrap_or_default();
    !OF_USERS.contains(&first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(pieces: &[&[u8]]) -> bool {
        let mut scan = Scan::default();
        pieces.iter().all(|piece| scan.read(piece));
        scan.whole()
    }

    #[test]
    fn a_name_says_what_a_picture_is() {
        assert_eq!(named("png"), Some((Kind::Image, "image/png")));
        assert_eq!(named("gz"), Some((Kind::Binary, "application/gzip")));
        assert_eq!(named("rs"), None);
        assert_eq!(scanned("json", false), (Kind::Text, "application/json"));
        assert_eq!(scanned("json", true).1, "application/octet-stream");
    }

    #[test]
    fn text_may_be_cut_anywhere() {
        let text = "Мои файлы 日本 🎉\n".as_bytes();
        for at in 0..=text.len() {
            assert!(!whole(&[&text[..at], &text[at..]]), "cut at {at}");
        }
        let one_by_one: Vec<_> = text.chunks(1).collect();
        assert!(!whole(&one_by_one));
        assert!(!whole(&[]));
    }

    #[test]
    fn other_bytes_are_binary() {
        assert!(whole(&[b"a\0b"]));
        assert!(whole(&[b"abc\xff"]));
        assert!(whole(&["日".as_bytes().split_last().unwrap().1]));
        assert!(whole(&[b"\xe6", b"abc"]));
        assert!(whole(&[b"\x01\x02ab"]));
        assert!(!whole(&[b"\x01\x02abcdefgh"]));
        let mut sample = Scan::default();
        sample.read(b"abc\xe6");
        assert!(!sample.part());
    }

    #[test]
    fn keys_are_secret_and_so_are_their_copies() {
        for path in [
            "daemon-keypair.json",
            ".daemon-keypair.json.12.ab",
            "Local-Credential",
            "hub-relationship.invalid-1.json",
            ".hosts-1.tmp",
            "terminal-worker/a",
        ] {
            assert!(is_secret(path), "{path}");
        }
        for path in ["", "config.json", "uploads/hosts.json", "hosts.jsonx"] {
            assert!(!is_secret(path), "{path}");
        }
    }
}
