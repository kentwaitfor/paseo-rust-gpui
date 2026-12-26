//! What pages wait for: an answer to a message, or files.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::raw::c_int;
use std::path::PathBuf;
use std::rc::Rc;

use cef::*;
use paseo_browser_link::{FileWish, Message, PageTell, QuestionId};

use crate::page::Page;
use crate::tell::text;

/// The open questions of one page.
#[derive(Default)]
pub struct Questions {
    last: Cell<u32>,
    open: RefCell<BTreeMap<QuestionId, Question>>,
    downloads: RefCell<BTreeMap<u32, DownloadItemCallback>>,
}

enum Question {
    Message(JsdialogCallback),
    Files(FileDialogCallback),
    Download {
        number: u32,
        callback: BeforeDownloadCallback,
    },
}

impl Questions {
    fn add(&self, question: Question) -> QuestionId {
        self.last.set(self.last.get() + 1);
        let id = QuestionId(self.last.get());
        self.open.borrow_mut().insert(id, question);
        id
    }

    fn take(&self, id: QuestionId) -> Option<Question> {
        self.open.borrow_mut().remove(&id)
    }

    pub fn answer(&self, id: QuestionId, yes: bool) {
        if let Some(Question::Message(callback)) = self.take(id) {
            callback.cont(yes.into(), None);
        }
    }

    pub fn give(&self, id: QuestionId, files: &[PathBuf]) {
        match (self.take(id), files.first()) {
            (Some(Question::Files(callback)), None) => callback.cancel(),
            (Some(Question::Files(callback)), Some(_)) => {
                let mut paths = CefStringList::new();
                for file in files {
                    paths.append(&file.to_string_lossy());
                }
                callback.cont(Some(&mut paths));
            }
            (Some(Question::Download { callback, .. }), Some(file)) => {
                callback.cont(Some(&file.to_string_lossy().as_ref().into()), 0);
            }
            (Some(Question::Download { number, .. }), None) => {
                let download = self.downloads.borrow_mut().remove(&number);
                if let Some(download) = download {
                    download.cancel();
                }
            }
            _ => {}
        }
    }

    /// The page lets go of its messages. Gives whether there was one.
    fn forget_messages(&self) -> bool {
        let mut open = self.open.borrow_mut();
        let before = open.len();
        open.retain(|_, question| !matches!(question, Question::Message(_)));
        open.len() < before
    }

    /// Lets go of Chromium's things when the page closes.
    pub fn close(&self) {
        self.open.take();
        self.downloads.take();
    }
}

wrap_jsdialog_handler! {
    pub struct Dialogs {
        page: Rc<Page>,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            _origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            _default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            suppress_message: Option<&mut c_int>,
        ) -> c_int {
            // Electron, and so Paseo, has no `prompt`: a page gets no answer at once.
            let (false, Some(callback)) = (dialog_type == JsdialogType::PROMPT, callback) else {
                if let Some(suppress) = suppress_message {
                    *suppress = 1;
                }
                return 0;
            };
            let question = self.page.questions.add(Question::Message(callback.clone()));
            let message = Message { text: text(message_text), asks: dialog_type == JsdialogType::CONFIRM };
            self.page.tell(PageTell::Says { question, message });
            1
        }

        fn on_before_unload_dialog(
            &self,
            _browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            _is_reload: c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> c_int {
            // Electron asks nobody, and the page stays. Closing its tab does not ask the page.
            if let Some(callback) = callback {
                callback.cont(0, None);
            }
            1
        }

        fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
            if self.page.questions.forget_messages() {
                self.page.tell(PageTell::SaysNoMore);
            }
        }
    }
}

wrap_dialog_handler! {
    pub struct FileDialogs {
        page: Rc<Page>,
    }

    impl DialogHandler {
        fn on_file_dialog(
            &self,
            _browser: Option<&mut Browser>,
            mode: FileDialogMode,
            _title: Option<&CefString>,
            default_file_path: Option<&CefString>,
            _accept_filters: Option<&mut CefStringList>,
            _accept_extensions: Option<&mut CefStringList>,
            _accept_descriptions: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> c_int {
            let Some(callback) = callback else { return 0 };
            let wish = match mode {
                FileDialogMode::OPEN_MULTIPLE => FileWish::Several,
                FileDialogMode::OPEN_FOLDER => FileWish::Folder,
                FileDialogMode::SAVE => FileWish::Save { name: text(default_file_path) },
                _ => FileWish::One,
            };
            let question = self.page.questions.add(Question::Files(callback.clone()));
            self.page.tell(PageTell::WantsFiles { question, wish });
            1
        }
    }
}

wrap_download_handler! {
    pub struct Downloads {
        page: Rc<Page>,
    }

    impl DownloadHandler {
        fn can_download(&self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _request_method: Option<&CefString>) -> c_int {
            1
        }

        fn on_before_download(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> c_int {
            let (Some(item), Some(callback)) = (download_item, callback) else { return 0 };
            let wait = Question::Download { number: item.id(), callback: callback.clone() };
            let question = self.page.questions.add(wait);
            self.page.tell(PageTell::WantsFiles { question, wish: FileWish::Save { name: text(suggested_name) } });
            1
        }

        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else { return };
            let mut downloads = self.page.questions.downloads.borrow_mut();
            if item.is_in_progress() == 0 {
                downloads.remove(&item.id());
            } else if let Some(callback) = callback {
                downloads.insert(item.id(), callback.clone());
            }
        }
    }
}
