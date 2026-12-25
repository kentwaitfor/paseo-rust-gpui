//! The system's side of a terminal: a pair of devices, one for the daemon and one for the program.

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::{Mutex, MutexGuard, PoisonError};

use paseo_screen::Size;
use rustix::fs::{Mode, OFlags};
use rustix::io::{Errno, FdFlags};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{
    ControlModes, InputModes, LocalModes, OptionalActions, OutputModes, SpecialCodeIndex, Termios,
    Winsize, tcgetattr, tcsetattr, tcsetwinsize,
};
use tokio::io::unix::AsyncFd;
use tokio::sync::Notify;

/// The daemon's end. What is written here is what the user types.
#[derive(Debug)]
pub struct Pty {
    device: AsyncFd<OwnedFd>,
    /// Input that the system does not take yet, because the program does not read it.
    waiting: Mutex<VecDeque<u8>>,
    has_waiting: Notify,
}

impl Pty {
    /// Returns the program's end too. The output ends when every copy of that is closed.
    pub fn open(size: Size) -> io::Result<(Self, File)> {
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
        #[cfg(target_os = "linux")]
        let flags = flags | OpenptFlags::CLOEXEC;
        let device = openpt(flags)?;
        // macOS cannot open it like this.
        rustix::io::fcntl_setfd(&device, FdFlags::CLOEXEC)?;
        grantpt(&device)?;
        unlockpt(&device)?;
        let name = ptsname(&device, vec![])?;
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        let program = rustix::fs::open(name.as_c_str(), flags, Mode::empty())?;
        let mut modes = tcgetattr(&program)?;
        prepare(&mut modes)?;
        tcsetattr(&program, OptionalActions::Now, &modes)?;
        tcsetwinsize(&program, window(size))?;
        let flags = rustix::fs::fcntl_getfl(&device)?;
        rustix::fs::fcntl_setfl(&device, flags | OFlags::NONBLOCK)?;
        #[expect(
            deprecated,
            reason = "its fault needs a device that somebody else can close, and the replacement is unsafe code"
        )]
        let device = AsyncFd::new(device)?;
        let pty = Self {
            device,
            waiting: Mutex::default(),
            has_waiting: Notify::new(),
        };
        Ok((pty, program.into()))
    }

    pub fn resize(&self, size: Size) -> io::Result<()> {
        Ok(tcsetwinsize(&self.device, window(size))?)
    }

    /// Never waits for the program. Nothing is lost while it does not read.
    pub fn write(&self, mut input: &[u8]) {
        let mut waiting = self.waiting();
        if waiting.is_empty() {
            match self.pass_on(input) {
                Ok(taken) => input = &input[taken..],
                // Its output will say that the program is gone.
                Err(error) => {
                    tracing::debug!(%error, "a terminal does not take input");
                    return;
                }
            }
        }
        if !input.is_empty() {
            waiting.extend(input);
            self.has_waiting.notify_one();
        }
    }

    /// Passes on the input that waits. This never returns.
    pub async fn write_waiting(&self) {
        loop {
            self.has_waiting.notified().await;
            while !self.waiting().is_empty() {
                let Ok(mut ready) = self.device.writable().await else {
                    // Only when the daemon ends.
                    return std::future::pending().await;
                };
                let mut waiting = self.waiting();
                let taken = self.pass_on(waiting.as_slices().0);
                if let Ok(taken) = taken {
                    waiting.drain(..taken);
                } else {
                    waiting.clear();
                }
                if !waiting.is_empty() {
                    ready.clear_ready();
                }
            }
        }
    }

    /// 0 when no program has the terminal open any more.
    pub async fn read(&self, buffer: &mut [u8]) -> usize {
        loop {
            let Ok(mut ready) = self.device.readable().await else {
                return 0;
            };
            let read = ready.try_io(|device| Ok(rustix::io::read(device, &mut *buffer)?));
            match read {
                Ok(Ok(length)) => return length,
                Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => {}
                // Linux ends the output of a terminal with an error.
                Ok(Err(_)) => return 0,
                Err(_would_block) => {}
            }
        }
    }

    /// Returns how much the system took.
    fn pass_on(&self, input: &[u8]) -> rustix::io::Result<usize> {
        let mut taken = 0;
        while taken < input.len() {
            match rustix::io::write(&self.device, &input[taken..]) {
                Ok(length) => taken += length,
                Err(Errno::AGAIN) => break,
                Err(Errno::INTR) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(taken)
    }

    fn waiting(&self) -> MutexGuard<'_, VecDeque<u8>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn window(size: Size) -> Winsize {
    Winsize {
        ws_row: size.rows(),
        ws_col: size.columns(),
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// The modes that Paseo starts every terminal with, whatever the system's own are.
fn prepare(modes: &mut Termios) -> io::Result<()> {
    modes.input_modes = InputModes::ICRNL
        | InputModes::IXON
        | InputModes::IXANY
        | InputModes::IMAXBEL
        | InputModes::BRKINT
        | InputModes::IUTF8;
    modes.output_modes = OutputModes::OPOST | OutputModes::ONLCR;
    modes.control_modes = ControlModes::CREAD | ControlModes::CS8 | ControlModes::HUPCL;
    modes.local_modes = LocalModes::ICANON
        | LocalModes::ISIG
        | LocalModes::IEXTEN
        | LocalModes::ECHO
        | LocalModes::ECHOE
        | LocalModes::ECHOK
        | LocalModes::ECHOKE
        | LocalModes::ECHOCTL;
    let keys = [
        (SpecialCodeIndex::VEOF, 4),
        (SpecialCodeIndex::VEOL, 0xff),
        (SpecialCodeIndex::VEOL2, 0xff),
        (SpecialCodeIndex::VERASE, 0x7f),
        (SpecialCodeIndex::VWERASE, 23),
        (SpecialCodeIndex::VKILL, 21),
        (SpecialCodeIndex::VREPRINT, 18),
        (SpecialCodeIndex::VINTR, 3),
        (SpecialCodeIndex::VQUIT, 0x1c),
        (SpecialCodeIndex::VSUSP, 26),
        (SpecialCodeIndex::VSTART, 17),
        (SpecialCodeIndex::VSTOP, 19),
        (SpecialCodeIndex::VLNEXT, 22),
        (SpecialCodeIndex::VDISCARD, 15),
        (SpecialCodeIndex::VMIN, 1),
        (SpecialCodeIndex::VTIME, 0),
        #[cfg(target_vendor = "apple")]
        (SpecialCodeIndex::VDSUSP, 25),
        #[cfg(target_vendor = "apple")]
        (SpecialCodeIndex::VSTATUS, 20),
    ];
    for (key, code) in keys {
        modes.special_codes[key] = code;
    }
    modes.set_speed(rustix::termios::speed::B38400)?;
    Ok(())
}
