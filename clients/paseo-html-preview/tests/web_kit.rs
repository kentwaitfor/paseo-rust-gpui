//! What a page can do in Apple's real web view, with the rules that the app has for it on iOS. It is in no window, so nobody sees it. A web view needs
//! the main thread, so this has a `main` of its own.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::a_page_tells_nobody_anything_and_stays();
    mac::a_page_moves_within_itself();
    mac::the_last_document_counts();
    println!("test result: ok. 3 passed");
}

/// The app has this only on iOS.
#[cfg(target_os = "macos")]
#[path = "../src/page/web_kit.rs"]
mod web_kit;

#[cfg(target_os = "macos")]
use paseo_html_preview::{Document, Guard};

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, MainThreadOnly as _};
    use objc2_foundation::{NSDate, NSError, NSRunLoop, NSString, NSURL};
    use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

    use crate::Document;
    use crate::web_kit::WebKit;

    type Visits = Arc<Mutex<Vec<String>>>;

    fn main_thread() -> MainThreadMarker {
        MainThreadMarker::new().expect("this runs on the main thread")
    }

    fn wait(time: Duration) {
        let until = NSDate::dateWithTimeIntervalSinceNow(time.as_secs_f64());
        NSRunLoop::currentRunLoop().runUntilDate(&until);
    }

    /// What a script gives in the page, as text.
    fn ask(view: &WKWebView, script: &str) -> Option<String> {
        let answer = Rc::new(RefCell::new(None));
        let own = answer.clone();
        let hear = RcBlock::new(move |said: *mut AnyObject, _: *mut NSError| {
            // SAFETY: The system gives an object or nothing.
            let said = unsafe { said.as_ref() };
            let said = said.and_then(|said| said.downcast_ref::<NSString>());
            own.replace(Some(said.map(ToString::to_string)));
        });
        let script = NSString::from_str(&format!("String({script})"));
        // SAFETY: The block has the types that it asks for.
        unsafe { view.evaluateJavaScript_completionHandler(&script, Some(&hear)) };
        let start = Instant::now();
        while answer.borrow().is_none() {
            assert!(start.elapsed() < Duration::from_secs(20), "no answer");
            wait(Duration::from_millis(10));
        }
        answer.take().flatten()
    }

    fn wait_for(view: &WKWebView, script: &str, wanted: &str) {
        let start = Instant::now();
        loop {
            let said = ask(view, script);
            if said.as_deref() == Some(wanted) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{script} gives {said:?}, not {wanted}"
            );
            wait(Duration::from_millis(20));
        }
    }

    /// A server that keeps the first line of what each visitor says.
    fn server() -> (String, Visits) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/x", listener.local_addr().unwrap());
        let visits = Visits::default();
        let own = visits.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut said = String::new();
                if let Ok(stream) = &stream {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    let _ = BufReader::new(stream).read_line(&mut said);
                }
                own.lock().unwrap().push(said);
                let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.and_then(|mut stream| stream.write_all(answer));
            }
        });
        (address, visits)
    }

    pub fn a_page_tells_nobody_anything_and_stays() {
        let (address, visits) = server();
        // Without the rules the same picture does reach the server.
        let main = main_thread();
        // SAFETY: These are plain calls on the main thread.
        let free = unsafe {
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(main),
                Default::default(),
                &WKWebViewConfiguration::new(main),
            )
        };
        let picture = NSString::from_str(&format!("<img src='{address}'>"));
        let base = NSURL::URLWithString(&NSString::from_str("about:blank"));
        // SAFETY: It copies both.
        unsafe { free.loadHTMLString_baseURL(&picture, base.as_deref()) };
        let start = Instant::now();
        while visits.lock().unwrap().is_empty() {
            assert!(start.elapsed() < Duration::from_secs(20), "nobody came");
            wait(Duration::from_millis(20));
        }
        drop(free);
        let (address, visits) = server();

        let web = WebKit::new(main);
        web.load(&Document::new(
            &r#"<body style="color: rgb(1, 2, 3)"><img src="ADDRESS">
            <link rel="stylesheet" href="ADDRESS"><script src="ADDRESS"></script>
            <iframe src="ADDRESS"></iframe>
            <form id="form" action="ADDRESS" method="post"></form>
            <a id="link" href="ADDRESS">away</a><a id="other" href="ADDRESS" target="_blank">new</a>
            <script>
                window.tried = [];
                const attempt = (name, act) => {
                    try { tried.push(name + ":" + act()) } catch { tried.push(name + ":threw") }
                };
                attempt("fetch", () => { fetch("ADDRESS").catch(() => {}); return "" });
                attempt("beacon", () => { navigator.sendBeacon("ADDRESS"); return "" });
                attempt("socket", () => { new WebSocket("ADDRESS".replace("http", "ws")); return "" });
                attempt("open", () => window.open("ADDRESS"));
                attempt("alert", () => alert("hello"));
                attempt("confirm", () => confirm("sure?"));
                attempt("storage", () => { localStorage.setItem("a", "b"); return localStorage.getItem("a") });
                form.submit();
                link.click();
                other.click();
                setTimeout(() => { location.href = "ADDRESS" }, 50);
                setTimeout(() => { location.href = "data:text/html,elsewhere" }, 100);
                setTimeout(() => { location.href = "file:///etc/hosts" }, 150);
                setTimeout(() => { window.isDone = true }, 400);
            </script>"#
                .replace("ADDRESS", &address),
        ));
        wait_for(web.view(), "window.isDone", "true");
        wait(Duration::from_millis(500));
        let tried = ask(web.view(), "tried.join(' ')").unwrap();
        for wanted in ["open:null", "alert:undefined", "confirm:false", "storage:b"] {
            assert!(tried.contains(wanted), "{tried}");
        }
        wait(Duration::from_millis(1500));
        let visits = visits.lock().unwrap();
        // WebKit connects ahead to where a pressed link leads, before it asks whether the page may go
        // there. So the server sees a connection, but nobody says anything on it.
        let is_silent = visits.iter().all(String::is_empty);
        assert!(is_silent, "the server was told something: {visits:?}");
        assert_eq!(ask(web.view(), "location.href").unwrap(), "about:blank");
        let color = ask(web.view(), "getComputedStyle(document.body).color");
        assert_eq!(color.unwrap(), "rgb(1, 2, 3)", "styles in the file count");
        let app = ask(web.view(), "typeof window.webkit?.messageHandlers?.app");
        assert_eq!(app.unwrap(), "undefined");
    }

    pub fn a_page_moves_within_itself() {
        let web = WebKit::new(main_thread());
        web.load(&Document::new(
            "<a id='link' href='#end'>end</a><script>window.kept = 'yes'</script><p id='end'>End",
        ));
        wait_for(web.view(), "window.kept", "yes");
        ask(web.view(), "link.click()");
        wait_for(web.view(), "location.hash", "#end");
        assert_eq!(ask(web.view(), "window.kept").unwrap(), "yes");
    }

    pub fn the_last_document_counts() {
        let web = WebKit::new(main_thread());
        for round in 0..10 {
            for name in ["one", "two", "three"] {
                web.load(&Document::new(&format!("<p id='name'>{name} {round}")));
            }
            let name = "document.getElementById('name')?.textContent";
            wait_for(web.view(), name, &format!("three {round}"));
        }
    }
}
