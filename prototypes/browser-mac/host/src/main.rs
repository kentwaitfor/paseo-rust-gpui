//! Shows one page off screen, and gives its pictures to the program that started it.
use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use cef::*;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_io_surface::*;
use objc2_metal::*;
use std::cell::{Cell, RefCell};
use std::io::{BufRead, Write};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

define_class!(
    #[unsafe(super(NSApplication))]
    #[name = "BrowserHostApplication"]
    #[ivars = Cell<Bool>]
    struct Application;
    unsafe impl CrAppProtocol for Application {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn is_handling(&self) -> Bool { self.ivars().get() }
    }
    unsafe impl CrAppControlProtocol for Application {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn set_handling(&self, is: Bool) { self.ivars().set(is) }
    }
    unsafe impl CefAppProtocol for Application {}
    impl Application {
        #[unsafe(method(sendEvent:))]
        fn send(&self, event: &NSEvent) {
            let before = self.ivars().replace(Bool::YES);
            let _: () = unsafe { msg_send![super(self), sendEvent: event] };
            self.ivars().set(before);
        }
    }
);

fn say(line: std::fmt::Arguments) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

#[derive(Clone, Copy)]
struct Size3 { w: i32, h: i32, scale: f32 }

/// Pictures of our own. One that somebody shows is not drawn into.
struct Pool {
    device: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    own: Vec<(CFRetained<IOSurfaceRef>, Retained<ProtocolObject<dyn MTLTexture>>)>,
    size: (usize, usize),
    port: surfaces::Sender,
    next: usize,
    count: u64,
    dropped: u64,
    micros: u64,
}
impl Pool {
    fn texture(&self, s: &IOSurfaceRef) -> Retained<ProtocolObject<dyn MTLTexture>> {
        let d = unsafe { MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, s.width(), s.height(), false) };
        self.device.newTextureWithDescriptor_iosurface_plane(&d, s, 0).expect("a texture")
    }
    fn show(&mut self, from: &IOSurfaceRef) {
        let start = Instant::now();
        let size = (from.width(), from.height());
        if size != self.size {
            self.size = size;
            self.own.clear();
            for _ in 0..4 {
                let n = |v: usize| CFNumber::new_i64(v as i64);
                let (w, h, b, f) = (n(size.0), n(size.1), n(4), n(0x42475241));
                let keys: [&CFString; 4] = unsafe { [kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfacePixelFormat] };
                let d: CFRetained<CFDictionary<CFString, CFNumber>> = CFDictionary::from_slices(&keys, &[&w, &h, &b, &f]);
                let s = unsafe { IOSurfaceRef::new(d.as_opaque()) }.expect("a surface");
                let t = self.texture(&s);
                self.own.push((s, t));
            }
        }
        let n = self.own.len();
        let Some(slot) = (0..n).map(|i| (self.next + i) % n).find(|i| !self.own[*i].0.is_in_use()) else { self.dropped += 1; return; };
        self.next = slot + 1;
        let (s, to) = &self.own[slot];
        let from = self.texture(from);
        let buffer = self.queue.commandBuffer().unwrap();
        let copy = buffer.blitCommandEncoder().unwrap();
        unsafe { copy.copyFromTexture_toTexture(&from, to) };
        copy.endEncoding();
        buffer.commit();
        buffer.waitUntilCompleted();
        self.count += 1;
        let e = self.port.send(self.count as i32, s);
        self.micros += start.elapsed().as_micros() as u64;
        if e != 0 { say(format_args!("port-error {e}")) }
        say(format_args!("frame {} {} {}", self.count, size.0, size.1));
    }
}
type Shared = Rc<State>;
struct State { size: Cell<Size3>, pool: RefCell<Pool>, browser: RefCell<Option<Browser>>, plain: Cell<u64> }

