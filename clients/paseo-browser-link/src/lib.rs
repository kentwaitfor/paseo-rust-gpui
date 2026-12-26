//! What the app and the program that runs Chromium say to each other.
//!
//! Each message is one line of JSON. The app writes to the standard input of the program and reads from its standard
//! output. Pictures are too large for that: the program puts them into memory that both sides see, and a message says
//! which one is ready.
//!
//! All places and sizes are in the page's own units, unless a name says `pixels`.

mod shapes;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub use shapes::{Area, PixelArea, Point, View};

/// The app gives each page a number, and never the same one twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PageId(pub u32);

/// Tells the answers of scripts in one page apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ScriptId(pub u32);

/// Tells the pictures apart that were asked of one page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CaptureId(pub u32);

/// What the app asks of the program.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Ask {
    /// Open a page. What is asked of it before it is there waits.
    Open {
        page: PageId,
        address: String,
        view: View,
    },
    Page {
        page: PageId,
        ask: PageAsk,
    },
    /// Have pages paste this. Only for Linux: on a Mac they use the clipboard of the system.
    Clipboard {
        copied: Copied,
    },
    /// Close all pages and leave. The end of the input means the same.
    Quit,
}

/// What the app asks of one page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageAsk {
    /// The view got another size or moved to a screen with another scale.
    Resize {
        view: View,
    },
    Load {
        address: String,
    },
    /// `anew` also gets what Chromium kept of the page once more.
    Reload {
        anew: bool,
    },
    /// Stop loading, and keep what is there.
    Stop,
    Back,
    Forward,
    /// The app has read this picture, and its buffer is free again.
    PictureRead {
        buffer: Buffer,
    },
    /// Whether keys go to the page.
    Focus {
        focused: bool,
    },
    PointerMoved {
        at: Point,
        held: Held,
    },
    /// The pointer left the view.
    PointerLeft,
    Button {
        at: Point,
        button: Button,
        pressed: bool,
        clicks: u8,
        held: Held,
    },
    /// A positive number shows what is further up or left.
    Wheel {
        at: Point,
        by: Point,
        held: Held,
    },
    /// A key went down. `text` is what it writes, if anything.
    KeyDown {
        key: Key,
        text: Option<String>,
        repeated: bool,
        held: Held,
    },
    KeyUp {
        key: Key,
        held: Held,
    },
    /// Text that an input method still changes. `selected` counts in UTF-16 units.
    Compose {
        text: String,
        selected: (u32, u32),
    },
    /// The text that an input method is done with, or that replaces the one it was changing.
    Commit {
        text: String,
    },
    CancelComposition,
    /// Run a script in the page. [`PageTell::Result`] brings what it gives, and waits for a promise.
    Run {
        id: ScriptId,
        script: String,
    },
    /// Take a picture of a part of the page. It has to be in view, and is counted from where the page begins and not
    /// from where the view does. [`PageTell::Captured`] brings it.
    Capture {
        id: CaptureId,
        area: Area,
    },
    /// What a menu or a key does with the text of the page.
    Edit {
        edit: Edit,
    },
    /// Put the picture with this address on the clipboard.
    CopyImage {
        address: String,
    },
    /// Save what is at this address. [`PageTell::WantsFiles`] then asks where.
    Download {
        address: String,
    },
    /// Write this in the place of the word that the menu was opened for.
    ReplaceWord {
        word: String,
    },
    LearnWord {
        word: String,
    },
    /// The answer to [`PageTell::Says`].
    Answer {
        question: QuestionId,
        yes: bool,
    },
    /// The answer to [`PageTell::WantsFiles`]. Without any, the page gets none.
    Files {
        question: QuestionId,
        files: Vec<PathBuf>,
    },
    LeaveFullscreen,
    /// Open the tools for developers, or show them again. [`PageTell::Tools`] is the answer.
    OpenTools,
    /// Close it. [`PageTell::Closed`] is the last that comes from it.
    Close,
}

