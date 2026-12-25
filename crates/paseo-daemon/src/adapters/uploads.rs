//! Files that clients send, in a folder of their own for each.

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use base64::prelude::BASE64_STANDARD;
use paseo_core::agents::{Picture, Prompt};
use paseo_core::pictures::{self, Fit};
use rustix::fs::OFlags;
use serde_json::{Value, json};
use uuid::Uuid;

use super::files::{private_folder, write_private};
use super::shrink::shrink;

/// The largest picture that is read, in bytes.
const LARGEST: u64 = 50 * 1024 * 1024;
const MOST: usize = 100;
/// How long a file's name can be on most disks, in bytes.
const LONGEST_NAME: usize = 255;

/// The smaller copy of a picture, beside it.
const SMALL: &str = ".small";

/// Reads base64 with or without its last `=`.
const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

#[derive(Debug, Clone, thiserror::Error)]
pub enum UploadError {
    #[error("Uploaded image path is outside the uploads directory.")]
    Outside,
    #[error("Uploaded image not found: {0}")]
    Missing(String),
    #[error("Uploaded image path is not a regular file.")]
    NoFile,
    #[error("Uploaded image exceeds the {LARGEST} byte limit ({0} bytes).")]
    TooLarge(u64),
    #[error("Prompt carries {0} images, more than the limit of {MOST}")]
    TooMany(usize),
    #[error("An image is not in base64")]
    NoImage,
    #[error("Could not process a {0} attachment that is over the provider's limits")]
    NotRead(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Disk(String),
}

impl From<io::Error> for UploadError {
    fn from(error: io::Error) -> Self {
        Self::Disk(error.to_string())
    }
}

/// A message as a client sends it.
#[derive(Debug, Clone, Default)]
pub struct Words {
    pub text: String,
    /// Kind and base64 of each.
    pub pictures: Vec<(String, String)>,
    pub attached: Vec<Value>,
}

impl Words {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.pictures.is_empty() && self.attached.is_empty()
    }
}

impl From<&str> for Words {
    fn from(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

/// A message with its pictures read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Content {
    pub text: String,
    pub prompt: Prompt,
    /// What a message saves while it waits. Pictures are named here, not held.
    pub attached: Vec<Value>,
    /// The pictures as the conversation shows them.
    pub pictures: Vec<Value>,
    /// How many of the pictures came with the message and not as an upload. They are the first.
    pub inline: usize,
}

pub struct Uploads {
    folder: PathBuf,
}

impl Uploads {
    pub fn new(home: &Path) -> Self {
        Self {
            folder: home.join("uploads"),
        }
    }

    /// Reads the pictures of a message. Those that came in it are saved first, so that the
    /// conversation can name a file.
    pub fn read(&self, words: Words) -> Result<Content, UploadError> {
        let Words {
            text,
            pictures: sent,
            attached: others,
        } = words;
        let inline = sent.len();
        let mut attached = Vec::with_capacity(inline + others.len());
        for (mime, data) in &sent {
            attached.push(self.save(mime, data)?);
        }
        attached.extend(others);
        let is_picture = |one: &&Value| one["type"] == "uploaded_file" && one["role"] == "image";
        let (found, others): (Vec<_>, Vec<_>) = attached.iter().partition(is_picture);
        if found.len() > MOST {
            return Err(UploadError::TooMany(found.len()));
        }
        let mut pictures = vec![];
        let mut shown = vec![];
        for one in found {
            let (picture, about) = self.picture(one)?;
            pictures.push(picture);
            shown.push(about);
        }
        let prompt = Prompt::new(&text, pictures, others.into_iter().cloned().collect());
        Ok(Content {
            text,
            prompt,
            attached,
            pictures: shown,
            inline,
        })
    }

    fn save(&self, mime: &str, data: &str) -> Result<Value, UploadError> {
        let bytes = LENIENT.decode(data).map_err(|_| UploadError::NoImage)?;
        let kind = mime.split('/').nth(1).unwrap_or_default();
        let kind: String = kind.chars().filter(char::is_ascii_alphanumeric).collect();
        let kind = if kind.is_empty() { "bin" } else { &kind };
        let name = format!("image.{kind}");
        let mut upload = self.begin(&name, mime, bytes.len() as u64);
        upload.open()?;
        upload.add(&bytes)?;
        let mut saved = upload.finish()?;
        saved["role"] = "image".into();
        Ok(saved)
    }

