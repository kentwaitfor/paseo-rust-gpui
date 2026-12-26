//! The way of a surface to another program: a port of the system's kernel, which the app gives a name.

use std::ffi::CString;
use std::fs::File;
use std::io::{self, Read};
use std::time::{Duration, Instant};

use mach2::bootstrap::{bootstrap_check_in, bootstrap_look_up, bootstrap_port};
use mach2::kern_return::{KERN_SUCCESS, kern_return_t};
use mach2::mach_port::{mach_port_deallocate, mach_port_mod_refs};
use mach2::message::{
    MACH_MSG_PORT_DESCRIPTOR, MACH_MSG_SUCCESS, MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MOVE_SEND,
    MACH_MSGH_BITS_COMPLEX, MACH_RCV_MSG, MACH_RCV_TIMEOUT, MACH_RCV_TRAILER_AUDIT, MACH_SEND_MSG,
    MACH_SEND_TIMEOUT, mach_msg, mach_msg_audit_trailer_t, mach_msg_body_t, mach_msg_destroy,
    mach_msg_header_t, mach_msg_port_descriptor_t,
};
use mach2::port::{MACH_PORT_NULL, MACH_PORT_RIGHT_RECEIVE, mach_port_t};
use mach2::traps::mach_task_self;
use objc2_io_surface::IOSurfaceRef;
use paseo_browser_link::{Buffer, PageId};

use crate::{Label, Surface};

/// How many surfaces may wait in the port. The system's own number is 1, and a page sends a few at once.
const WAITING: u32 = 256;

unsafe extern "C" {
    // The crate leaves this one out.
    fn mach_port_set_attributes(
        task: mach_port_t,
        port: mach_port_t,
        what: i32,
        value: *const u32,
        length: u32,
    ) -> kern_return_t;
}

/// The attribute of a port that says how much waits in it.
const MACH_PORT_LIMITS_INFO: i32 = 1;

/// How long the program waits for an app that takes nothing.
const PATIENCE: Duration = Duration::from_secs(2);

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Letter {
    header: mach_msg_header_t,
    body: mach_msg_body_t,
    surface: mach_msg_port_descriptor_t,
    page: u32,
    set: u32,
    index: u32,
}

/// The system writes who sent a letter right behind it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Received {
    letter: Letter,
    trailer: mach_msg_audit_trailer_t,
}

const LENGTH: u32 = size_of::<Letter>() as u32;

fn done(result: kern_return_t) -> io::Result<()> {
    if result == KERN_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::other(format!("the port fails with {result:#x}")))
    }
}

