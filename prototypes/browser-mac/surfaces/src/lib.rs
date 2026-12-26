//! Hands pictures (IOSurface) from one program to another through a Mach port.
use objc2_core_foundation::CFRetained;
use objc2_io_surface::IOSurfaceRef;
use std::ffi::{CString, c_char};

type Port = u32;
#[repr(C)]
#[derive(Default)]
struct Message {
    bits: u32, size: u32, remote: Port, local: Port, voucher: Port, id: i32,
    count: u32,
    name: Port, pad1: u32, pad2: u16, disposition: u8, kind: u8,
    trailer: [u32; 16],
}
const SEND_SIZE: u32 = 40;
unsafe extern "C" {
    static bootstrap_port: Port;
    static mach_task_self_: Port;
    fn bootstrap_check_in(from: Port, name: *const c_char, port: *mut Port) -> i32;
    fn bootstrap_look_up(from: Port, name: *const c_char, port: *mut Port) -> i32;
    fn mach_msg(m: *mut Message, option: i32, send: u32, receive: u32, from: Port, timeout: u32, notify: Port) -> i32;
    fn mach_port_deallocate(task: Port, name: Port) -> i32;
}
pub struct Receiver(Port);
impl Receiver {
    pub fn new(name: &str) -> Result<Self, i32> {
        let name = CString::new(name).unwrap();
        let mut port = 0;
        match unsafe { bootstrap_check_in(bootstrap_port, name.as_ptr(), &mut port) } { 0 => Ok(Self(port)), e => Err(e) }
    }
    /// The next picture and its number.
    pub fn next(&self, wait_ms: u32) -> Option<(i32, CFRetained<IOSurfaceRef>)> {
        let mut m = Message::default();
        let e = unsafe { mach_msg(&mut m, 0x2 | 0x100, 0, size_of::<Message>() as u32, self.0, wait_ms, 0) };
        if e != 0 || m.count != 1 { return None; }
        let surface = IOSurfaceRef::lookup_from_mach_port(m.name);
        unsafe { mach_port_deallocate(mach_task_self_, m.name) };
        Some((m.id, surface?))
    }
}
pub struct Sender(Port);
impl Sender {
    pub fn connect(name: &str) -> Result<Self, i32> {
        let name = CString::new(name).unwrap();
        let mut port = 0;
        match unsafe { bootstrap_look_up(bootstrap_port, name.as_ptr(), &mut port) } { 0 => Ok(Self(port)), e => Err(e) }
    }
    pub fn send(&self, number: i32, surface: &IOSurfaceRef) -> i32 {
        // copy a send right to the other side, move our right of the surface to it
        let mut m = Message { bits: 0x8000_0000 | 19, size: SEND_SIZE, remote: self.0, id: number, count: 1,
            name: surface.create_mach_port(), disposition: 17, ..Default::default() };
        unsafe { mach_msg(&mut m, 0x1 | 0x10, SEND_SIZE, 0, 0, 1000, 0) }
    }
}
