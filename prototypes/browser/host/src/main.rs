//! Runs Chromium without a window of its own, for the window of another program.
//!
//! It takes [`Ask`]s from its standard input, and leaves when that ends. It starts Chromium's other programs from
//! itself. The sandbox is always on: where the system does not allow one, Chromium does not start.

mod keys;
mod page;
mod pictures;

use std::io;
use std::sync::{Arc, Mutex};

use browser_link::{Ask, receive};
use cef::{args::Args, *};

wrap_app! {
    struct Startup {}

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            // Only the first program gets them here. It hands on to the others what they need.
            let (Some(line), true) = (command_line, process_type.is_none_or(|name| name.to_string().is_empty())) else {
                return;
            };
            for switch in [
                "no-first-run",
                "disable-background-networking",
                "disable-component-update",
                "disable-sync",
                // Neither of them may ask for the user's keys.
                "use-mock-keychain",
            ] {
                line.append_switch(Some(&switch.into()));
            }
            let mut values = vec![
                ("password-store", "basic"),
                // The trial loads only pages from this machine. This also stops Chromium's own requests.
                ("host-resolver-rules", "MAP * ~NOTFOUND , EXCLUDE localhost , EXCLUDE 127.0.0.1"),
            ];
            if cfg!(target_os = "linux") {
                // It never opens a window, so it needs neither X11 nor Wayland.
                values.push(("ozone-platform", "headless"));
            }
            for (switch, value) in values {
                line.append_switch_with_value(Some(&switch.into()), Some(&value.into()));
            }
        }
    }
}

wrap_task! {
    struct Perform {
        ask: Arc<Mutex<Option<Ask>>>,
    }

    impl Task {
        fn execute(&self) {
            if let Some(ask) = self.ask.lock().ok().and_then(|mut ask| ask.take()) {
                page::perform(ask);
            }
        }
    }
}

fn main() {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut app = Startup::new();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    if code >= 0 {
        // This was one of Chromium's other programs.
        std::process::exit(code);
    }
    let Some(profile) = std::env::args()
        .nth(1)
        .filter(|argument| !argument.starts_with('-'))
    else {
        eprintln!("Give the folder for the browser's data.");
        std::process::exit(2);
    };
    let settings = Settings {
        windowless_rendering_enabled: 1,
        root_cache_path: profile.as_str().into(),
        cache_path: profile.as_str().into(),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    ) != 1
    {
        eprintln!("Chromium did not start: {}", get_exit_code());
        std::process::exit(1);
    }
    std::thread::spawn(|| {
        for ask in receive::<Ask>(io::stdin().lock()) {
            match ask {
                Ok(ask) => post(ask),
                Err(error) => eprintln!("Not understood: {error}"),
            }
        }
        post(Ask::Quit);
    });
    run_message_loop();
    page::forget();
    shutdown();
}

fn post(ask: Ask) {
    post_task(
        ThreadId::UI,
        Some(&mut Perform::new(Arc::new(Mutex::new(Some(ask))))),
    );
}