fn name_for_system(name: &str) -> io::Result<CString> {
    CString::new(name).map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// Where the app gets surfaces.
#[derive(Debug)]
pub struct Inbox {
    port: mach_port_t,
    name: String,
    /// Surfaces that came while another one was waited for.
    kept: Vec<(Label, Surface)>,
}

impl Inbox {
    pub fn open() -> io::Result<Self> {
        let mut number = [0; 8];
        File::open("/dev/urandom")?.read_exact(&mut number)?;
        let name = format!(
            "io.github.kentwaitfor.paseo-rust-gpui.browser.{:016x}",
            u64::from_ne_bytes(number)
        );
        let (for_system, mut port) = (name_for_system(&name)?, MACH_PORT_NULL);
        // SAFETY: the name ends with a zero, and the port is written only during the call.
        done(unsafe { bootstrap_check_in(bootstrap_port, for_system.as_ptr(), &mut port) })?;
        let inbox = Self {
            port,
            name,
            kept: Vec::new(),
        };
        // SAFETY: the port is ours, and this attribute is one number.
        done(unsafe {
            mach_port_set_attributes(mach_task_self(), port, MACH_PORT_LIMITS_INFO, &WAITING, 1)
        })?;
        Ok(inbox)
    }

    /// The name that [`Outbox::find`] takes.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The surface with this label, if it comes in time. Any program could find the port, so what does not come from
    /// the program with the number `from` is thrown away.
    pub fn take(&mut self, label: Label, from: u32, patience: Duration) -> io::Result<Surface> {
        let end = Instant::now() + patience;
        loop {
            if let Some(at) = self.kept.iter().position(|(kept, _)| *kept == label) {
                return Ok(self.kept.swap_remove(at).1);
            }
            let left = end.saturating_duration_since(Instant::now());
            let come = self.next(from, left)?;
            self.kept.extend(come);
        }
    }

    /// Forget what came for a page and is not needed.
    pub fn forget(&mut self, page: PageId) {
        self.kept.retain(|(label, _)| label.page != page);
    }

    fn next(&self, from: u32, patience: Duration) -> io::Result<Option<(Label, Surface)>> {
        let mut received = Received::default();
        let with_sender = MACH_RCV_TRAILER_AUDIT << 24;
        // SAFETY: the port is ours, and the letter is as long as this says.
        let result = unsafe {
            mach_msg(
                &raw mut received.letter.header,
                MACH_RCV_MSG | MACH_RCV_TIMEOUT | with_sender as i32,
                0,
                size_of::<Received>() as u32,
                self.port,
                patience.as_millis() as u32,
                MACH_PORT_NULL,
            )
        };
        if result != MACH_MSG_SUCCESS {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("no surface came: {result:#x}"),
            ));
        }
        let Received { letter, trailer } = received;
        // The sixth part of what the kernel says about the sender is the number of its program.
        let is_ours = letter.header.msgh_size == LENGTH
            && letter.body.msgh_descriptor_count == 1
            && u32::from(letter.surface.type_) == MACH_MSG_PORT_DESCRIPTOR
            && trailer.msgh_audit.val[5] == from;
        let surface = is_ours
            .then(|| IOSurfaceRef::lookup_from_mach_port(letter.surface.name))
            .flatten();
        // SAFETY: this is a letter that came. It gives back all that came with it, and the surface has its own hold.
        unsafe { mach_msg_destroy(&raw mut received.letter.header) };
        Ok(surface.map(|surface| {
            let label = Label {
                page: PageId(letter.page),
                buffer: Buffer {
                    set: letter.set,
                    index: letter.index as u8,
                },
            };
            (label, Surface::received(surface))
        }))
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        // SAFETY: the port is ours, and nobody uses it any more.
        unsafe { mach_port_mod_refs(mach_task_self(), self.port, MACH_PORT_RIGHT_RECEIVE, -1) };
    }
}

/// The other end of an [`Inbox`], in the program that makes the surfaces.
#[derive(Debug)]
pub struct Outbox(mach_port_t);

impl Outbox {
    pub fn find(name: &str) -> io::Result<Self> {
        let (name, mut port) = (name_for_system(name)?, MACH_PORT_NULL);
        // SAFETY: the name ends with a zero, and the port is written only during the call.
        done(unsafe { bootstrap_look_up(bootstrap_port, name.as_ptr(), &mut port) })?;
        Ok(Self(port))
    }

    pub fn send(&self, label: Label, surface: &Surface) -> io::Result<()> {
        let mut letter = Letter {
            header: mach_msg_header_t {
                msgh_bits: MACH_MSGH_BITS_COMPLEX | MACH_MSG_TYPE_COPY_SEND,
                msgh_size: LENGTH,
                msgh_remote_port: self.0,
                ..Default::default()
            },
            body: mach_msg_body_t {
                msgh_descriptor_count: 1,
            },
            surface: mach_msg_port_descriptor_t::new(
                surface.system().create_mach_port(),
                MACH_MSG_TYPE_MOVE_SEND,
            ),
            page: label.page.0,
            set: label.buffer.set,
            index: label.buffer.index.into(),
        };
        // SAFETY: the letter is as long as it says. The right to the surface goes with it.
        let result = unsafe {
            mach_msg(
                &raw mut letter.header,
                MACH_SEND_MSG | MACH_SEND_TIMEOUT,
                LENGTH,
                0,
                MACH_PORT_NULL,
                PATIENCE.as_millis() as u32,
                MACH_PORT_NULL,
            )
        };
        if result != MACH_MSG_SUCCESS {
            // SAFETY: the letter stayed here, and so did the right to the surface.
            unsafe { mach_port_deallocate(mach_task_self(), letter.surface.name) };
        }
        done(result)
    }
}

impl Drop for Outbox {
    fn drop(&mut self) {
        // SAFETY: this right is ours alone.
        unsafe { mach_port_deallocate(mach_task_self(), self.0) };
    }
}
