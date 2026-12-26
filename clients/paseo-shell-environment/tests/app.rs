//! An app that asks a stand-in for a shell, from its start to the answer. This program is all of them.

#[cfg(unix)]
fn main() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    use std::{env, fs};

    use paseo_shell_environment::{of_shell, print_if_asked};

    if print_if_asked() {
        return;
    }
    let app = "PASEO_TEST_APP";
    if env::var_os(app).is_some() {
        let answer = of_shell().unwrap();
        assert!(answer.is_from_shell, "{answer:?}");
        assert_eq!(answer.variables["PATH"], "/tools:/usr/bin:/bin");
        return;
    }
    let shell = env::temp_dir().join(format!("paseo-shell-app-{}", std::process::id()));
    fs::write(
        &shell,
        "#!/bin/sh\nexport PATH=\"/tools:$PATH\"\neval \"$4\"",
    )
    .unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
    let done = Command::new(env::current_exe().unwrap())
        .env(app, "1")
        .env("SHELL", &shell)
        .env("PATH", "/usr/bin:/bin")
        .status();
    fs::remove_file(shell).unwrap();
    assert!(done.unwrap().success());
}

#[cfg(not(unix))]
fn main() {}