wrap_render_handler! {
    struct Render { s: Shared }
    impl RenderHandler {
        fn view_rect(&self, _b: Option<&mut Browser>, rect: Option<&mut Rect>) {
            let s = self.s.size.get();
            if let Some(r) = rect { *r = Rect { x: 0, y: 0, width: s.w, height: s.h } }
        }
        fn screen_info(&self, _b: Option<&mut Browser>, info: Option<&mut ScreenInfo>) -> ::std::os::raw::c_int {
            let s = self.s.size.get();
            let r = Rect { x: 0, y: 0, width: s.w, height: s.h };
            if let Some(i) = info { i.device_scale_factor = s.scale; i.depth = 24; i.depth_per_component = 8; i.rect = r.clone(); i.available_rect = r; }
            1
        }
        fn on_paint(&self, _b: Option<&mut Browser>, _t: PaintElementType, _d: Option<&[Rect]>, _p: *const u8, w: ::std::os::raw::c_int, h: ::std::os::raw::c_int) {
            self.s.plain.set(self.s.plain.get() + 1);
            say(format_args!("plain-paint {w} {h}"));
        }
        fn on_accelerated_paint(&self, _b: Option<&mut Browser>, kind: PaintElementType, _d: Option<&[Rect]>, info: Option<&AcceleratedPaintInfo>) {
            if std::env::var("DEBUG").is_ok() { say(format_args!("accelerated view={} info={}", kind == PaintElementType::VIEW, info.is_some())) }
            if kind != PaintElementType::VIEW { return; }
            if let Some(i) = info && let Some(p) = std::ptr::NonNull::new(i.shared_texture_io_surface) {
                let surface: &IOSurfaceRef = unsafe { p.cast().as_ref() };
                self.s.pool.borrow_mut().show(surface);
            }
        }
        fn on_ime_composition_range_changed(&self, _b: Option<&mut Browser>, _r: Option<&Range>, bounds: Option<&[Rect]>) {
            if let Some(r) = bounds.and_then(|b| b.last()) { say(format_args!("caret {} {} {} {}", r.x, r.y, r.width, r.height)) }
        }
    }
}
wrap_display_handler! {
    struct Display {}
    impl DisplayHandler {
        fn on_title_change(&self, _b: Option<&mut Browser>, t: Option<&CefString>) { if let Some(t) = t { say(format_args!("title {t}")) } }
        fn on_console_message(&self, _b: Option<&mut Browser>, _l: LogSeverity, m: Option<&CefString>, _s: Option<&CefString>, _n: ::std::os::raw::c_int) -> ::std::os::raw::c_int {
            if let Some(m) = m { say(format_args!("console {m}")) } 1
        }
        fn on_cursor_change(&self, _b: Option<&mut Browser>, _c: *mut u8, kind: CursorType, _i: Option<&CursorInfo>) -> ::std::os::raw::c_int {
            say(format_args!("cursor {}", if kind == CursorType::HAND { "hand" } else if kind == CursorType::IBEAM { "text" } else { "arrow" })); 1
        }
    }
}
wrap_load_handler! {
    struct Load {}
    impl LoadHandler {
        fn on_load_end(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, code: ::std::os::raw::c_int) { say(format_args!("loaded {code}")) }
        fn on_load_error(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, _e: Errorcode, t: Option<&CefString>, _u: Option<&CefString>) { say(format_args!("load-error {}", t.map(|t| t.to_string()).unwrap_or_default())) }
    }
}
wrap_life_span_handler! {
    struct Life { s: Shared }
    impl LifeSpanHandler {
        fn on_before_close(&self, _b: Option<&mut Browser>) { self.s.browser.replace(None); quit_message_loop() }
    }
}
wrap_request_handler! {
    struct Requests {}
    impl RequestHandler {
        fn on_render_process_terminated(&self, _b: Option<&mut Browser>, _s: TerminationStatus, code: ::std::os::raw::c_int, _t: Option<&CefString>) { say(format_args!("page-crashed {code}")) }
    }
}
wrap_client! {
    struct Page { s: Shared }
    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> { Some(Render::new(self.s.clone())) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Display::new()) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Load::new()) }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(Life::new(self.s.clone())) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Requests::new()) }
    }
}
thread_local! { static WHEN_READY: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) }; static IS_READY: Cell<bool> = const { Cell::new(false) }; }
fn when_ready() { if IS_READY.get() && let Some(f) = WHEN_READY.take() { f() } }
wrap_browser_process_handler! {
    struct Process {}
    impl BrowserProcessHandler { fn on_context_initialized(&self) { say(format_args!("context ready")); IS_READY.set(true); when_ready() } }
}
wrap_app! {
    struct Host {}
    impl App {
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> { Some(Process::new()) }
        fn on_before_command_line_processing(&self, _kind: Option<&CefString>, line: Option<&mut CommandLine>) {
            let Some(line) = line else { std::process::abort() };
            // Never the keychain of the person, and nothing from the network in this trial.
            for name in ["use-mock-keychain", "disable-background-networking", "disable-component-update", "disable-sync", "no-first-run"] {
                line.append_switch(Some(&CefString::from(name)));
            }
            // Only for looking at graphics, never for the sandbox or the keychain.
            for name in std::env::var("GRAPHICS").unwrap_or_default().split_whitespace() { assert!(name.contains("gpu") || name.contains("frame") || name.contains("composit") || name.contains("occlu") || name.contains("background")); assert!(!name.contains("sandbox")); line.append_switch(Some(&name.into())) }
            line.append_switch_with_value(Some(&"host-resolver-rules".into()), Some(&"MAP * ~NOTFOUND".into()));
            assert_eq!(line.has_switch(Some(&"use-mock-keychain".into())), 1);
            assert_eq!(line.has_switch(Some(&"no-sandbox".into())), 0, "never without the sandbox");
        }
    }
}
wrap_task! {
    struct Do { line: String, s: Arc<Mutex<usize>> }
    impl Task { fn execute(&self) { let s = unsafe { &*(*self.s.lock().unwrap() as *const State) }; obey(s, &self.line) } }
}
fn obey(s: &State, line: &str) {
    let mut w = line.split(' ');
    let what = w.next().unwrap_or("");
    let rest: Vec<&str> = w.collect();
    let n = |i: usize| rest.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.);
    let text = |i: usize| CefString::from(String::from_utf8(rest.get(i).unwrap_or(&"").as_bytes().chunks(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()).unwrap_or_default().as_str());
    let Some(b) = s.browser.borrow().clone() else { return };
    let Some(h) = b.host() else { return };
    let mouse = |m: usize| MouseEvent { x: n(0) as i32, y: n(1) as i32, modifiers: n(m) as u32 };
    let none = Range { from: u32::MAX, to: u32::MAX };
    match what {
        "size" => { s.size.set(Size3 { w: n(0) as i32, h: n(1) as i32, scale: n(2) as f32 }); h.notify_screen_info_changed(); h.was_resized() }
        "move" => h.send_mouse_move_event(Some(&mouse(2)), 0),
        "leave" => h.send_mouse_move_event(Some(&mouse(2)), 1),
        "press" | "release" => h.send_mouse_click_event(Some(&mouse(2)), if n(3) == 2. { MouseButtonType::RIGHT } else { MouseButtonType::LEFT }, (what == "release") as i32, n(4).max(1.) as i32),
        "wheel" => h.send_mouse_wheel_event(Some(&mouse(4)), n(2) as i32, n(3) as i32),
        "focus" => h.set_focus(n(0) as i32),
        "hidden" => h.was_hidden(n(0) as i32),
        // key <down|char|up> <native> <char> <plain char> <modifiers>
        "key" => {
            let kind = match rest[0] { "down" => KeyEventType::RAWKEYDOWN, "char" => KeyEventType::CHAR, _ => KeyEventType::KEYUP };
            h.send_key_event(Some(&KeyEvent { type_: kind, native_key_code: n(1) as i32, character: n(2) as u16, unmodified_character: n(3) as u16, modifiers: n(4) as u32, ..Default::default() }))
        }
        "compose" => { let t = text(0); let len = n(1) as u32; h.ime_set_composition(Some(&t), None, Some(&none), Some(&Range { from: len, to: len })) }
        "commit" => h.ime_commit_text(Some(&text(0)), Some(&none), 0),
        "script" => if let Some(f) = b.main_frame() { f.execute_java_script(Some(&text(0)), None, 0) },
        "begin" => h.send_external_begin_frame(),
        "redraw" => h.invalidate(PaintElementType::VIEW),
        "stats" => { let p = s.pool.borrow(); say(format_args!("stats frames={} dropped={} plain={} copy_us={}", p.count, p.dropped, s.plain.get(), p.micros / p.count.max(1))) }
        "quit" => h.close_browser(1),
        _ => say(format_args!("unknown {what}")),
    }
}

