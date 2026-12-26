//! A page of the browser host in a GPUI window, with one of our menus over it. It plays its own input.
use gpui::prelude::*;
use gpui::{App, Bounds, Context, Entity, NativeView, Window, WindowBounds, WindowOptions, div, px, size};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_foundation::CFRetained;
use objc2_foundation::*;
use objc2_io_surface::*;
use objc2_quartz_core::{CALayer, CATransaction};
use paseo_ui::device::Device;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Name;
use paseo_ui::shell;
use paseo_ui::theme::{Preference, ThemeName};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

const SCALE: f64 = 2.;
static HEARD: Mutex<Vec<String>> = Mutex::new(vec![]);
static SHOWN: AtomicU64 = AtomicU64::new(0);
static KEY_AT: Mutex<Option<Instant>> = Mutex::new(None);
static KEY_TOOK: Mutex<Vec<f64>> = Mutex::new(vec![]);
thread_local! { static LAYER: RefCell<Option<Retained<CALayer>>> = const { RefCell::new(None) }; }

struct Keys { host: RefCell<ChildStdin>, marked: RefCell<String>, plain: RefCell<Option<(u16, u32)>>, is_composing: Cell<bool>, caret: Cell<NSRect> }
impl Keys { fn tell(&self, line: std::fmt::Arguments) { let _ = writeln!(self.host.borrow_mut(), "{line}"); } }
fn hex(t: &str) -> String { t.bytes().map(|b| format!("{b:02x}")).collect() }
fn plain(text: &AnyObject) -> String {
    if let Some(s) = text.downcast_ref::<NSString>() { return s.to_string() }
    text.downcast_ref::<NSAttributedString>().map(|s| s.string().to_string()).unwrap_or_default()
}
fn modifiers(e: &NSEvent) -> u32 {
    let f = e.modifierFlags();
    [(NSEventModifierFlags::Shift, 2), (NSEventModifierFlags::Control, 4), (NSEventModifierFlags::Option, 8), (NSEventModifierFlags::Command, 128)].iter().filter(|(k, _)| f.contains(*k)).map(|(_, v)| v).sum()
}
define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Keys]
    struct PageView;
    unsafe impl NSObjectProtocol for PageView {}
    // Its methods are below.
    unsafe impl NSTextInputClient for PageView {}
    impl PageView {
        #[unsafe(method(isFlipped))] fn flipped(&self) -> bool { true }
        #[unsafe(method(acceptsFirstResponder))] fn first(&self) -> bool { true }
        #[unsafe(method(acceptsFirstMouse:))] fn first_mouse(&self, _: Option<&NSEvent>) -> bool { true }
        #[unsafe(method(setFrameSize:))] fn size(&self, s: NSSize) {
            let _: () = unsafe { msg_send![super(self), setFrameSize: s] };
            if s.width > 1. { self.ivars().tell(format_args!("size {} {} {SCALE}", s.width as i32, s.height as i32)) }
        }
        #[unsafe(method(becomeFirstResponder))] fn gets(&self) -> bool { self.ivars().tell(format_args!("focus 1")); true }
        #[unsafe(method(resignFirstResponder))] fn loses(&self) -> bool { self.ivars().tell(format_args!("focus 0")); true }
        #[unsafe(method(mouseDown:))] fn down(&self, e: &NSEvent) { self.mouse("press", e, 1) }
        #[unsafe(method(mouseUp:))] fn up(&self, e: &NSEvent) { self.mouse("release", e, 1) }
        #[unsafe(method(rightMouseDown:))] fn rdown(&self, e: &NSEvent) { self.mouse("press", e, 2) }
        #[unsafe(method(rightMouseUp:))] fn rup(&self, e: &NSEvent) { self.mouse("release", e, 2) }
        #[unsafe(method(mouseMoved:))] fn moved(&self, e: &NSEvent) { let p = self.at(e); self.ivars().tell(format_args!("move {} {} {}", p.x as i32, p.y as i32, modifiers(e))) }
        #[unsafe(method(mouseDragged:))] fn dragged(&self, e: &NSEvent) { let p = self.at(e); self.ivars().tell(format_args!("move {} {} {}", p.x as i32, p.y as i32, modifiers(e) | 16)) }
        #[unsafe(method(scrollWheel:))] fn wheel(&self, e: &NSEvent) {
            let p = self.at(e); let k = if e.hasPreciseScrollingDeltas() { 1. } else { 40. };
            self.ivars().tell(format_args!("wheel {} {} {} {} 0", p.x as i32, p.y as i32, (e.scrollingDeltaX() * k) as i32, (e.scrollingDeltaY() * k) as i32));
        }
        #[unsafe(method(keyDown:))] fn key(&self, e: &NSEvent) {
            *KEY_AT.lock().unwrap() = Some(Instant::now());
            self.ivars().plain.replace(Some((e.keyCode(), modifiers(e))));
            self.interpretKeyEvents(&NSArray::from_slice(&[e]));
        }
        #[unsafe(method(keyUp:))] fn key_up(&self, e: &NSEvent) {
            // Without its character, CEF takes it for another press.
            let c = e.charactersIgnoringModifiers().and_then(|c| c.to_string().encode_utf16().next()).unwrap_or(0);
            self.ivars().tell(format_args!("key up {} {c} {c} {}", e.keyCode(), modifiers(e)))
        }
        #[unsafe(method(doCommandBySelector:))] fn command(&self, _: Sel) {
            // Such as Delete, Return and the arrows.
            if let Some((code, m)) = self.ivars().plain.take() {
                let c = match code { 36 => 13, 51 => 127, 48 => 9, 53 => 27, 123 => 0xf702, 124 => 0xf703, 125 => 0xf701, 126 => 0xf700, _ => 0 };
                self.ivars().tell(format_args!("key down {code} {c} {c} {m}")); if c == 13 { self.ivars().tell(format_args!("key char {code} {c} {c} {m}")) }
            }
        }
        #[unsafe(method(insertText:replacementRange:))] fn insert(&self, text: &AnyObject, _: NSRange) {
            let k = self.ivars(); let t = plain(text); let key = k.plain.take();
            if !k.is_composing.replace(false) && t.encode_utf16().count() == 1 && let Some((code, m)) = key {
                let c = t.encode_utf16().next().unwrap();
                k.tell(format_args!("key down {code} {c} {c} {m}")); k.tell(format_args!("key char {code} {c} {c} {m}"));
            } else { k.tell(format_args!("commit {}", hex(&t))) }
            k.marked.replace(String::new());
        }
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))] fn mark(&self, text: &AnyObject, chosen: NSRange, _: NSRange) {
            let k = self.ivars(); let t = plain(text); k.is_composing.set(!t.is_empty());
            k.tell(format_args!("compose {} {}", hex(&t), chosen.location)); k.marked.replace(t);
        }
        #[unsafe(method(unmarkText))] fn unmark(&self) { self.ivars().is_composing.set(false); self.ivars().marked.replace(String::new()); }
        #[unsafe(method(hasMarkedText))] fn has_marked(&self) -> Bool { self.ivars().is_composing.get().into() }
        #[unsafe(method(markedRange))] fn marked(&self) -> NSRange { let n = self.ivars().marked.borrow().encode_utf16().count(); if n == 0 { NSRange::new(NSNotFound as usize, 0) } else { NSRange::new(0, n) } }
        #[unsafe(method(selectedRange))] fn selected(&self) -> NSRange { NSRange::new(0, 0) }
        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))] fn part(&self, _: NSRange, _: *mut NSRange) -> Option<Retained<NSAttributedString>> { None }
        #[unsafe(method_id(validAttributesForMarkedText))] fn valid(&self) -> Retained<NSArray<NSString>> { NSArray::new() }
        #[unsafe(method(characterIndexForPoint:))] fn index(&self, _: NSPoint) -> usize { NSNotFound as usize }
        #[unsafe(method(firstRectForCharacterRange:actualRange:))] fn place(&self, _: NSRange, _: *mut NSRange) -> NSRect {
            let r = self.convertRect_toView(self.ivars().caret.get(), None); self.window().map(|w| w.convertRectToScreen(r)).unwrap_or(r)
        }
    }
);
impl PageView {
    fn at(&self, e: &NSEvent) -> NSPoint { self.convertPoint_fromView(e.locationInWindow(), None) }
    fn mouse(&self, what: &str, e: &NSEvent, button: u8) { let p = self.at(e); self.ivars().tell(format_args!("{what} {} {} {} {button} {}", p.x as i32, p.y as i32, modifiers(e), e.clickCount().max(1))) }
}
struct Hold(CFRetained<IOSurfaceRef>);
unsafe impl Send for Hold {}

