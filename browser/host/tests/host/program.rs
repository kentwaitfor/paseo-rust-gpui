//! Starts the program, talks to it as the app does, and gives it pages from this machine.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::{panicking, sleep, spawn};
use std::time::{Duration, Instant};

use paseo_browser_link::{
    Ask, Buffer, Memory, PageAsk, PageId, PageTell, ScriptId, Tell, View, receive, send,
};
use serde_json::Value;

const LONG: Duration = Duration::from_secs(30);

pub const VIEW: View = View {
    width: 400,
    height: 300,
    scale: 1.,
};

/// The program, with Chromium's files beside it and the right to a sandbox.
pub fn path() -> PathBuf {
    std::env::var_os("PASEO_BROWSER_HOST")
        .expect("Run these tests with `node browser/build.mjs --test`.")
        .into()
}

/// An empty folder of its own for each test.
pub fn folder() -> PathBuf {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    // Chromium's programs wait forever for a folder on an external disk, because a Mac asks the person first.
    let all = if cfg!(target_os = "macos") {
        std::env::temp_dir()
    } else {
        env!("CARGO_TARGET_TMPDIR").into()
    };
    let folder = all.join(format!("host-{}-{number}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    folder
}

pub struct Program {
    pub child: Child,
    pub data: PathBuf,
    input: Option<ChildStdin>,
    told: Receiver<Tell>,
    /// What came while something else was waited for.
    kept: Vec<Tell>,
    /// The picture that was read last, for each page.
    pub pictures: Vec<(PageId, Picture)>,
    files: Vec<(PageId, Vec<PathBuf>, u32, u32)>,
    #[cfg(target_os = "macos")]
    surfaces: Surfaces,
    scripts: u32,
}

#[cfg(target_os = "macos")]
struct Surfaces {
    inbox: paseo_browser_surfaces::Inbox,
    of_pages: Vec<(PageId, u32, Vec<paseo_browser_surfaces::Surface>)>,
}

#[derive(Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    bytes: Vec<u8>,
}

impl Picture {
    /// Red, green and blue.
    pub fn at(&self, x: u32, y: u32) -> [u8; 3] {
        let start = (y * self.width + x) as usize * 4;
        [
            self.bytes[start + 2],
            self.bytes[start + 1],
            self.bytes[start],
        ]
    }

    pub fn is_clear(&self, x: u32, y: u32) -> bool {
        let start = (y * self.width + x) as usize * 4;
        self.bytes[start..start + 4] == [0; 4]
    }
}

impl Program {
    pub fn start(options: &[&str]) -> Self {
        let mut program = Self::start_from(&path(), options);
        program.wait("Ready", |tell| {
            matches!(tell, Tell::Ready { .. }).then_some(())
        });
        program
    }

    /// On a Mac it gives surfaces, as in the app.
    #[cfg(target_os = "macos")]
    pub fn start_from(path: &Path, options: &[&str]) -> Self {
        let inbox = paseo_browser_surfaces::Inbox::open().unwrap();
        let name = inbox.name().to_owned();
        Self::start_plain(path, &[&["--surfaces-to", &name], options].concat(), inbox)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn start_from(path: &Path, options: &[&str]) -> Self {
        Self::start_plain(path, options)
    }

    pub fn start_plain(
        path: &Path,
        options: &[&str],
        #[cfg(target_os = "macos")] inbox: paseo_browser_surfaces::Inbox,
    ) -> Self {
        let data = folder();
        let log = File::create(data.join("log")).unwrap();
        let mut child = Command::new(path)
            .arg(data.join("data"))
            .arg("--only-local")
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let (sender, told) = channel();
        spawn(move || {
            for tell in receive::<Tell>(output) {
                if sender.send(tell.expect("a message")).is_err() {
                    break;
                }
            }
        });
        Self {
            input: child.stdin.take(),
            child,
            data,
            told,
            kept: Vec::new(),
            pictures: Vec::new(),
            files: Vec::new(),
            #[cfg(target_os = "macos")]
            surfaces: Surfaces {
                inbox,
                of_pages: Vec::new(),
            },
            scripts: 0,
        }
    }

    pub fn ask(&mut self, ask: &Ask) {
        send(self.input.as_mut().unwrap(), ask).unwrap();
    }

    pub fn of(&mut self, page: PageId, ask: PageAsk) {
        self.ask(&Ask::Page { page, ask });
    }

    pub fn open(&mut self, page: PageId, address: &str) {
        self.ask(&Ask::Open {
            page,
            address: address.into(),
            view: VIEW,
        });
    }

    /// Opens it and waits until all of it is there.
    pub fn open_fully(&mut self, page: PageId, address: &str) {
        self.open(page, address);
        self.loaded(page);
    }

    pub fn loaded(&mut self, page: PageId) {
        self.wait_of(page, "the end of loading", |tell| {
            matches!(tell, PageTell::Loading { loading: false, .. }).then_some(())
        });
    }

    /// The first message that `found` takes, also among those that came before and were not taken yet.
    pub fn wait<T>(&mut self, what: &str, found: impl Fn(&Tell) -> Option<T>) -> T {
        let end = Instant::now() + LONG;
        let mut looked_at = 0;
        loop {
            while let Some(tell) = self.kept.get(looked_at) {
                if let Some(value) = found(tell) {
                    self.kept.remove(looked_at);
                    return value;
                }
                looked_at += 1;
            }
            let left = end.saturating_duration_since(Instant::now());
            match self.told.recv_timeout(left) {
                Ok(tell) => self.take(tell),
                Err(error) => panic!("{what} did not come: {error}. Got {:?}", self.kept),
            }
        }
    }

    pub fn wait_of<T>(
        &mut self,
        page: PageId,
        what: &str,
        found: impl Fn(&PageTell) -> Option<T>,
    ) -> T {
        self.wait(what, |tell| match tell {
            Tell::Page { page: of, tell } if *of == page => found(tell),
            _ => None,
        })
    }

    /// Whether such a message has come already.
    pub fn now(&mut self, page: PageId, is_it: impl Fn(&PageTell) -> bool) -> bool {
        while let Ok(tell) = self.told.try_recv() {
            self.take(tell);
        }
        self.kept
            .iter()
            .any(|tell| matches!(tell, Tell::Page { page: of, tell } if *of == page && is_it(tell)))
    }

    #[cfg(target_os = "linux")]
    pub fn has_told(&mut self, is_it: impl Fn(&Tell) -> bool) -> bool {
        while let Ok(tell) = self.told.try_recv() {
            self.take(tell);
        }
        self.kept.iter().any(is_it)
    }

    /// Read pictures as the app does, and keep the rest.
    fn take(&mut self, tell: Tell) {
        match tell {
            Tell::Page {
                page,
                tell:
                    PageTell::Buffers {
                        memory: Memory::Files { files },
                        width_pixels,
                        height_pixels,
                    },
            } => {
                self.files.retain(|(of, ..)| *of != page);
                self.files.push((page, files, width_pixels, height_pixels));
            }
            #[cfg(target_os = "macos")]
            Tell::Page {
                page,
                tell:
                    PageTell::Buffers {
                        memory: Memory::Surfaces { count },
                        ..
                    },
            } => {
                let last = self.surfaces.of_pages.iter().find(|(of, ..)| *of == page);
                let set = last.map_or(0, |(_, set, _)| set + 1);
                let surfaces = (0..count).map(|index| {
                    let buffer = Buffer { set, index };
                    let label = paseo_browser_surfaces::Label { page, buffer };
                    self.surfaces
                        .inbox
                        .take(label, self.child.id(), LONG)
                        .unwrap()
                });
                let surfaces = surfaces.collect();
                self.surfaces.of_pages.retain(|(of, ..)| *of != page);
                self.surfaces.of_pages.push((page, set, surfaces));
            }
            Tell::Page {
                page,
                tell: PageTell::Picture { buffer, .. },
            } => self.read(page, buffer),
            tell => self.kept.push(tell),
        }
    }

    fn read(&mut self, page: PageId, buffer: Buffer) {
        #[cfg(target_os = "macos")]
        if let Some((.., surfaces)) = self
            .surfaces
            .of_pages
            .iter()
            .find(|(of, set, _)| *of == page && *set == buffer.set)
        {
            let surface = &surfaces[usize::from(buffer.index)];
            let picture = Picture {
                width: surface.width(),
                height: surface.height(),
                bytes: surface.bytes().unwrap(),
            };
            self.pictures.retain(|(of, _)| *of != page);
            self.pictures.push((page, picture));
            if self.input.is_some() {
                self.of(page, PageAsk::PictureRead { buffer });
            }
            return;
        }
        let (_, files, width, height) = self
            .files
            .iter()
            .find(|(of, ..)| *of == page)
            .expect("buffers before a picture");
        // Newer buffers may be there already, and then these are gone.
        if let Ok(bytes) = fs::read(&files[usize::from(buffer.index)]) {
            let picture = Picture {
                width: *width,
                height: *height,
                bytes,
            };
            self.pictures.retain(|(of, _)| *of != page);
            self.pictures.push((page, picture));
        }
        if self.input.is_some() {
            self.of(page, PageAsk::PictureRead { buffer });
        }
    }

    /// Waits for a picture of the page that is as it should be.
    pub fn see(&mut self, page: PageId, what: &str, right: impl Fn(&Picture) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            let seen = self.pictures.iter().find(|(of, _)| *of == page);
            if seen.is_some_and(|(_, picture)| right(picture)) {
                return;
            }
            let left = end.saturating_duration_since(Instant::now());
            match self.told.recv_timeout(left) {
                Ok(tell) => self.take(tell),
                Err(error) => panic!("no picture with {what}: {error}"),
            }
        }
    }

    pub fn run(&mut self, page: PageId, script: &str) -> Result<Value, String> {
        self.scripts += 1;
        let asked = ScriptId(self.scripts);
        self.of(
            page,
            PageAsk::Run {
                id: asked,
                script: script.into(),
            },
        );
        self.wait_of(page, script, |tell| match tell {
            PageTell::Result { id, result } if *id == asked => Some(result.clone()),
            _ => None,
        })
    }

    /// Runs the script again and again until it gives this.
    pub fn becomes(&mut self, page: PageId, script: &str, right: impl Into<Value>) {
        let (right, end) = (right.into(), Instant::now() + LONG);
        loop {
            let now = self.run(page, script).unwrap();
            if now == right {
                return;
            }
            assert!(Instant::now() < end, "{script} gives {now} and not {right}");
            sleep(Duration::from_millis(20));
        }
    }

    /// The numbers of the program and all that it started, those of Chromium's own starter included.
    pub fn programs(&self) -> BTreeSet<u32> {
        let mut found = BTreeSet::from([self.child.id()]);
        let all = all_programs();
        loop {
            let more: Vec<u32> = all
                .iter()
                .filter(|(number, parent)| found.contains(parent) && !found.contains(number))
                .map(|(number, _)| *number)
                .collect();
            if more.is_empty() {
                return found;
            }
            found.extend(more);
        }
    }

    pub fn hang_up(&mut self) {
        self.input = None;
    }

    /// Waits until it and everything it started is gone, with nothing left behind.
    pub fn is_gone(&mut self, programs: &BTreeSet<u32>) -> ExitStatus {
        let end = Instant::now() + LONG;
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < end, "it did not leave");
            sleep(Duration::from_millis(20));
        };
        while let Some(left) = all_programs()
            .into_iter()
            .map(|(number, _)| number)
            .find(|number| programs.contains(number))
        {
            assert!(Instant::now() < end, "program {left} is still there");
            sleep(Duration::from_millis(20));
        }
        let name = format!("paseo-browser-{}-", self.child.id());
        let memory = if cfg!(target_os = "linux") {
            "/dev/shm".into()
        } else {
            std::env::temp_dir()
        };
        let left: Vec<_> = fs::read_dir(memory)
            .unwrap()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|file| file.starts_with(&name))
            .collect();
        assert_eq!(left, [""; 0], "pictures are left");
        status
    }
}

/// The number of each program that runs, and of the one that started it. Those that have ended are left out.
fn all_programs() -> Vec<(u32, u32)> {
    let listed = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,stat="])
        .output()
        .unwrap();
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let numbers = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
            (!parts.next()?.starts_with('Z')).then_some(numbers)
        })
        .collect()
}

impl Drop for Program {
    fn drop(&mut self) {
        if panicking() {
            let log = fs::read(self.data.join("log")).unwrap_or_default();
            eprintln!("Its log:\n{}", String::from_utf8_lossy(&log));
        }
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = fs::remove_dir_all(&self.data);
    }
}

/// Serves this page at every path. Gives the port.
pub fn serve(page: impl Into<String>) -> u16 {
    let page = page.into();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    spawn(move || {
        for connection in listener.incoming() {
            let Ok(mut connection) = connection else {
                continue;
            };
            let page = page.clone();
            spawn(move || {
                let mut start = [0; 4096];
                let _ = connection.read(&mut start);
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close";
                let length = page.len();
                let _ = write!(
                    connection,
                    "{head}\r\nContent-Length: {length}\r\n\r\n{page}"
                );
            });
        }
    });
    port
}