fn main() {
    let mut own = std::env::args().skip(1);
    let (url, port, data) = (own.next().unwrap(), own.next().unwrap(), own.next().unwrap());
    let loader = library_loader::LibraryLoader::new(&std::env::current_exe().unwrap(), false);
    assert!(loader.load());
    let main = MainThreadMarker::new().unwrap();
    let _app: Retained<NSApplication> = unsafe { msg_send![Application::class(), sharedApplication] };
    let _ = main;
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let mut app = Host::new();
    // Chromium doesn't see our own arguments.
    let program = std::ffi::CString::new(std::env::args().next().unwrap()).unwrap();
    let mut argv = [program.as_ptr() as *mut _, std::ptr::null_mut()];
    let args = MainArgs { argc: 1, argv: argv.as_mut_ptr() };
    let settings = Settings { windowless_rendering_enabled: 1, no_sandbox: 0, root_cache_path: data.as_str().into(), log_severity: if std::env::var("DEBUG").is_ok() { LogSeverity::VERBOSE } else { LogSeverity::DEFAULT }, log_file: format!("{data}/log.txt").as_str().into(), background_color: 0xffff_ffff, ..Default::default() };
    if initialize(Some(&args), Some(&settings), Some(&mut app), std::ptr::null_mut()) != 1 { say(format_args!("failed initialize")); std::process::exit(2) }
    let device = MTLCreateSystemDefaultDevice().unwrap();
    let queue = device.newCommandQueue().unwrap();
    let port = surfaces::Sender::connect(&port).expect("the port of the app");
    let state = Rc::new(State { size: Cell::new(Size3 { w: 800, h: 600, scale: 2. }), browser: RefCell::default(), plain: Cell::new(0),
        pool: RefCell::new(Pool { device, queue, own: vec![], size: (0, 0), port, next: 0, count: 0, dropped: 0, micros: 0 }) });
    let own = state.clone();
    WHEN_READY.replace(Some(Box::new(move || {
    let state = own;
    let info = WindowInfo { shared_texture_enabled: std::env::var("PLAIN").is_err() as i32, external_begin_frame_enabled: std::env::var("EXTERNAL").is_ok() as i32, ..Default::default() }.set_as_windowless(std::ptr::null_mut());
    let page = BrowserSettings { windowless_frame_rate: 60, background_color: 0xffff_ffff, ..Default::default() };
    let b = browser_host_create_browser_sync(Some(&info), Some(&mut Page::new(state.clone())), Some(&url.as_str().into()), Some(&page), None, None);
    say(format_args!("{}", if b.is_some() { "ready" } else { "failed browser" }));
    state.browser.replace(b);
    })));
    when_ready();
    let address = Arc::new(Mutex::new(Rc::as_ptr(&state) as usize));
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) { post_task(ThreadId::UI, Some(&mut Do::new(line, address.clone()))); }
        // The app is gone.
        post_task(ThreadId::UI, Some(&mut Do::new("quit".into(), address.clone())));
    });
    run_message_loop();
    drop(state);
    shutdown();
}
#[allow(unused)] fn _t(_: &CFType) {}