    /// Reads a picture for the provider, and says what the conversation shows of it.
    fn picture(&self, attached: &Value) -> Result<(Picture, Value), UploadError> {
        let word = |name: &str| attached[name].as_str().unwrap_or_default();
        let path = self.inside(word("path").trim(), word("fileName"))?;
        let file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(OFlags::NOFOLLOW.bits().cast_signed())
            .open(&path)?;
        let about = file.metadata()?;
        if !about.is_file() {
            return Err(UploadError::NoFile);
        }
        if about.len() > LARGEST {
            return Err(UploadError::TooLarge(about.len()));
        }
        let mut bytes = vec![];
        file.take(LARGEST).read_to_end(&mut bytes)?;
        let mime = pictures::mime(&bytes).unwrap_or_else(|| word("mimeType"));
        let shown = json!({
            "id": attached["id"],
            "fileName": attached["fileName"],
            "mimeType": mime,
            "size": bytes.len(),
            "path": path.to_string_lossy(),
        });
        let (bytes, mime, path) = match pictures::fit(&bytes, mime).map_err(UploadError::Refused)? {
            Fit::AsItIs => (bytes, mime, path),
            Fit::TooLarge { width, height } => {
                let (small, mime) = shrink(&bytes).map_err(|error| {
                    tracing::warn!(%error, "a picture cannot be made smaller");
                    UploadError::NotRead(format!("{width}x{height} {mime}"))
                })?;
                // Some providers read the file and not the message.
                let kind = mime.trim_start_matches("image/");
                let path = path.with_file_name(format!("{SMALL}.{kind}"));
                write_private(&path, &small)?;
                (small, mime, path)
            }
        };
        let picture = Picture {
            mime: mime.into(),
            data: BASE64_STANDARD.encode(&bytes).into(),
            path: path.to_string_lossy().into_owned(),
        };
        Ok((picture, shown))
    }

    /// Follows the links of a path that a client named. It has to end in this folder.
    fn inside(&self, path: &str, name: &str) -> Result<PathBuf, UploadError> {
        let folder = fs::canonicalize(&self.folder).map_err(|_| UploadError::Outside)?;
        if path.is_empty() {
            return Err(UploadError::Outside);
        }
        let real = fs::canonicalize(path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => {
                UploadError::Missing(name.into())
            }
            _ => error.into(),
        })?;
        if real == folder || !real.starts_with(&folder) {
            return Err(UploadError::Outside);
        }
        Ok(real)
    }

