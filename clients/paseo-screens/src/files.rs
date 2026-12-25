//! Files on their way into a terminal. A program there can't get a file, only the path at which the
//! daemon keeps it.

use std::collections::VecDeque;

use gpui::{App, Image, ImageFormat, Task};
use paseo_client::upload::{File, LARGEST_FILE};
use paseo_terminal::paste::plain_name;
use paseo_ui::toast::{self, Toast};

use crate::names;

/// They go one after the other, in the order in which the user pasted them.
#[derive(Default)]
pub(crate) struct Files {
    waiting: VecDeque<File>,
    sending: Option<Sending>,
}

struct Sending {
    says: toast::Id,
    _task: Option<Task<()>>,
}

impl Files {
    pub fn add(&mut self, file: File) {
        self.waiting.push_back(file);
    }

    /// The file to send now, if none is on its way.
    pub fn next(&mut self, cx: &mut App) -> Option<File> {
        if self.sending.is_some() {
            return None;
        }
        while let Some(file) = self.waiting.pop_front() {
            if file.bytes.len() > LARGEST_FILE {
                say_failed(&format!("{} is too large (max 50MB)", file.name), cx);
                continue;
            }
            let says = Toast::new("Uploading file…").stays_on();
            let says = toast::show(says.named(names::FILE_UPLOADING), cx);
            self.sending = Some(Sending { says, _task: None });
            let name = plain_name(&file.name);
            return Some(File { name, ..file });
        }
        None
    }

    /// The file that [`Self::next`] gave is sent for as long as this task is there.
    pub fn wait_for(&mut self, task: Task<()>) {
        if let Some(sending) = &mut self.sending {
            sending._task = Some(task);
        }
    }

    /// It arrived, or failed.
    pub fn sent(&mut self, cx: &mut App) {
        if let Some(sending) = self.sending.take() {
            toast::dismiss(sending.says, cx);
        }
    }

    /// Whether there were any.
    pub fn cancel(&mut self, cx: &mut App) -> bool {
        let were_any = self.sending.is_some() || !self.waiting.is_empty();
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
