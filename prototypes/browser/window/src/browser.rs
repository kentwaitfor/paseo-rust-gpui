//! The browser's program as the window sees it.

use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use async_channel::Receiver;
use browser_link::{Ask, Buffer, Tell, receive, send};
use memmap2::Mmap;

/// A running browser. It ends together with this.
pub struct Browser {
    program: Option<Child>,
    asks: ChildStdin,
}

impl Browser {
    /// Start it. What it tells comes from the receiver, which closes when the browser is gone.
    pub fn start(program: &Path, profile: &Path) -> io::Result<(Self, Receiver<Tell>)> {
        let mut program = Command::new(program)
            .arg(profile)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // It needs neither of them, and with one of them the program that draws ran without a sandbox.
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .spawn()?;
        let missing = || io::Error::other("the browser has no pipes");
        let asks = program.stdin.take().ok_or_else(missing)?;
        let tells = program.stdout.take().ok_or_else(missing)?;
        let (sender, receiver) = async_channel::unbounded();
        std::thread::spawn(move || {
            for tell in receive::<Tell>(BufReader::new(tells)) {
                match tell {
                    Ok(tell) => {
                        if sender.send_blocking(tell).is_err() {
                            break;
                        }
                    }
                    Err(error) => eprintln!("not understood: {error}"),
                }
            }
        });
        Ok((
            Self {
                program: Some(program),
                asks,
            },
            receiver,
        ))
    }

    /// If it is gone, the receiver tells that, so nothing has to be done here.
    pub fn ask(&mut self, ask: &Ask) {
        let _ = send(&mut self.asks, ask);
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.ask(&Ask::Quit);
        // It also leaves when its input ends. Waiting for it here would hold up the window.
        if let Some(mut program) = self.program.take() {
            std::thread::spawn(move || program.wait());
        }
    }
}

/// The pictures that the browser draws in.
pub struct Pictures {
    memory: Vec<Mmap>,
    pub width: u32,
    pub height: u32,
}

impl Pictures {
    pub fn open(files: &[PathBuf], width: u32, height: u32) -> io::Result<Self> {
        let memory = files
            .iter()
            .map(|file| {
                let opened = File::open(file)?;
                // Nobody else needs the name, and so nothing is left when a program crashes.
                fs::remove_file(file)?;
                // SAFETY: the browser writes a picture only while this side does not read it.
                unsafe { Mmap::map(&opened) }
            })
            .collect::<io::Result<_>>()?;
        Ok(Self {
            memory,
            width,
            height,
        })
    }

    pub fn read(&self, buffer: Buffer) -> Option<Vec<u8>> {
        self.memory
            .get(usize::from(buffer.index))
            .map(|memory| memory.to_vec())
    }
}
