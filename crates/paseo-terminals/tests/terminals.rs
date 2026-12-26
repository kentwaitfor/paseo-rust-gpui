//! Real programs in terminals, after Paseo's own tests of its terminals.

use std::path::Path;
use std::time::Duration;

use paseo_screen::{Palette, Size};
use paseo_terminals::{
    Attention, CannotStart, Environment, Exit, Host, Id, News, Opened, Reported, Request, Start,
    Starter, Working,
};
use tokio::sync::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::time::timeout;

const LONG: Duration = Duration::from_secs(10);
/// The daemon opens one terminal after the other, so the tests, which run side by side, do too. When several are opened
/// at the same moment, macOS now and then refuses one with the error -6.
static OPENING: Mutex<()> = Mutex::const_new(());

struct Terminals {
    host: Host,
    news: UnboundedReceiver<News>,
}

fn request(id: &str) -> Request {
    let of = |name: &str| (name.to_owned(), std::env::var(name).unwrap_or_default());
    let mut environment = Environment::from([of("PATH"), of("HOME")]);
    environment.insert("SHELL".into(), "/bin/sh".into());
    Request {
        id: Id::new(id),
        cwd: "/tmp".into(),
        workspace: "w".into(),
        name: None,
        title: None,
        command: None,
        environment: Environment::from([("PS1".into(), "$ ".into())]),
        start: Start {
            environment,
            cli: None,
        },
        size: Size::new(80, 24),
        palette: Palette::default(),
    }
}

fn running(id: &str, script: &str) -> Request {
    let arguments = vec!["-c".into(), script.into()];
    Request {
        command: Some(("sh".into(), arguments)),
        ..request(id)
    }
}

impl Terminals {
    fn new() -> Self {
        Self::started_by(Starter {
            program: env!("CARGO_BIN_EXE_paseo-terminal-starter").into(),
            arguments: vec![],
        })
    }

    fn started_by(starter: Starter) -> Self {
        let (listener, news) = unbounded_channel();
        let host = Host::new(starter, move |news| drop(listener.send(news)));
        Self { host, news }
    }

    async fn open(request: Request) -> (Self, Id) {
        let terminals = Self::new();
        let opened = terminals.start(request).await.unwrap();
        (terminals, opened.id)
    }

    async fn start(&self, request: Request) -> Result<Opened, CannotStart> {
        let _one_after_the_other = OPENING.lock().await;
        let started = self.host.start(request).await?;
        Ok(self.host.announce(started).0)
    }

    async fn next<T>(&mut self, wanted: impl Fn(News) -> Option<T>) -> T {
        let next = async {
            loop {
                let news = self.news.recv().await.expect("the host is there");
                if let Some(found) = wanted(news) {
                    return found;
                }
            }
        };
        timeout(LONG, next).await.expect("the news did not come")
    }

    async fn exit(&mut self) -> Exit {
        self.next(|news| match news {
            News::Exited(_, exit) => Some(exit),
            _ => None,
        })
        .await
    }

    async fn title(&mut self) -> Option<String> {
        self.next(|news| match news {
            News::Title(_, title) => Some(title),
            _ => None,
        })
        .await
    }

    fn text(&self, id: &Id) -> String {
        let lines = self.host.lines(id, None, None).unwrap_or_default().lines;
        lines.join("\n").trim_end().to_owned()
    }

