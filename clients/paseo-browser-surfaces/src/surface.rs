//! One picture.

use std::ffi::c_void;
use std::io;
use std::ptr::{NonNull, null_mut};

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, Type};
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceHeight,
    kIOSurfacePixelFormat, kIOSurfaceWidth,
};

/// The four letters `BGRA`.
const BGRA: i64 = 0x4247_5241;

/// A picture in BGRA that two programs share.
#[derive(Clone, Debug)]
pub struct Surface(CFRetained<IOSurfaceRef>);

// SAFETY: the system allows the use of a surface from every thread, and this gives no access to its bytes without
// locking it.
unsafe impl Send for Surface {}
unsafe impl Sync for Surface {}

impl Surface {
    pub fn new(width: u32, height: u32) -> io::Result<Self> {
        let number = |value: i64| CFNumber::new_i64(value);
        // SAFETY: these are constants of the system.
        let names: [&CFString; 4] = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let values = [
            number(width.into()),
            number(height.into()),
            number(4),
            number(BGRA),
        ];
        let properties =
            CFDictionary::from_slices(&names, &values.each_ref().map(|value| &**value));
        // SAFETY: each property has the kind of value that the system asks for.
        unsafe { IOSurfaceRef::new(properties.as_opaque()) }
            .map(Self)
            .ok_or_else(|| io::Error::other("the system makes no surface of this size"))
    }

    /// One that somebody else made.
    ///
    /// # Safety
    ///
    /// It has to be an `IOSurfaceRef` that is still there. This keeps it from then on.
    pub unsafe fn of_system(surface: NonNull<c_void>) -> Self {
        // SAFETY: the caller promises that.
        Self(unsafe { surface.cast::<IOSurfaceRef>().as_ref() }.retain())
    }

    pub(crate) fn received(surface: CFRetained<IOSurfaceRef>) -> Self {
        Self(surface)
    }

    pub fn width(&self) -> u32 {
        self.0.width() as u32
    }

    pub fn height(&self) -> u32 {
        self.0.height() as u32
    }

    /// Whether any program shows it right now.
    pub fn is_shown(&self) -> bool {
        self.0.is_in_use()
    }

    /// The system's own object, for those who draw into it or show it.
    pub fn system(&self) -> &IOSurfaceRef {
        &self.0
    }

    /// Copy the picture out: line after line, without gaps.
    pub fn bytes(&self) -> io::Result<Vec<u8>> {
        let read_only = IOSurfaceLockOptions::ReadOnly;
        // SAFETY: nobody has to know how often it changed.
        if unsafe { self.0.lock(read_only, null_mut()) } != 0 {
            return Err(io::Error::other("the surface cannot be read"));
        }
        let (gapped, line) = (self.0.bytes_per_row(), self.0.width() * 4);
        // SAFETY: the surface has this many bytes, and it stays in memory while it is locked.
        let all = unsafe {
            std::slice::from_raw_parts(
                self.0.base_address().as_ptr().cast::<u8>(),
                gapped * self.0.height(),
            )
        };
        let bytes = all
            .chunks_exact(gapped)
            .flat_map(|row| &row[..line])
            .copied()
            .collect();
        // SAFETY: as above.
        unsafe { self.0.unlock(read_only, null_mut()) };
        Ok(bytes)
    }
}