/// Tells the questions of one page apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QuestionId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Where a page wants its window, in units of the screen. What it does not say is `None`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// What a menu is for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Menu {
    pub link: Option<String>,
    /// Where a picture comes from.
    pub image: Option<String>,
    pub word: Option<WrongWord>,
    /// Whether there is selected text.
    pub selected: bool,
    /// What can be done in a place for text.
    pub writing: Option<Writing>,
}

/// A word with a mistake, and what it may have to be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WrongWord {
    pub word: String,
    pub suggestions: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Writing {
    pub can_cut: bool,
    pub can_copy: bool,
}

/// What a page says in a window over it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub text: String,
    /// Whether it asks for yes or no.
    pub asks: bool,
}

/// Which files a page wants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FileWish {
    One,
    Several,
    Folder,
    /// A place for a new one.
    Save {
        name: String,
    },
}

/// What is on a clipboard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Copied {
    pub text: Option<String>,
    /// A picture, as a PNG in base64.
    pub png: Option<String>,
}

/// A key, as both a page and Chromium have to know it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Key {
    /// GPUI's name for it, such as `a` or `enter`.
    pub name: String,
    /// The system's own number of the key, where the window gets to know it. Chromium on a Mac needs it.
    pub number: Option<u32>,
    /// What the key writes without Ctrl, Alt or Command. Chromium on a Mac needs it, also when the key goes up:
    /// without it, that counts as another press.
    pub plain: Option<String>,
}

impl Key {
    /// A key of which only the name is known.
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            number: None,
            plain: None,
        }
    }
}

/// What the program tells the app.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Tell {
    /// Chromium runs, in this version.
    Ready {
        version: String,
    },
    /// This system does not let Chromium confine its programs, so it does not start.
    NoSandbox,
    /// A page has copied this. On a Mac this comes only for pictures, because the system has the rest already.
    Copied {
        copied: Copied,
    },
    Page {
        page: PageId,
        tell: PageTell,
    },
}

/// What the program tells about one page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageTell {
    /// Buffers for pictures were made. Those from before are gone once the app has let go of them.
    Buffers {
        memory: Memory,
        width_pixels: u32,
        height_pixels: u32,
    },
    /// A picture is ready: BGRA, line after line. `changed` is what differs from the last one.
    Picture {
        buffer: Buffer,
        changed: PixelArea,
    },
    Cursor {
        cursor: Cursor,
    },
    /// The page wants to go there, but need not arrive. Only pages from the web may be in a page, so another address
    /// goes nowhere.
    Leaves {
        address: String,
    },
    Address {
        address: String,
    },
    /// Where the picture of the page is, if it has one.
    Icon {
        address: Option<String>,
    },
    /// The picture from this address, as a PNG in base64.
    IconPicture {
        address: String,
        png: String,
    },
    Title {
        title: String,
    },
    Loading {
        loading: bool,
        back: bool,
        forward: bool,
    },
    LoadFailed {
        address: String,
        reason: String,
    },
    /// Where the letters of the text are that an input method changes.
    Composition {
        letters: Vec<Area>,
    },
    /// What a script gave, as JSON, or why it failed.
    Result {
        id: ScriptId,
        result: Result<serde_json::Value, String>,
    },
    /// The picture that was asked for, as a PNG in base64. `None` if there is nothing to see.
    Captured {
        id: CaptureId,
        png: Option<String>,
    },
    /// The program that draws the page ended. The other pages go on, and `Reload` starts a new one.
    PageCrashed {
        reason: String,
    },
    /// The page asked for a tab.
    WantsPage {
        address: String,
    },
    /// The page opened a window that stays connected with it. `page` is new, and the app shows it from now on. It has
    /// the size of its opener until the app says another one.
    Popup {
        page: PageId,
        place: Place,
    },
    /// The tools for developers of this page are in a page of their own, which may be a new one.
    Tools {
        page: PageId,
    },
    /// The page takes the whole screen, or gives it back.
    Fullscreen {
        on: bool,
    },
    /// A key that went down, and that neither the page nor Chromium has a use for. `writes` tells whether the keyboard
    /// is in a place for text.
    KeyUnused {
        key: Key,
        repeated: bool,
        held: Held,
        writes: bool,
    },
    /// The person wants a menu there.
    Menu {
        at: Point,
        menu: Menu,
    },
    /// The page shows a message and waits for [`PageAsk::Answer`].
    Says {
        question: QuestionId,
        message: Message,
    },
    /// The page no longer waits for that answer.
    SaysNoMore,
    /// The page waits for [`PageAsk::Files`].
    WantsFiles {
        question: QuestionId,
        wish: FileWish,
    },
    /// The page could not be opened, or is closed. Nothing more comes from it.
    Closed,
}

