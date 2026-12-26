//! The program that runs Chromium, as the app sees it. A browser cannot start it, so there it is nothing.
#![cfg(not(target_family = "wasm"))]

mod pictures;
#[cfg(target_os = "macos")]
mod surfaces;

use std::io::{self, BufReader};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;

use async_channel::Receiver;
use paseo_browser::{Engine, Told};
use paseo_browser_link::{self as link, Ask, PageTell, Tell, receive, send};

use crate::pictures::Memory;

/// What its file is called.
pub const NAME: &str = "paseo-browser-host";

/// The running program. It ends together with this.
pub struct Program {
    child: Option<Child>,
    asks: ChildStdin,
}

impl Program {
    /// `data` is the folder where Chromium keeps cookies and such. Only one program at a time may use it. What it tells
    /// comes from the receiver, which closes when the program is gone.
    pub fn start(path: &Path, data: &Path) -> io::Result<(Self, Receiver<Told>)> {
        let mut command = Command::new(path);
        command.arg(data);
        #[cfg(target_os = "macos")]
        let inbox = paseo_browser_surfaces::Inbox::open()?;
        #[cfg(target_os = "macos")]
        command.args(["--surfaces-to", inbox.name()]);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let no_pipe = || io::Error::other("the program has no pipes");
        let asks = child.stdin.take().ok_or_else(no_pipe)?;
        let tells = BufReader::new(child.stdout.take().ok_or_else(no_pipe)?);
        #[cfg(target_os = "macos")]
        let mut surfaces = surfaces::Arriving::new(inbox, child.id());
        let (sender, receiver) = async_channel::unbounded();
        thread::spawn(move || {
            for tell in receive(tells) {
                // A line that nobody understands does not stop the ones after it.
                #[cfg(target_os = "macos")]
                let told = |tell| surfaces.told(tell).unwrap_or_else(told);
                match tell.and_then(told) {
                    Ok(told) => {
                        if sender.send_blocking(told).is_err() {
                            break;
                        }
                    }
                    Err(error) => eprintln!("From the browser: {error}"),
                }
            }
        });
        let child = Some(child);
        Ok((Self { child, asks }, receiver))
    }
}

fn told(tell: Tell) -> io::Result<Told> {
    Ok(match tell {
        Tell::Page {
            page,
            tell:
                PageTell::Buffers {
                    memory: link::Memory::Files { files },
                    width_pixels,
                    height_pixels,
                },
        } => {
            let memory = Memory::open(&files, (width_pixels, height_pixels))?;
            Told::Pictures(page, Box::new(memory))
        }
        tell => Told::Said(tell),
    })
}

impl Engine for Program {
    fn ask(&mut self, ask: &Ask) {
        // If it is gone, the receiver says so.
        let _ = send(&mut self.asks, ask);
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.ask(&Ask::Quit);
        if let Some(mut child) = self.child.take() {
            // It takes a moment to write down what it keeps, and nobody has to wait for that.
            thread::spawn(move || child.wait());
        }
    }
}