    async fn shows(&self, id: &Id, text: &str) {
        let shown = async {
            while !self.text(id).contains(text) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        if timeout(LONG, shown).await.is_err() {
            panic!("{text:?} is not in {:?}", self.text(id));
        }
    }
}

#[tokio::test]
async fn a_shell_runs_what_is_typed() {
    let (terminals, id) = Terminals::open(request("a")).await;
    terminals.shows(&id, "$").await;
    terminals
        .host
        .input(&id, "echo $((40 + 2)) $TERM $PASEO $PWD; tty | cut -c1-5\r");
    terminals
        .shows(&id, "\n42 xterm-256color /tmp\n/dev/\n$")
        .await;
    assert!(terminals.host.has_output(&id));
}

#[tokio::test]
async fn output_comes_after_the_screen_has_it() {
    let (mut terminals, id) = Terminals::open(running("a", "read x; printf 'é%s' 1; read x")).await;
    let before = terminals.host.cut(&id, None).unwrap().revision;
    terminals.host.input(&id, "\r");
    let mut all = String::new();
    while !all.contains("é1") {
        let (text, revision) = terminals
            .next(|news| match news {
                News::Output { text, revision, .. } => Some((text, revision)),
                _ => None,
            })
            .await;
        let cut = terminals.host.cut(&id, None).unwrap();
        assert!(revision > before && revision <= cut.revision);
        all += &text;
    }
    assert!(terminals.text(&id).contains("é1"));
}

#[tokio::test]
async fn programs_get_answers_to_their_questions() {
    for (question, answer) in [
        ("\\033[c", "\x1b[?62;4;22c"),
        ("\\033[5n", "\x1b[0n"),
        ("ab\\033[6n", "\x1b[1;3R"),
        ("\\033]11;?\\007", "\x1b]11;rgb:1818/1b1b/1a1a\x1b\\"),
        ("\\033[?996n", "\x1b[?997;1n"),
    ] {
        let length = answer.len();
        let script = format!(
            "stty raw -echo; printf '{question}'; \
             dd bs=1 count={length} 2>/dev/null | od -An -tx1 | tr -d ' \\n'; echo done; sleep 60"
        );
        let palette = Palette::from_hex(Some("#fafafa"), Some("#181b1a"), None);
        let request = Request {
            palette,
            ..running("a", &script)
        };
        let (terminals, id) = Terminals::open(request).await;
        let bytes: String = answer.bytes().map(|byte| format!("{byte:02x}")).collect();
        terminals.shows(&id, &format!("{bytes}done")).await;
        terminals.host.kill(&id);
    }
}

/// What a program leaves behind can keep the terminal open for ever.
#[tokio::test]
async fn the_end_does_not_wait_for_what_the_program_left_behind() {
    let script = "trap '' HUP; sleep 30 & sleep 0.1; echo over; exit 3";
    let (mut terminals, _) = Terminals::open(running("a", script)).await;
    let exit = timeout(Duration::from_secs(5), terminals.exit()).await;
    let exit = exit.expect("it waited");
    assert_eq!(exit.code, Some(3));
    assert_eq!(exit.last_lines, ["over"]);
}

#[tokio::test]
async fn a_program_that_asked_hears_about_new_colors() {
    let script = "stty raw -echo; printf '\\033[?2031hready'; dd bs=1 count=9 2>/dev/null | od -An -c; sleep 60";
    let (terminals, id) = Terminals::open(running("a", script)).await;
    terminals.shows(&id, "ready").await;
    terminals
        .host
        .set_palette(&id, Palette::from_hex(None, Some("#111"), None));
    terminals
        .host
        .set_palette(&id, Palette::from_hex(None, Some("#fff"), None));
    terminals.shows(&id, "9   9   7   ;   2   n").await;
}

#[tokio::test]
async fn a_terminal_changes_its_size() {
    let script = "trap 'stty size' WINCH; stty size; while :; do sleep 0.05; done";
    let request = Request {
        size: Size::new(100, 30),
        ..running("a", script)
    };
    let (terminals, id) = Terminals::open(request).await;
    terminals.shows(&id, "30 100").await;
    let before = terminals.host.cut(&id, None).unwrap();
    terminals.host.resize(&id, Size::new(60, 20));
    let after = terminals.host.cut(&id, None).unwrap();
    assert!(after.revision > before.revision);
    assert_eq!(after.saved.size, Size::new(60, 20));
    terminals.shows(&id, "20 60").await;
}

#[tokio::test]
async fn a_program_can_change_its_title() {
    let script = "sleep 0.1; printf '\\033]2;one\\007\\033]2;two\\007'; read x; printf '\\033]0; \\007'; read x";
    let request = Request {
        command: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
        ..request("a")
    };
    let (mut terminals, id) = Terminals::open(request).await;
    let first = terminals.next(|news| match news {
        News::Opened { title, .. } => Some(title),
        _ => None,
    });
    assert!(first.await.unwrap().starts_with("sh -c sleep 0.1;"));
    assert_eq!(terminals.title().await.as_deref(), Some("two"));
    terminals.host.input(&id, "\r");
    assert_eq!(terminals.title().await, None);
}

#[tokio::test]
async fn what_a_program_writes_at_once_is_not_missed() {
    let request = Request {
        command: Some((
            "/bin/sh".into(),
            vec!["-c".into(), "printf x; read y".into()],
        )),
        ..request("a")
    };
    let (mut terminals, _) = Terminals::open(request).await;
    let opened = terminals.next(|news| match news {
        News::Opened { has_written, .. } => Some(has_written),
        _ => None,
    });
    if !opened.await {
        let output = terminals.next(|news| matches!(news, News::Output { .. }).then_some(()));
        output.await;
    }
}

#[tokio::test]
async fn a_title_that_somebody_chose_stays() {
    let script = "printf '\\033]2;one\\007ready'; read x; printf '\\033]2;two\\007more'; sleep 60";
    let (mut terminals, id) = Terminals::open(running("a", script)).await;
    terminals.shows(&id, "ready").await;
    assert!(terminals.host.choose_title(&id, "  "));
    assert!(terminals.host.choose_title(&id, " mine "));
    assert!(!terminals.host.choose_title(&Id::new("b"), "mine"));
    assert_eq!(terminals.title().await.as_deref(), Some("mine"));
    terminals.host.input(&id, "\r");
    terminals.shows(&id, "more").await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    while let Ok(news) = terminals.news.try_recv() {
        assert!(!matches!(news, News::Title(..)), "{news:?}");
    }
}

#[tokio::test]
async fn the_end_tells_the_code_and_the_last_words() {
    let script =
        "sleep 0.1; i=0; while [ $i -lt 20 ]; do echo line $i; i=$((i+1)); done; echo; exit 7";
    let (mut terminals, id) = Terminals::open(running("a", script)).await;
    let exit = terminals.exit().await;
    assert_eq!((exit.code, exit.signal), (Some(7), None));
    let lines: Vec<_> = (8..20).map(|number| format!("line {number}")).collect();
    assert_eq!(exit.last_lines, lines);
    assert_eq!(terminals.host.cut(&id, None), None);

    let (mut terminals, _) = Terminals::open(running("a", "sleep 0.1; kill -9 $$")).await;
    let exit = terminals.exit().await;
    assert_eq!((exit.code, exit.signal), (Some(0), Some(9)));
}

#[tokio::test]
async fn a_program_that_fails_at_once_still_had_a_terminal() {
    let mut terminals = Terminals::new();
    let failing = Request {
        command: Some(("false".into(), vec![])),
        ..request("a")
    };
    let opened = terminals.start(failing).await.unwrap();
    assert!(
        matches!(terminals.news.recv().await, Some(News::Opened { terminal, .. }) if terminal == opened)
    );
    assert_eq!(terminals.exit().await.code, Some(1));
    assert_eq!(terminals.host.lines(&opened.id, None, None), None);
}

#[tokio::test]
async fn a_missing_program_gets_no_terminal() {
    let terminals = Terminals::new();
    for (program, path) in [
        ("absent-program", "/bin:/usr/bin"),
        ("./absent", ""),
        ("sh", "/absent"),
        ("/tmp", ""),
    ] {
        let mut request = Request {
            command: Some((program.into(), vec![])),
            ..request("a")
        };
        request.environment.insert("PATH".into(), path.into());
        let error = terminals.start(request).await.unwrap_err();
        assert!(matches!(error, CannotStart::NotFound(_)));
        assert_eq!(error.to_string(), format!("{program}: command not found"));
    }
}

#[tokio::test]
async fn a_program_is_found_from_the_folder_of_the_terminal() {
    let folder = Folder::new("relative");
    std::fs::create_dir(folder.0.join("bin")).unwrap();
    folder.program(
        "bin/tool",
        "#!/bin/sh\necho ok in $(basename $PWD)\nsleep 60\n",
    );
    let cwd = folder.0.to_str().unwrap().to_owned();
    let name = folder.0.file_name().unwrap().to_str().unwrap();
    for (program, path) in [
        ("./bin/tool", "/bin:/usr/bin"),
        ("tool", "bin:/bin:/usr/bin"),
    ] {
        let mut request = Request {
            command: Some((program.into(), vec![])),
            cwd: cwd.clone(),
            ..request("a")
        };
        request.environment.insert("PATH".into(), path.into());
        let (terminals, id) = Terminals::open(request).await;
        terminals.shows(&id, &format!("ok in {name}")).await;
        terminals.host.kill(&id);
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_missing_folder_is_told_in_the_terminal() {
    let request = Request {
        cwd: "/absent".into(),
        ..request("a")
    };
    let (mut terminals, _) = Terminals::open(request).await;
    let exit = terminals.exit().await;
    assert_eq!(exit.code, Some(1));
    assert_eq!(
        exit.last_lines,
        ["chdir(2) failed.: No such file or directory"]
    );
}

#[tokio::test]
async fn terminals_are_numbered_by_folder() {
    let terminals = Terminals::new();
    let name = async |id: &str, cwd: &str| {
        let request = Request {
            cwd: cwd.into(),
            ..request(id)
        };
        terminals.start(request).await.unwrap().name
    };
    assert_eq!(name("a", "/tmp").await, "Terminal 1");
    assert_eq!(name("b", "/tmp").await, "Terminal 2");
    assert_eq!(name("c", "/").await, "Terminal 1");
    terminals.host.kill(&Id::new("a"));
    assert_eq!(name("d", "/tmp").await, "Terminal 2");
    let named = Request {
        name: Some("Mine".into()),
        ..request("e")
    };
    assert_eq!(terminals.start(named).await.unwrap().name, "Mine");
}

#[tokio::test]
async fn a_closed_terminal_is_gone_at_once() {
    let (mut terminals, id) =
        Terminals::open(running("a", "trap '' HUP; echo ready; sleep 60")).await;
    terminals.shows(&id, "ready").await;
    terminals.host.kill(&id);
    assert_eq!(terminals.host.cut(&id, None), None);
    terminals.host.input(&id, "x");
    let exit = terminals.exit().await;
    assert_eq!((exit.code, exit.signal), (None, None));
    assert_eq!(exit.last_lines, ["ready"]);
}

#[tokio::test]
async fn a_program_that_does_not_end_is_ended_by_force() {
    let script = "trap '' HUP; echo ready; while :; do sleep 0.1; done";
    let (mut terminals, id) = Terminals::open(running("a", script)).await;
    terminals.shows(&id, "ready").await;
    terminals
        .host
        .end(&id, Duration::from_millis(200), LONG)
        .await;
    let exit = terminals.exit().await;
    assert_eq!((exit.code, exit.signal), (Some(0), Some(9)));

    let (mut terminals, id) = Terminals::open(running("a", "sleep 60")).await;
    terminals.host.end(&id, LONG, LONG).await;
    assert_eq!(terminals.exit().await.signal, Some(1));
}

/// The daemon may run under `nohup`.
#[tokio::test]
async fn a_program_hears_the_signals_that_the_daemon_ignores() {
    let starter = Starter {
        program: "/bin/sh".into(),
        arguments: [
            "-c",
            "trap '' HUP INT; exec \"$0\" \"$@\"",
            env!("CARGO_BIN_EXE_paseo-terminal-starter"),
        ]
        .map(Into::into)
        .into(),
    };
    let mut terminals = Terminals::started_by(starter);
    let running = running("a", "echo ready; sleep 60");
    let id = terminals.start(running).await.unwrap().id;
    terminals.shows(&id, "ready").await;
    terminals.host.end(&id, LONG, LONG).await;
    assert_eq!(terminals.exit().await.signal, Some(1));
}

#[tokio::test]
async fn a_lot_of_input_waits_until_the_program_reads_it() {
    let script = "stty raw -echo; echo ready; sleep 0.5; dd bs=1000 count=300 iflag=fullblock 2>/dev/null | wc -c; sleep 60";
    let script = if cfg!(target_os = "linux") {
        script.to_owned()
    } else {
        script.replace(
            "dd bs=1000 count=300 iflag=fullblock 2>/dev/null",
            "head -c 300000",
        )
    };
    let (terminals, id) = Terminals::open(running("a", &script)).await;
    terminals.shows(&id, "ready").await;
    for _ in 0..30 {
        terminals.host.input(&id, &"0123456789".repeat(1_000));
    }
    terminals.shows(&id, "300000").await;
}

#[tokio::test]
async fn lines_are_counted_from_both_ends() {
    let script = "for i in 1 2 3 4 5; do echo line $i; done; sleep 60";
    let request = Request {
        size: Size::new(20, 4),
        ..running("a", script)
    };
    let (terminals, id) = Terminals::open(request).await;
    terminals.shows(&id, "line 5").await;
    let lines = |start, end| {
        let found = terminals.host.lines(&id, start, end).unwrap();
        assert_eq!(found.total, 6);
        found.lines
    };
    assert_eq!(lines(None, Some(1)), ["line 1", "line 2"]);
    assert_eq!(lines(Some(-3), Some(-2)), ["line 4", "line 5"]);
    assert_eq!(lines(Some(4), Some(99)), ["line 5", ""]);
    assert_eq!(lines(Some(-99), Some(0)), ["line 1"]);
    assert_eq!(lines(Some(3), Some(1)), [""; 0]);
}

#[tokio::test]
async fn escape_stops_an_agent_that_works() {
    let (mut terminals, id) = Terminals::open(running("a", "sleep 60")).await;
    assert!(terminals.host.report(&id, Reported::Working));
    assert!(terminals.host.report(&id, Reported::Idle));
    assert!(terminals.host.clear_attention(&id));
    assert!(!terminals.host.clear_attention(&id));
    terminals.host.report(&id, Reported::Working);
    terminals.host.input(&id, "\x1b[A");
    terminals.host.input(&id, "\x1b");
    assert!(!terminals.host.report(&Id::new("b"), Reported::Idle));
    let mut told = vec![];
    for _ in 0..5 {
        let change = terminals.next(|news| match news {
            News::Activity { before, now, .. } => Some((before, now)),
            _ => None,
        });
        let (before, now) = change.await;
        assert_eq!(
            before.map(|one| one.working),
            told.last().copied().flatten()
        );
        told.push(now.map(|one| one.working));
    }
    let finished = Working::No(Some(Attention::Finished));
    let (working, idle) = (Some(Working::Yes), Some(Working::No(None)));
    assert_eq!(told, [working, Some(finished), idle, working, None]);
}

#[tokio::test]
async fn the_shell_integration_tells_when_a_command_ended() {
    let script = "sleep 0.1; printf '\\033]633;A\\007\\033]633;D;x\\007\\033]633;D;3\\007\\033]633;D\\007.'; sleep 60";
    let (mut terminals, id) = Terminals::open(running("a", script)).await;
    let ended = |news| match news {
        News::CommandFinished(_, code) => Some(code),
        _ => None,
    };
    assert_eq!(terminals.next(ended).await, Some(3));
    assert_eq!(terminals.next(ended).await, None);
    terminals.shows(&id, ".").await;
    assert_eq!(terminals.text(&id), ".");
}

#[tokio::test]
async fn zsh_tells_about_its_commands_and_keeps_the_users_settings() {
    if !Path::new("/bin/zsh").exists() {
        eprintln!("skipped, because zsh is not installed");
        return;
    }
    let folder = Folder::new("zsh");
    std::fs::write(folder.0.join(".zshrc"), "PS1='mine '\n").unwrap();
    let mut request = Request {
        // A temporary folder can have a long path, which has to fit into one line.
        size: Size::new(200, 24),
        ..request("a")
    };
    request
        .start
        .environment
        .insert("SHELL".into(), "/bin/zsh".into());
    let own = folder.0.to_str().unwrap().to_owned();
    request.environment.insert("ZDOTDIR".into(), own.clone());
    let (mut terminals, id) = Terminals::open(request).await;
    terminals.shows(&id, "mine").await;
    terminals.host.input(&id, "echo \"<$ZDOTDIR>\"; false\r");
    let code = terminals.next(|news| match news {
        News::CommandFinished(_, code) => Some(code),
        _ => None,
    });
    assert_eq!(code.await, Some(1));
    terminals.shows(&id, &format!("<{own}>")).await;
}

struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("paseo-terminals-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().canonicalize().unwrap().join(name);
        std::fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    fn program(&self, name: &str, text: &str) {
        use std::os::unix::fs::PermissionsExt as _;
        let file = self.0.join(name);
        std::fs::write(&file, text).unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}
