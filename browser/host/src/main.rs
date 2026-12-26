//! Runs Chromium without a window of its own, for the browser pane of the app.
//!
//! It takes [`Ask`]s from its standard input, and leaves when that ends. It starts Chromium's other programs from
//! itself. The sandbox is always on, and nothing here can switch it off.

mod clipboard;
mod events;
mod input;
mod keys;
#[cfg(target_os = "macos")]
mod mac;
mod menus;
mod options;
mod page;
mod pages;
mod pictures;
mod questions;
mod quiet;
mod refused;
mod sandbox;
#[cfg(target_os = "macos")]
mod surfaces;
mod tell;
mod tools;

use std::io;
use std::process::exit;
use std::sync::{Arc, Mutex};

use cef::{args::Args, *};
use paseo_browser_link::{Ask, Tell, receive};

use options::{Options, USAGE};
use tell::tell;

wrap_app! {
    struct Startup {
        options: Option<Options>,
    }

    impl App {
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(FirstProgram::new())
        }

        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            // Only the first program has options. It hands on to the others what they need.
            let (Some(line), Some(options)) = (command_line, &self.options) else { return };
            for switch in quiet::SWITCHES {
                line.append_switch(Some(&(*switch).into()));
            }
            for (switch, value) in quiet::values().into_iter().chain(values(options)) {
                line.append_switch_with_value(Some(&switch.into()), Some(&value.as_str().into()));
            }
            // Neither of these may ask for the user's keys: this and `password-store`.
            line.append_switch(Some(&"use-mock-keychain".into()));
        }
    }
}

fn values(options: &Options) -> Vec<(&'static str, String)> {
    let mut values = vec![
        ("password-store", "basic".to_owned()),
        ("disable-blink-features", refused::MISSING.to_owned()),
    ];
    if cfg!(target_os = "linux") {
        // It never opens a window, so it needs neither X11 nor Wayland.
        values.push(("ozone-platform", "headless".into()));
    }
    if options.only_local {
        let rules = "MAP * ~NOTFOUND , EXCLUDE localhost , EXCLUDE 127.0.0.1";
        values.push(("host-resolver-rules", rules.into()));
    }
    if let Some(file) = &options.net_log {
        values.push(("log-net-log", file.to_string_lossy().into_owned()));
    }
    values
}

wrap_browser_process_handler! {
    struct FirstProgram {}

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            quiet::set_profile();
            refused::refuse();
            clipboard::open();
            tell(&Tell::Ready { version: version() });
            std::thread::spawn(|| {
                for ask in receive::<Ask>(io::stdin().lock()) {
                    match ask {
                        Ok(ask) => post(ask),
                        Err(error) => eprintln!("Not understood: {error}"),
                    }
                }
                post(Ask::Quit);
            });
        }

        fn on_already_running_app_relaunch(
            &self,
            _command_line: Option<&mut CommandLine>,
            _current_directory: Option<&CefString>,
        ) -> std::os::raw::c_int {
            // A second program with the same folder. Without this, Chromium would open a window for it here.
            1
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
                pages::perform(ask);
            }
        }
    }
}

fn post(ask: Ask) {
    let mut task = Perform::new(Arc::new(Mutex::new(Some(ask))));
    post_task(ThreadId::UI, Some(&mut task));
}

unsafe extern "C" {
    // The crate leaves this one out.
    fn cef_version_info(entry: std::os::raw::c_int) -> std::os::raw::c_int;
}

/// Chromium's version.
fn version() -> String {
    // SAFETY: it only gives a number of the loaded library. 4 to 7 are the parts of Chromium's version.
    let part = |entry| unsafe { cef_version_info(entry) }.to_string();
    (4..8).map(part).collect::<Vec<_>>().join(".")
}

/// Has the system write down nothing of a program here that crashes.
///
/// Linux closes the connections of a program only after its memory was written down or given to a program that collects
/// it. Until then nobody notices the crash, and that can take long. There may also be passwords in it.
#[cfg(target_os = "linux")]
fn leave_no_dumps() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

    let limit = Rlimit {
        // Such a collecting program gets a dump also with 0. Only 1 means that it gets none.
        current: Some(1),
        ..getrlimit(Resource::Core)
    };
    if let Err(error) = setrlimit(Resource::Core, limit) {
        eprintln!("A crash may be noticed late: {error}");
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(sandbox::TRY) {
        exit(i32::from(!sandbox::attempt()));
    }
    #[cfg(target_os = "linux")]
    leave_no_dumps();
    // With one of these, the program that draws connects to the screen and gives up its sandbox for that.
    for screen in ["DISPLAY", "WAYLAND_DISPLAY"] {
        // SAFETY: there is only this thread yet.
        unsafe { std::env::remove_var(screen) };
    }
    #[cfg(target_os = "macos")]
    let _framework = mac::prepare();
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut Startup::new(None)),
        std::ptr::null_mut(),
    );
    if code >= 0 {
        // This was one of Chromium's other programs. On a Mac they have a file of their own.
        exit(code);
    }
    let Some(options) = Options::read(std::env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        exit(2);
    };
    if !sandbox::is_there() {
        tell(&Tell::NoSandbox);
        exit(3);
    }
    #[cfg(not(target_os = "macos"))]
    if options.surfaces_to.is_some() {
        eprintln!("{USAGE}");
        exit(2);
    }
    #[cfg(target_os = "macos")]
    if let Some(port) = &options.surfaces_to
        && let Err(error) = surfaces::Studio::open(port)
    {
        eprintln!("The app cannot get surfaces: {error}");
        exit(1);
    }
    let data = options.data.to_string_lossy();
    let settings = Settings {
        no_sandbox: 0,
        // Chromium itself sees none of the arguments.
        command_line_args_disabled: 1,
        windowless_rendering_enabled: 1,
        root_cache_path: data.as_ref().into(),
        cache_path: data.as_ref().into(),
        log_severity: LogSeverity::WARNING,
        ..Default::default()
    };
    if initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut Startup::new(Some(options))),
        std::ptr::null_mut(),
    ) != 1
    {
        eprintln!("Chromium did not start: {}", get_exit_code());
        exit(1);
    }
    run_message_loop();
    pages::forget();
    shutdown();
}
