//! Chromium's other programs on a Mac: those that draw, load and run pages. On Linux the main program is all of them.

#[cfg(target_os = "macos")]
fn main() {
    use cef::{args::Args, library_loader::LibraryLoader, sandbox::Sandbox};

    let args = Args::new();
    // Before anything else, so that nothing runs outside of it. It lasts until the program ends.
    let mut sandbox = Sandbox::new();
    sandbox.initialize(args.as_main_args());
    let program = std::env::current_exe().expect("the program knows its own file");
    let framework = LibraryLoader::new(&program, true);
    assert!(framework.load(), "Chromium's library does not load");
    let _ = cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
    let code = cef::execute_process(Some(args.as_main_args()), None, std::ptr::null_mut());
    drop(framework);
    drop(sandbox);
    std::process::exit(code);
}

#[cfg(not(target_os = "macos"))]
fn main() {}
