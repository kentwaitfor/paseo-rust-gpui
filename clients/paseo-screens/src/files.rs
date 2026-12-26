//! Files on their way into a terminal. A program there can't get a file, only the path at which the
//! daemon keeps it.

use std::collections::VecDeque;
use std::path::PathBuf;

use gpui::{App, Image, ImageFormat, Task};
use paseo_client::upload::{File, LARGEST_FILE};
use paseo_terminal::paste::plain_name;
use paseo_ui::toast::{self, Toast};

use crate::attach::read_file;
use crate::names;

/// A file, or why there is none.
pub(crate) type Read = Task<Result<File, String>>;

/// They go one after the other, in the order in which the user pasted or dropped them.
#[derive(Default)]
pub(crate) struct Files {
    waiting: VecDeque<Read>,
    /// What is done for the one whose turn it is.
    at_work: Option<Task<()>>,
    says: Option<toast::Id>,
}

impl Files {
    pub fn add(&mut self, file: Read) {
        self.waiting.push_back(file);
    }

    /// The file whose turn it is, unless another one is still on its way.
    pub fn next(&mut self) -> Option<Read> {
        match self.at_work {
            Some(_) => None,
            None => self.waiting.pop_front(),
        }
    }

    /// The file that [`Self::next`] gave is read and sent for as long as this task is there.
    pub fn wait_for(&mut self, task: Task<()>) {
        self.at_work = Some(task);
    }

    /// The file as it is to go to the daemon now, or why it can't.
    pub fn send(&mut self, file: File, cx: &mut App) -> Result<File, String> {
        if file.bytes.len() > LARGEST_FILE {
            return Err(format!("{} is too large (max 50MB)", file.name));
        }
        let says = Toast::new("Uploading file…").stays_on();
        self.says = Some(toast::show(says.named(names::FILE_UPLOADING), cx));
        let name = plain_name(&file.name);
        Ok(File { name, ..file })
    }

    /// It arrived, or failed.
    pub fn sent(&mut self, cx: &mut App) {
        self.at_work = None;
        if let Some(says) = self.says.take() {
            toast::dismiss(says, cx);
        }
    }

    /// Whether there were any.
    pub fn cancel(&mut self, cx: &mut App) -> bool {
        let were_any = self.at_work.is_some() || !self.waiting.is_empty();
        self.waiting.clear();
        self.sent(cx);
        were_any
    }
}

pub(crate) fn say_failed(why: &str, cx: &mut App) {
    toast::show(Toast::error(format!("Failed to paste file: {why}")), cx);
}

/// A picture from the clipboard, with the name that a browser gives it.
pub(crate) fn pasted(image: &Image) -> File {
    let name = if cfg!(target_os = "macos") {
        "image"
    } else {
        "clipboard"
    };
    let extension = match image.format {
        ImageFormat::Jpeg => "jpg",
        other => other.extension(),
    };
    File {
        name: format!("{name}.{extension}"),
        mime: image.format.mime_type().into(),
        bytes: image.bytes.as_slice().into(),
    }
}

/// A file of this device.
pub(crate) fn dropped(path: PathBuf, cx: &App) -> Read {
    let executor = cx.background_executor();
    executor.spawn(async move { read_file(&path).map_err(|why| why.to_string()) })
}
