//! What a window and the program that runs the browser say to each other.
//!
//! Each message is one line of JSON. The window writes to the standard input of the browser's program and reads from
//! its standard output. Pictures are too large for that: the browser's program writes them into files that both
//! sides map into their memory, and a message says which one is ready.
//!
//! All places and sizes are in the page's own units, unless a name says `pixels`.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// What the window asks of the browser.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Ask {
    /// Show a page. Comes first and only once.
    Open {
        address: String,
        view: View,
        pictures: PictureWay,
    },
    /// The view got another size or moved to a screen with another scale.
    Resize {
        view: View,
    },
    Load {
        address: String,
    },
    Reload,
    Back,
    Forward,
    /// The window has read this picture, and its buffer is free again.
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
    /// Run a script in the page. [`Tell::Result`] brings what it gives, and waits for a promise.
    Run {
        id: u32,
        script: String,
    },
    /// Leave, and end all of the browser's programs.
    Quit,
}

/// How pictures get to the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PictureWay {
    /// In files that both sides map. [`Tell::Buffers`] names them and [`Tell::Picture`] says when one is ready.
    Files,
    /// On a Mac: as `IOSurface`s through the Mach port of this name, which the window has opened. The surfaces know
    /// themselves whether somebody still shows them, so none of the messages about pictures are sent.
    Port { name: String },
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

/// What the browser tells the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Tell {
    /// The browser runs.
    Ready {
        version: String,
    },
    /// Buffers for pictures were made. Those from before are gone once the window has let go of them.
    Buffers {
        files: Vec<PathBuf>,
        width_pixels: u32,
        height_pixels: u32,
    },
    /// A picture is ready: BGRA, line after line, without gaps. `changed` is what differs from the last one.
    Picture {
        buffer: Buffer,
        changed: PixelArea,
    },
    Cursor {
        cursor: Cursor,
    },
    Address {
        address: String,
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
        id: u32,
        result: Result<serde_json::Value, String>,
    },
    /// The program that draws the page ended. The browser itself still runs, and `Reload` starts a new one.
    PageCrashed {
        reason: String,
    },
    /// The page asked for a window of its own.
    WantsPage {
        address: String,
    },
}

/// The number of a buffer for pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Buffer {
    /// Goes up each time the buffers are made anew, so that a late answer does not free a new one.
    pub set: u32,
    pub index: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub width: u32,
    pub height: u32,
    /// Pixels for each unit.
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelArea {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl PixelArea {
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// The smallest area that holds both.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Self {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }

    /// The part of it inside a picture of this size.
    pub fn within(self, width: u32, height: u32) -> Self {
        let (x, y) = (self.x.min(width), self.y.min(height));
        Self {
            x,
            y,
            width: self.width.min(width - x),
            height: self.height.min(height - y),
        }
    }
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
                address: "file:///page.html".into(),
                view: View {
                    width: 800,
                    height: 600,
                    scale: 2.,
                },
                pictures: PictureWay::Port {
                    name: "pictures".into(),
                },
            },
            Ask::Compose {
                text: "に\nほ".into(),
                selected: (1, 2),
            },
            Ask::PictureRead {
                buffer: Buffer { set: 3, index: 1 },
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
        let received: Vec<_> =
            receive::<Tell>(&b"noise\n{\"type\":\"title\",\"title\":\"a\"}\n"[..]).collect();
        assert!(received[0].is_err());
        assert_eq!(
            received[1].as_ref().unwrap(),
            &Tell::Title { title: "a".into() }
        );
    }

    #[test]
    fn a_failed_script_keeps_its_reason() {
        let told = Tell::Result {
            id: 4,
            result: Err("no such name".into()),
        };
        let mut sent = Vec::new();
        send(&mut sent, &told).unwrap();
        assert_eq!(
            receive::<Tell>(sent.as_slice()).next().unwrap().unwrap(),
            told
        );
    }

    #[test]
    fn areas_unite_and_stay_inside() {
        let area = PixelArea {
            x: 10,
            y: 10,
            width: 5,
            height: 5,
        };
        let other = PixelArea {
            x: 2,
            y: 12,
            width: 3,
            height: 90,
        };
        assert_eq!(area.union(PixelArea::default()), area);
        assert_eq!(
            area.union(other),
            PixelArea {
                x: 2,
                y: 10,
                width: 13,
                height: 92
            }
        );
        assert_eq!(
            area.union(other).within(8, 50),
            PixelArea {
                x: 2,
                y: 10,
                width: 6,
                height: 40
            }
        );
    }
}
