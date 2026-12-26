//! Tries the host without any window. Reads steps from stdin: `wait <ms>`, `picture <file>`, or a line for the host.
use objc2_io_surface::{IOSurfaceLockOptions, IOSurfaceRef};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
fn picture(s: &IOSurfaceRef, file: &str) {
    unsafe { s.lock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut()) };
    let (w, h, row) = (s.width(), s.height(), s.bytes_per_row());
    let all = unsafe { std::slice::from_raw_parts(s.base_address().as_ptr() as *const u8, row * h) };
    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
    for y in 0..h { for x in 0..w { let p = &all[y * row + x * 4..]; out.extend([p[2], p[1], p[0]]) } }
    unsafe { s.unlock(IOSurfaceLockOptions::ReadOnly, std::ptr::null_mut()) };
    std::fs::write(file, out).unwrap();
}
fn main() {
    let mut a = std::env::args().skip(1);
    let (host, url, data) = (a.next().unwrap(), a.next().unwrap(), a.next().unwrap());
    let name = format!("dev.trial.browser.{}", std::process::id());
    let port = surfaces::Receiver::new(&name).expect("a port");
    let mut child = Command::new(host).args([&url, &name, &data]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    println!("host pid {}", child.id());
    let last = Arc::new(Mutex::new(None));
    let own = last.clone();
    std::thread::spawn(move || loop { if let Some((n, s)) = port.next(1000) { *own.lock().unwrap() = Some((n, s.width(), s.height(), usize::from(0u8), Hold(s))) } });
    let out = BufReader::new(child.stdout.take().unwrap());
    let quiet = std::env::var("QUIET").is_ok();
    let reader = std::thread::spawn(move || for l in out.lines().map_while(Result::ok) { if !(quiet && l.starts_with("frame")) { println!("< {l}") } });
    let mut to = child.stdin.take().unwrap();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if let Some(ms) = line.strip_prefix("wait ") { std::thread::sleep(std::time::Duration::from_millis(ms.parse().unwrap())) }
        else if let Some(file) = line.strip_prefix("picture ") {
            match &*last.lock().unwrap() { Some((n, w, h, _, s)) => { picture(&s.0, file); println!("picture of frame {n}, {w}x{h}") } None => println!("no picture yet") }
        } else if writeln!(to, "{line}").is_err() { println!("the host is gone"); break }
    }
    drop(to);
    println!("host ended: {:?}", child.wait());
    let _ = reader.join();
}
struct Hold(objc2_core_foundation::CFRetained<IOSurfaceRef>);
unsafe impl Send for Hold {}