struct Tab { view: NativeView, menu: Entity<Menu<()>>, shows: bool }
impl Render for Tab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let header = div().relative().h(px(40.)).w(px(120.)).child("Our header").child(self.menu.clone());
        div().size_full().flex().flex_col().bg(gpui::white()).font_family(paseo_ui::font::interface(cx)).child(header)
            .child(div().relative().flex_1().min_h_0().children(self.shows.then(|| self.view.clone())))
    }
}
fn note(t: impl std::fmt::Display) { println!("{t}"); HEARD.lock().unwrap().push(t.to_string()) }
fn heard(t: &str) -> usize { HEARD.lock().unwrap().iter().filter(|l| l.contains(t)).count() }

/// A picture of our own window only.
fn picture(number: isize, file: &str) {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWindowListCreateImage(r: NSRect, o: u32, w: u32, i: u32) -> *mut AnyObject;
        fn CGImageGetWidth(i: *mut AnyObject) -> usize; fn CGImageGetHeight(i: *mut AnyObject) -> usize;
    }
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" { fn CGImageDestinationCreateWithURL(u: &NSURL, t: &NSString, n: usize, o: *const AnyObject) -> *mut AnyObject; fn CGImageDestinationAddImage(d: *mut AnyObject, i: *mut AnyObject, o: *const AnyObject); fn CGImageDestinationFinalize(d: *mut AnyObject) -> bool; }
    unsafe {
        let none = NSRect::new(NSPoint::new(f64::INFINITY, f64::INFINITY), NSSize::new(0., 0.));
        let i = CGWindowListCreateImage(none, 8, number as u32, 1);
        if i.is_null() { return note(format_args!("no picture of the window")) }
        let d = CGImageDestinationCreateWithURL(&NSURL::fileURLWithPath(&NSString::from_str(file)), &NSString::from_str("public.png"), 1, std::ptr::null());
        CGImageDestinationAddImage(d, i, std::ptr::null());
        note(format_args!("picture {}x{} written={}", CGImageGetWidth(i), CGImageGetHeight(i), CGImageDestinationFinalize(d)));
    }
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (host, url, data, out) = (a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone());
    gpui_platform::application().run(move |cx| {
        shell::init(Preference::Always(ThemeName::Light), Device::forgetful(), cx);
        let name = format!("dev.trial.window.{}", std::process::id());
        let port = surfaces::Receiver::new(&name).expect("a port");
        let mut child = Command::new(host).args([&url, &name, &data]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let pid = child.id();
        let input = child.stdin.take().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || { for l in lines.lines().map_while(Result::ok) { if let Some(kind) = l.strip_prefix("cursor ") { let kind = kind.to_owned(); dispatch2::DispatchQueue::main().exec_async(move || { let c = match kind.as_str() { "hand" => NSCursor::pointingHandCursor(), "text" => NSCursor::IBeamCursor(), _ => NSCursor::arrowCursor() }; c.set() }) }
            if !l.starts_with("frame") { note(format_args!("< {l}")) } } note(format_args!("the browser has ended: {:?}", child.wait().map(|s| s.to_string()))) });
        std::thread::spawn(move || loop { let Some((_, s)) = port.next(1000) else { continue }; let s = Hold(s);
            dispatch2::DispatchQueue::main().exec_async(move || { let s = s;
                LAYER.with_borrow(|l| if let Some(l) = l { CATransaction::begin(); CATransaction::setDisableActions(true); let o: &AnyObject = unsafe { &*(&*s.0 as *const IOSurfaceRef).cast() }; unsafe { l.setContents(Some(o)) }; CATransaction::commit(); });
                SHOWN.fetch_add(1, SeqCst); if let Some(t) = KEY_AT.lock().unwrap().take() { KEY_TOOK.lock().unwrap().push(t.elapsed().as_secs_f64() * 1000.) }
            }) });
        let bounds = Bounds::centered(None, size(px(1000.), px(740.)), cx);
        cx.open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), focus: false, ..Default::default() }, move |window, cx| {
            let main = MainThreadMarker::new().unwrap();
            let v = PageView::alloc(main).set_ivars(Keys { host: RefCell::new(input), marked: RefCell::default(), plain: RefCell::default(), is_composing: Cell::new(false), caret: Cell::new(NSRect::ZERO) });
            let v: Retained<PageView> = unsafe { msg_send![super(v), init] };
            let layer = CALayer::new(); layer.setContentsScale(SCALE); layer.setContentsGravity(unsafe { objc2_quartz_core::kCAGravityTopLeft }); layer.setMasksToBounds(true);
            let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(objc2::AnyThread::alloc(), NSRect::ZERO, NSTrackingAreaOptions::MouseMoved | NSTrackingAreaOptions::ActiveInKeyWindow | NSTrackingAreaOptions::InVisibleRect, Some(&v), None) }; v.addTrackingArea(&area);
            v.setLayer(Some(&layer)); v.setWantsLayer(true); LAYER.replace(Some(layer));
            let native = unsafe { NativeView::new(NonNull::from(&*v).cast(), window, cx) }.expect("a native view");
            native.set_background(gpui::white(), cx);
            let menu = cx.new(|cx| { let mut m = Menu::new(Name::new("menu"), Opens::Below, cx); let item = |n: &'static str| Entry::from(Item::new(Name::new(n), n, ())); m.show(vec![item("First of ours"), item("Second of ours"), item("Third of ours")], cx); m });
            let tab = cx.new(|cx| { cx.subscribe(&menu, |_, _, e: &MenuEvent<()>, _| if matches!(e, MenuEvent::Opened) { note("menu opened") } else { note("menu closed or chosen") }).detach(); Tab { view: native, menu, shows: true } });
            play(tab.clone(), v, out, pid, window, cx);
            tab
        }).detach();
    });
}
fn play(tab: Entity<Tab>, v: Retained<PageView>, out: String, pid: u32, window: &mut Window, cx: &mut App) {
    window.spawn(cx, async move |cx| {
        let main = MainThreadMarker::new().unwrap(); let app = NSApplication::sharedApplication(main);
        macro_rules! wait { ($ms:expr) => { cx.background_executor().timer(Duration::from_millis($ms)).await } }
        wait!(3500);
        let w = v.window().unwrap(); let number = w.windowNumber();
        let mouse = |kind: NSEventType, x: f64, y: f64| { let p = v.convertPoint_toView(NSPoint::new(x, y), None);
            let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(kind, p, NSEventModifierFlags::empty(), NSProcessInfo::processInfo().systemUptime(), number, None, 0, 1, 1.).unwrap(); app.postEvent_atStart(&e, false) };
        let click = |x, y| { mouse(NSEventType::MouseMoved, x, y); mouse(NSEventType::LeftMouseDown, x, y); mouse(NSEventType::LeftMouseUp, x, y) };
        let key = |t: &str, code: u16| for kind in [NSEventType::KeyDown, NSEventType::KeyUp] { let s = NSString::from_str(t);
            let e = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(kind, NSPoint::ZERO, NSEventModifierFlags::empty(), NSProcessInfo::processInfo().systemUptime(), number, None, &s, &s, false, code).unwrap(); app.postEvent_atStart(&e, false) };
        note(format_args!("window scale {} view {:?} shown {}", w.backingScaleFactor(), v.frame().size, SHOWN.load(SeqCst)));
        let check = |what: &str, ok: bool| note(format_args!("{} {what}", if ok { "OK  " } else { "FAIL" }));
        click(60., 110.); wait!(500); check("a click reaches the page at the right place", heard("clicked 1 60 110") == 1);
        click(220., 110.); wait!(400);
        for (t, c) in [("h", 4), ("e", 14), ("y", 16)] { key(t, c); wait!(150) } check("keys reach the page", heard("typed hey") == 1);
        key("\u{7f}", 51); wait!(200); check("Delete removes one letter", heard("typed") == 4 && HEARD.lock().unwrap().iter().rfind(|l| l.contains("typed")).is_some_and(|l| l.ends_with("typed he")));
        for (x, y, name, c) in [(290., 110., "text", NSCursor::IBeamCursor()), (480., 100., "hand", NSCursor::pointingHandCursor()), (900., 30., "arrow", NSCursor::arrowCursor())] {
            let p = v.convertPoint_toView(NSPoint::new(x, y), None);
            // Moves made by hand don't reach a tracking area, so the view gets this one directly.
            v.mouseMoved(&NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(NSEventType::MouseMoved, p, NSEventModifierFlags::empty(), 0., number, None, 0, 0, 0.).unwrap());
            wait!(350); check(&format!("the pointer becomes: {name}"), NSCursor::currentCursor() == c); let last = HEARD.lock().unwrap().iter().rfind(|l| l.starts_with("< cursor")).cloned(); note(format_args!("   last told: {last:?}"));
        }
        // What an input method does. A real one is not started here.
        let none = NSRange::new(NSNotFound as usize, 0); let t = NSString::from_str("にほん");
        let _: () = unsafe { msg_send![&*v, setMarkedText: &*t, selectedRange: NSRange::new(3, 0), replacementRange: none] }; wait!(250); check("a composition shows", heard("typed heにほん") == 1);
        let t = NSString::from_str("日本"); let _: () = unsafe { msg_send![&*v, insertText: &*t, replacementRange: none] }; wait!(250); check("and is replaced", heard("typed he日本") == 1);
        picture(number, &format!("{out}/window-1.png"));
        cx.update(|window, cx| tab.update(cx, |t, cx| t.menu.update(cx, |m, cx| m.open(window, cx)))).unwrap(); wait!(600);
        picture(number, &format!("{out}/window-2-menu.png"));
        let before = heard("clicked"); click(60., 110.); wait!(500);
        note(format_args!("a click at the button with the menu open: page heard {} more", heard("clicked") - before));
        cx.update(|window, cx| tab.update(cx, |t, cx| t.menu.update(cx, |m, cx| m.open(window, cx)))).unwrap(); wait!(400);
        let before = heard("clicked") + heard("menu closed"); click(60., 20.); wait!(400);
        note(format_args!("a click on the menu itself: page {}, menu {}", heard("clicked"), heard("menu closed"))); let _ = before;
        v.ivars().tell(format_args!("script {}", hex("moves.className='on'")));
        wait!(800); let n = SHOWN.load(SeqCst); wait!(3000); let n2 = SHOWN.load(SeqCst); note(format_args!("moving: {:.1} pictures a second set in the window", (n2 - n) as f64 / 3.));
        let usage = Command::new("/bin/ps").args(["-axo", "pid,ppid,%cpu,rss"]).output().unwrap(); let me = std::process::id();
        let (mut c, mut m) = (0., 0.); for l in String::from_utf8_lossy(&usage.stdout).lines().skip(1) { let f: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect(); if f.len() == 4 { if f[0] == me as f64 { note(format_args!("our app: {}% {} MB", f[2], (f[3] / 1024.) as i32)) } if f[0] == pid as f64 || f[1] == pid as f64 { c += f[2]; m += f[3] / 1024. } } }
        note(format_args!("browser, all programs: {c:.1}% {m:.0} MB"));
        cx.update(|window, _| window.resize(size(px(1200.), px(840.)))).unwrap(); wait!(900); note(format_args!("view after resize {:?}", v.frame().size)); picture(number, &format!("{out}/window-3-resized.png"));
        cx.update(|_, cx| tab.update(cx, |t, cx| { t.shows = false; cx.notify() })).unwrap(); wait!(400); note(format_args!("hidden with its tab: {}", v.isHiddenOrHasHiddenAncestor())); picture(number, &format!("{out}/window-4-hidden.png"));
        cx.update(|_, cx| tab.update(cx, |t, cx| { t.shows = true; cx.notify() })).unwrap(); wait!(400); note(format_args!("comes back: {}", !v.isHiddenOrHasHiddenAncestor()));
        // The wheel, 120 points down in the middle of the page. Its event gets the place on the screen.
        {
            #[link(name = "CoreGraphics", kind = "framework")]
            unsafe extern "C" { fn CGEventCreateScrollWheelEvent2(s: *const AnyObject, u: u32, n: u32, a: i32, b: i32, c: i32) -> *mut AnyObject; fn CGEventSetLocation(e: *mut AnyObject, p: NSPoint); fn CGEventSetIntegerValueField(e: *mut AnyObject, f: u32, v: i64); }
            // An event made by hand belongs to no window, so its place on the screen counts as the one in the window.
            let p = v.convertPoint_toView(NSPoint::new(300., 400.), None); let high = NSScreen::screens(main).objectAtIndex(0).frame().size.height;
            let e = unsafe { let e = CGEventCreateScrollWheelEvent2(std::ptr::null(), 0, 1, -120, 0, 0); CGEventSetLocation(e, NSPoint::new(p.x, high - p.y)); for f in [91, 92] { CGEventSetIntegerValueField(e, f, number as i64) } e };
            let e: Option<Retained<NSEvent>> = unsafe { { #[repr(transparent)] struct Event(*mut AnyObject); unsafe impl objc2::Encode for Event { const ENCODING: objc2::Encoding = objc2::Encoding::Pointer(&objc2::Encoding::Struct("__CGEvent", &[])); } msg_send![objc2::class!(NSEvent), eventWithCGEvent: Event(e)] } };
            let e = e.unwrap(); w.sendEvent(&e);
            wait!(900); check("the wheel scrolls the page", heard("scrolled 120") >= 1); picture(number, &format!("{out}/window-6-wheel.png"));
        }
        note(format_args!("key until picture, ms: {:?}", KEY_TOOK.lock().unwrap().iter().map(|t| (t * 10.).round() / 10.).collect::<Vec<_>>()));
        let _ = Command::new("/bin/kill").args(["-9", &pid.to_string()]).status(); wait!(1000); check("our app goes on after the browser was killed", heard("the browser has ended") == 1);
        picture(number, &format!("{out}/window-5-killed.png"));
        cx.update(|_, cx| cx.quit()).unwrap();
    }).detach();
}
