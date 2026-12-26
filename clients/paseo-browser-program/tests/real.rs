//! Tabs with the real program and pages from this machine. `browser/build.mjs --test` runs these.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread::{sleep, spawn};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use paseo_browser::{Browser, BrowserId, Browsers, Drawing, Heard, Icons, Pages, Running, Told};
use paseo_browser_link::{PageAsk, View};
use paseo_browser_program::Program;

const VIEW: View = View {
    width: 200,
    height: 100,
    scale: 1.,
};

struct Tab {
    pages: Pages,
    told: Receiver<Told>,
    id: BrowserId,
    pictures: usize,
    data: PathBuf,
}

impl Tab {
    fn at(name: &str, address: &str) -> Self {
        let path = std::env::var_os("PASEO_BROWSER_HOST").expect("the path of the program");
        // Chromium's programs wait for a folder on an external disk until the person has allowed it.
        let all = if cfg!(target_os = "macos") {
            std::env::temp_dir()
        } else {
            env!("CARGO_TARGET_TMPDIR").into()
        };
        let data = all.join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let (program, told) = Program::start(Path::new(&path), &data).unwrap();
        let (mut pages, id) = (
            Pages::new(Browsers::default(), Icons::default()),
            BrowserId("tab".into()),
        );
        pages.add(Browser::new(id.clone(), Some(address), 0));
        pages.runs(Running::Yes(Box::new(program)));
        pages.show(&id, VIEW);
        Self {
            pages,
            told,
            id,
            pictures: 0,
            data,
        }
    }

    fn becomes(&mut self, what: &str, right: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !right(self) {
            assert!(
                Instant::now() < end,
                "{what} did not come: {:?}",
                self.now()
            );
            let Ok(told) = self.told.try_recv() else {
                assert!(!self.told.is_closed(), "the program is gone");
                sleep(Duration::from_millis(5));
                continue;
            };
            if let Heard::Drawing(id, Drawing::Picture(buffer)) = self.pages.hear(told) {
                self.pictures += 1;
                self.pages.ask(&id, PageAsk::PictureRead { buffer });
            }
        }
    }

    fn now(&self) -> &Browser {
        self.pages.browsers().get(&self.id).unwrap()
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

fn serve(listener: TcpListener) {
    spawn(move || {
        for mut connection in listener.incoming().flatten() {
            let _ = connection.read(&mut [0; 4096]);
            let page = "<!doctype html><title>There</title><body style='background:#080'>";
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close";
            let _ = write!(
                connection,
                "{head}\r\nContent-Length: {}\r\n\r\n{page}",
                page.len()
            );
        }
    });
}

#[test]
#[ignore = "needs the program with Chromium"]
fn a_page_that_failed_comes_back_when_its_server_does() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    drop(listener);
    let mut tab = Tab::at("comes-back", &at.to_string());
    let error = format!("ERR_CONNECTION_REFUSED: http://{at}/");
    tab.becomes("the failure", |tab| {
        tab.now().error.as_ref() == Some(&error)
    });
    tab.becomes("the end", |tab| !tab.now().is_loading);
    assert!(!tab.pages.is_shown(&tab.id));
    serve(TcpListener::bind(at).unwrap());
    tab.pages.refresh(&tab.id.clone());
    tab.becomes("the page", |tab| {
        tab.now().label() == "There" && tab.pages.is_shown(&tab.id)
    });
    assert_eq!(tab.now().error, None);
    let before = tab.pictures;
    tab.becomes("its picture", |tab| tab.pictures > before);
}

#[test]
#[ignore = "needs the program with Chromium"]
fn a_page_that_crashed_comes_back() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap().to_string();
    serve(listener);
    let mut tab = Tab::at("crashes", &at);
    let id = tab.id.clone();
    tab.becomes("the page", |tab| {
        tab.now().label() == "There" && !tab.now().is_loading
    });
    tab.pages.ask(
        &id,
        PageAsk::Load {
            address: "chrome://crash".into(),
        },
    );
    tab.becomes("the crash", |tab| tab.now().error.is_some());
    assert!(!tab.pages.is_shown(&id));
    tab.pages.refresh(&id);
    tab.becomes("the page again", |tab| {
        tab.pages.is_shown(&tab.id) && !tab.now().is_loading
    });
    assert_eq!(tab.now().error, None);
}
