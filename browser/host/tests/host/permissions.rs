//! What a page may do and what not. All of it is as in Paseo.

use std::collections::BTreeMap;
use std::thread::sleep;
use std::time::{Duration, Instant};

use paseo_browser_link::{Button, PageAsk, PageId, PageTell};
use serde_json::{Value, json};

use crate::input::click;
use crate::program::{Program, serve};

const ONE: PageId = PageId(1);
const TWO: PageId = PageId(2);

const GREEN: [u8; 3] = [0, 128, 0];

const PAGE: &str = "<!doctype html><title>Asks</title>
<body style='margin: 0; background: green'><button style='width: 300px; height: 300px' onclick='press()'>Ask</button>";

fn start() -> Program {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.of(ONE, PageAsk::Focus { focused: true });
    // Chromium drops the input that comes before the first picture.
    program.see(ONE, "the page", |picture| picture.at(350, 200) == GREEN);
    program
}

impl Program {
    /// Has the page do this when somebody presses its button.
    fn press_for(&mut self, script: &str) {
        let press = format!(
            "globalThis.told = null;
             globalThis.press = async () => {{
               try {{ told = await {script} ?? 'done' }} catch (error) {{ told = error.name }}
             }};
             true"
        );
        assert_eq!(self.run(ONE, &press), Ok(true.into()));
        click(self, Button::Left, 100., 100.);
    }

    /// What came of it.
    fn told(&mut self) -> Value {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(Instant::now() < end, "nothing came of it");
            match self.run(ONE, "told").unwrap() {
                Value::Null => sleep(Duration::from_millis(20)),
                told => return told,
            }
        }
    }
}

#[test]
fn a_page_knows_at_once_what_it_may_do() {
    let mut program = start();
    let script = "(async () => {
        const told = {};
        for (const name of ['accelerometer', 'background-fetch', 'background-sync', 'camera',
            'captured-surface-control', 'clipboard-read', 'clipboard-write', 'display-capture', 'geolocation',
            'gyroscope', 'idle-detection', 'keyboard-lock', 'local-fonts', 'local-network', 'local-network-access',
            'loopback-network', 'magnetometer', 'microphone', 'midi', 'notifications', 'payment-handler',
            'periodic-background-sync', 'persistent-storage', 'pointer-lock', 'push', 'screen-wake-lock',
            'storage-access', 'window-management'])
            told[name] = (await navigator.permissions.query({ name, userVisibleOnly: true })).state;
        return told;
    })()";
    let other = |told: Result<Value, String>| {
        let told: BTreeMap<String, String> = serde_json::from_value(told.unwrap()).unwrap();
        assert_eq!(told.len(), 28);
        let others = told.into_iter().filter(|(_, state)| state != "denied");
        json!(others.collect::<BTreeMap<_, _>>())
    };
    // Chromium has no answer of its own for the storage. A page that asks for it is refused.
    let right = json!({ "clipboard-write": "granted", "storage-access": "prompt" });
    assert_eq!(other(program.run(ONE, script)), right);

    // It stays so when another page goes away.
    program.open_fully(TWO, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.of(TWO, PageAsk::Close);
    program.wait_of(TWO, "the end", |tell| {
        matches!(tell, PageTell::Closed).then_some(())
    });
    assert_eq!(other(program.run(ONE, script)), right);
}

#[test]
fn nothing_else_is_allowed_after_a_press_either() {
    let mut program = start();
    let refused = "NotAllowedError";
    for (script, right) in [
        ("Notification.requestPermission()", "denied"),
        (
            "new Promise((done) => navigator.geolocation.getCurrentPosition(done, (error) => done(error.code)))",
            "1",
        ),
        ("navigator.mediaDevices.getDisplayMedia()", refused),
        ("navigator.requestMIDIAccess()", refused),
        ("navigator.requestMIDIAccess({ sysex: true })", refused),
        ("navigator.clipboard.readText()", refused),
        ("navigator.clipboard.read()", refused),
        ("navigator.wakeLock.request('screen')", refused),
        ("getScreenDetails()", refused),
        (
            "new Promise((done) => {
            const sensor = new Accelerometer();
            sensor.onerror = ({ error }) => done(error.name);
            sensor.onactivate = () => done('given');
            sensor.start();
        })",
            refused,
        ),
        ("IdleDetector.requestPermission()", "denied"),
        ("navigator.storage.persist()", "false"),
        // Nobody chose one, or there is none to choose.
        (
            "navigator.usb.requestDevice({ filters: [] })",
            "NotFoundError",
        ),
        ("navigator.serial.requestPort()", "NotFoundError"),
        (
            "navigator.hid.requestDevice({ filters: [] }).then((all) => all.length)",
            "0",
        ),
        ("queryLocalFonts().then((all) => all.length)", "0"),
    ] {
        program.press_for(&format!("Promise.resolve({script}).then(String)"));
        assert_eq!(program.told(), right, "{script}");
    }
    // A machine without them says so before it asks.
    for kind in ["audio", "video"] {
        program.press_for(&format!(
            "navigator.mediaDevices.getUserMedia({{ {kind}: true }})"
        ));
        let told = program.told();
        assert!(told == refused || told == "NotFoundError", "{kind}: {told}");
    }
    program.press_for("document.body.requestPointerLock()");
    program.told();
    assert_eq!(
        program.run(ONE, "document.pointerLockElement"),
        Ok(Value::Null)
    );
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "replaces what is on the clipboard")]
fn a_press_lets_a_page_copy() {
    let mut program = start();
    program.press_for("navigator.clipboard.writeText('from the page')");
    assert_eq!(program.told(), "done");
}

#[test]
fn a_press_lets_a_page_take_the_whole_screen() {
    let mut program = start();
    program.press_for("document.body.requestFullscreen()");
    assert_eq!(program.told(), "done");
}

/// Chromium would crash when a page wants to change a file that it got from one of these.
#[test]
fn a_page_cannot_get_files_to_keep() {
    let mut program = start();
    let pickers = "['showOpenFilePicker', 'showSaveFilePicker', 'showDirectoryPicker'].filter((name) => name in globalThis)";
    assert_eq!(program.run(ONE, pickers), Ok(json!([])));
}