    /// Begins to take a file that a client sends in pieces.
    pub fn begin(&self, name: &str, mime: &str, size: u64) -> Upload {
        let id = format!("upload_{}", Uuid::new_v4());
        Upload {
            folder: self.folder.join(&id),
            home: self.folder.clone(),
            id,
            name: plain_name(name),
            mime: mime.into(),
            size,
            got: 0,
            has_begun: false,
            is_whole: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PieceError {
    #[error("Upload begin frame repeated.")]
    Twice,
    #[error("Upload chunks arrived before file begin.")]
    Early,
    #[error("Upload ended before file begin.")]
    NeverBegan,
    #[error("Upload exceeded declared size: expected {0}, received {1}.")]
    TooMuch(u64, u64),
    #[error("Upload size mismatch: expected {0}, received {1}.")]
    TooLittle(u64, u64),
    #[error("Uploaded file is missing on disk.")]
    Gone,
    #[error("Uploaded file is not a regular file.")]
    NoFile,
    #[error("Uploaded file size mismatch: expected {0}, found {1} on disk.")]
    Changed(u64, u64),
    #[error("{0}")]
    Disk(#[from] io::Error),
}

impl From<PieceError> for UploadError {
    fn from(error: PieceError) -> Self {
        Self::Disk(error.to_string())
    }
}

/// A file on its way. Without its end, nothing of it stays.
pub struct Upload {
    home: PathBuf,
    folder: PathBuf,
    id: String,
    name: String,
    mime: String,
    size: u64,
    got: u64,
    has_begun: bool,
    is_whole: bool,
}

impl Upload {
    pub fn open(&mut self) -> Result<(), PieceError> {
        if self.has_begun {
            return Err(PieceError::Twice);
        }
        private_folder(&self.home)?;
        private_folder(&self.folder)?;
        self.has_begun = true;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(self.path())?;
        Ok(())
    }

    pub fn add(&mut self, bytes: &[u8]) -> Result<(), PieceError> {
        if !self.has_begun {
            return Err(PieceError::Early);
        }
        let got = self.got + bytes.len() as u64;
        if got > self.size {
            return Err(PieceError::TooMuch(self.size, got));
        }
        // By its name each time, as Paseo does. Somebody may have changed the file in between.
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(self.path())?;
        io::Write::write_all(&mut file, bytes)?;
        self.got = got;
        Ok(())
    }

    /// What a message says to name the file.
    pub fn finish(mut self) -> Result<Value, PieceError> {
        if !self.has_begun {
            return Err(PieceError::NeverBegan);
        }
        if self.got != self.size {
            return Err(PieceError::TooLittle(self.size, self.got));
        }
        // The answer is about this path, and not about what a link there names.
        let there = fs::symlink_metadata(self.path()).map_err(|_| PieceError::Gone)?;
        if !there.is_file() {
            return Err(PieceError::NoFile);
        }
        if there.len() != self.size {
            return Err(PieceError::Changed(self.size, there.len()));
        }
        self.is_whole = true;
        Ok(json!({
            "type": "uploaded_file",
            "id": self.id,
            "fileName": self.name,
            "mimeType": self.mime,
            "size": self.size,
            "path": self.path().to_string_lossy(),
        }))
    }

    fn path(&self) -> PathBuf {
        self.folder.join(&self.name)
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        if self.has_begun && !self.is_whole {
            // The folder has a new random name, so nothing else is in it.
            let _ = fs::remove_dir_all(&self.folder);
        }
    }
}

/// The name of a file without what some disks cannot hold.
fn plain_name(asked: &str) -> String {
    let last = asked.trim_end_matches('/').rsplit('/').next();
    let allowed = |letter: char| match letter {
        '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
        letter if letter.is_control() => '_',
        letter => letter,
    };
    let name: String = last.unwrap_or_default().chars().map(allowed).collect();
    let name = match name.trim() {
        "" | "." | ".." => "upload",
        name => name,
    };
    if name.len() <= LONGEST_NAME {
        return name.into();
    }
    // A dot at the start begins no extension.
    let dot = name.rfind('.').filter(|&at| at > 0);
    let (stem, end) = name.split_at(dot.unwrap_or(name.len()));
    let (stem, end) = match end.len() < LONGEST_NAME {
        true => (stem, end),
        false => (name, ""),
    };
    let stem = &stem[..stem.floor_char_boundary(LONGEST_NAME - end.len())];
    format!("{stem}{end}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx\
                       0gAAAABJRU5ErkJggg==";

    #[test]
    fn a_file_comes_in_pieces_or_not_at_all() {
        let folder = TestFolder::new();
        let uploads = Uploads::new(&folder.0);
        let mut upload = uploads.begin("a/b?.txt", "text/plain", 5);
        assert!(matches!(upload.add(b"x"), Err(PieceError::Early)));
        upload.open().unwrap();
        upload.add(b"hel").unwrap();
        upload.add(b"lo").unwrap();
        assert!(matches!(upload.add(b"!"), Err(PieceError::TooMuch(5, 6))));
        let saved = upload.finish().unwrap();
        assert_eq!(saved["fileName"], "b_.txt");
        let path = saved["path"].as_str().unwrap();
        assert_eq!(fs::read(path).unwrap(), b"hello");

        let mut short = uploads.begin("c", "text/plain", 5);
        short.open().unwrap();
        assert!(matches!(short.finish(), Err(PieceError::TooLittle(5, 0))));
        let mut lost = uploads.begin("d", "text/plain", 5);
        lost.open().unwrap();
        drop(lost);
        assert_eq!(fs::read_dir(folder.0.join("uploads")).unwrap().count(), 1);
    }

    #[test]
    fn a_file_that_changed_on_the_disk_is_refused() {
        let folder = TestFolder::new();
        let uploads = Uploads::new(&folder.0);
        let changed = |change: fn(&Path)| {
            let mut upload = uploads.begin("a", "text/plain", 5);
            upload.open().unwrap();
            upload.add(b"hello").unwrap();
            change(&upload.path());
            upload.finish().unwrap_err()
        };
        let gone = changed(|path| fs::remove_file(path).unwrap());
        assert!(matches!(gone, PieceError::Gone));
        let short = changed(|path| fs::write(path, "he").unwrap());
        assert!(matches!(short, PieceError::Changed(5, 2)));
        let a_folder = changed(|path| {
            fs::remove_file(path).unwrap();
            fs::create_dir(path).unwrap();
        });
        assert!(matches!(a_folder, PieceError::NoFile));
        assert_eq!(fs::read_dir(folder.0.join("uploads")).unwrap().count(), 0);
    }

    #[test]
    fn a_picture_is_saved_and_read_again() {
        let folder = TestFolder::new();
        let uploads = Uploads::new(&folder.0);
        let first = uploads.read(Words {
            text: " look ".into(),
            pictures: vec![("image/jpeg".into(), PNG.into())],
            attached: vec![],
        });
        let first = first.unwrap();
        assert_eq!((&*first.prompt.typed(), first.inline), ("look", 1));
        assert_eq!(first.attached[0]["fileName"], "image.jpeg");
        assert_eq!(first.pictures[0]["mimeType"], "image/png");
        assert_eq!(first.prompt.plain()[1]["data"], PNG);

        let again = uploads.read(Words {
            text: "look".into(),
            pictures: vec![],
            attached: first.attached.clone(),
        });
        assert_eq!(again.unwrap().pictures, first.pictures);
        let read = |path: &str| {
            let mut other = first.attached[0].clone();
            other["path"] = path.into();
            let words = Words {
                attached: vec![other],
                ..Words::default()
            };
            uploads.read(words).unwrap_err().to_string()
        };
        fs::write(folder.0.join("secret"), "x").unwrap();
        let outside = "Uploaded image path is outside the uploads directory.";
        let path = |name: &str| folder.0.join(name).to_string_lossy().into_owned();
        for name in ["secret", "uploads", "uploads/../secret"] {
            assert_eq!(read(&path(name)), outside);
        }
        assert_eq!(
            read(&path("uploads/none")),
            "Uploaded image not found: image.jpeg"
        );
    }

    #[test]
    fn a_provider_gets_a_smaller_copy_and_the_user_sees_the_first() {
        let folder = TestFolder::new();
        let mut large = std::io::Cursor::new(vec![]);
        image::DynamicImage::new_rgb8(2500, 10)
            .write_to(&mut large, image::ImageFormat::Png)
            .unwrap();
        let large = large.into_inner();
        let words = Words {
            pictures: vec![("image/png".into(), BASE64_STANDARD.encode(&large))],
            ..Words::default()
        };
        let content = Uploads::new(&folder.0).read(words).unwrap();
        assert_eq!(content.pictures[0]["size"], large.len());
        let [paseo_core::agents::Block::Picture(picture)] = &*content.prompt.blocks else {
            panic!("one picture");
        };
        assert_ne!(content.pictures[0]["path"], *picture.path);
        let small = fs::read(&picture.path).unwrap();
        assert_eq!(BASE64_STANDARD.encode(&small), *picture.data);
        assert_eq!(image::load_from_memory(&small).unwrap().width(), 2000);
    }

    #[test]
    fn a_name_fits_on_every_disk() {
        let long = format!("{}é.png", "a".repeat(250));
        for (asked, name) in [
            ("a.txt", "a.txt"),
            ("../..", "upload"),
            ("a/ b:c .md/", "b_c .md"),
            ("", "upload"),
            ("tab\there", "tab_here"),
            (&long, &format!("{}.png", "a".repeat(250))),
        ] {
            assert_eq!(plain_name(asked), name);
        }
        assert_eq!(plain_name(&"é".repeat(200)).len(), 254);
    }
}