/// Where the buffers for pictures are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Memory {
    /// Files that both sides map into their memory, in the order of [`Buffer::index`]. Lines have no gaps.
    Files { files: Vec<PathBuf> },
    /// Only on a Mac: so many surfaces of the graphics chip. They were sent to the app's port before this is told.
    Surfaces { count: u8 },
}

/// The number of a buffer for pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Buffer {
    /// Goes up each time the buffers are made anew, so that a late answer does not free a new one.
    pub set: u32,
    pub index: u8,
}

/// Keys and buttons that are held while something else happens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Held {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    /// Command on a Mac.
    pub platform: bool,
    pub button: Option<Button>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cursor {
    #[default]
    Arrow,
    Hand,
    Text,
    Cross,
    Grab,
    Grabbing,
    NotAllowed,
    ResizeColumn,
    ResizeRow,
    Hidden,
}

/// Write one message and send it off.
pub fn send(to: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// The messages that come in, until the other side is gone. A line that is no message is an error, and the ones after
/// it still come.
pub fn receive<T: DeserializeOwned>(from: impl BufRead) -> impl Iterator<Item = io::Result<T>> {
    from.lines().map(|line| Ok(serde_json::from_str(&line?)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_arrive_as_they_were_sent() {
        let asks = [
            Ask::Open {
                page: PageId(7),
                address: "file:///page.html".into(),
                view: View {
                    width: 800,
                    height: 600,
                    scale: 2.,
                },
            },
            Ask::Page {
                page: PageId(7),
                ask: PageAsk::Compose {
                    text: "に\nほ".into(),
                    selected: (1, 2),
                },
            },
            Ask::Page {
                page: PageId(7),
                ask: PageAsk::PictureRead {
                    buffer: Buffer { set: 3, index: 1 },
                },
            },
            Ask::Quit,
        ];
        let mut sent = Vec::new();
        for ask in &asks {
            send(&mut sent, ask).unwrap();
        }
        assert_eq!(
            sent.iter().filter(|byte| **byte == b'\n').count(),
            asks.len()
        );
        let received: Vec<Ask> = receive(sent.as_slice()).map(Result::unwrap).collect();
        assert_eq!(received, asks);
    }

    #[test]
    fn a_broken_line_does_not_stop_the_next_one() {
        let received: Vec<_> = receive::<Tell>(&b"noise\n{\"type\":\"noSandbox\"}\n"[..]).collect();
        assert!(received[0].is_err());
        assert_eq!(received[1].as_ref().unwrap(), &Tell::NoSandbox);
    }

    #[test]
    fn the_kind_of_memory_is_told() {
        for memory in [
            Memory::Files {
                files: vec!["/memory/one".into()],
            },
            Memory::Surfaces { count: 4 },
        ] {
            let told = Tell::Page {
                page: PageId(1),
                tell: PageTell::Buffers {
                    memory,
                    width_pixels: 20,
                    height_pixels: 10,
                },
            };
            let mut sent = Vec::new();
            send(&mut sent, &told).unwrap();
            assert_eq!(
                receive::<Tell>(sent.as_slice()).next().unwrap().unwrap(),
                told
            );
        }
    }

    #[test]
    fn a_failed_script_keeps_its_reason() {
        let told = Tell::Page {
            page: PageId(2),
            tell: PageTell::Result {
                id: ScriptId(4),
                result: Err("no such name".into()),
            },
        };
        let mut sent = Vec::new();
        send(&mut sent, &told).unwrap();
        assert_eq!(
            receive::<Tell>(sent.as_slice()).next().unwrap().unwrap(),
            told
        );
    }
}
