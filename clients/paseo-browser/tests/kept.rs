//! What is kept of the tabs is what Paseo keeps, so that both can read it.

use paseo_browser::{Browser, BrowserId, Browsers, Device, Icons, Pages, Viewport};
use serde_json::{Value, json};

fn id(text: &str) -> BrowserId {
    BrowserId(text.into())
}

fn record() -> Value {
    json!({
        "profileSlug": "work", "browserId": "one", "url": "https://example.com/", "title": "Example",
        "isLoading": true, "canGoBack": true, "canGoForward": false, "faviconUrl": "https://example.com/icon.png",
        "lastError": "ERR_FAILED", "viewport": { "mode": "fixed", "width": 390, "height": 844 },
        "routingMode": "local", "createdAt": 1700000000123_i64
    })
}

fn kept(record: Value) -> String {
    json!({ "state": { "browsersById": { "one": record } }, "version": 0 }).to_string()
}

fn with(name: &str, value: Value) -> Browsers {
    let mut record = record();
    record[name] = value;
    Browsers::read(Some(&kept(record)))
}

#[test]
fn a_tab_comes_back_at_rest() {
    let browsers = Browsers::read(Some(&kept(record())));
    let mut at_rest = record();
    at_rest["isLoading"] = false.into();
    at_rest["lastError"] = Value::Null;
    let written: Value = serde_json::from_str(&browsers.text()).unwrap();
    assert_eq!(written["state"]["browsersById"]["one"], at_rest);
    assert_eq!(written["version"], 0);
    assert_eq!(
        Browsers::read(Some(&browsers.text())).text(),
        browsers.text()
    );
}

#[test]
fn a_new_tab_has_all_that_paseo_wants() {
    let mut pages = Pages::new(Browsers::default(), Icons::default());
    pages.add(Browser::new(id("one"), None, 5));
    pages.add(Browser::new(id("two"), Some("localhost:3000"), 5));
    let written: Value = serde_json::from_str(&pages.browsers().text()).unwrap();
    assert_eq!(
        written["state"]["browsersById"]["one"],
        json!({
            "profileSlug": "default", "browserId": "one", "url": "about:blank", "title": "", "isLoading": false,
            "canGoBack": false, "canGoForward": false, "faviconUrl": null, "lastError": null,
            "viewport": { "mode": "responsive" }, "createdAt": 5
        })
    );
    assert_eq!(
        written["state"]["browsersById"]["two"]["url"],
        "http://localhost:3000"
    );
}

#[test]
fn older_records_get_what_they_lack() {
    let mut old = record();
    for name in ["profileSlug", "viewport", "routingMode"] {
        old.as_object_mut().unwrap().remove(name);
    }
    let browsers = Browsers::read(Some(&kept(old)));
    let browser = browsers.get(&id("one")).unwrap();
    assert_eq!(browser.viewport, Viewport::Responsive);
    assert_eq!(browser.routing_mode, None);
    assert!(browsers.text().contains(r#""profileSlug":"default""#));
}

#[test]
fn a_profile_that_cannot_be_is_the_default_one() {
    for wrong in [
        json!("Work"),
        json!("a--b"),
        json!("-a"),
        json!("a".repeat(49)),
        json!(""),
        json!(7),
    ] {
        let text = with("profileSlug", wrong).text();
        assert!(text.contains(r#""profileSlug":"default""#), "{text}");
    }
    assert!(
        with("profileSlug", json!("my-work-2"))
            .text()
            .contains("my-work-2")
    );
}

#[test]
fn a_size_is_rounded_and_never_nothing() {
    let size = |width: Value| {
        let viewport = json!({ "mode": "fixed", "width": width, "height": 0.2 });
        with("viewport", viewport)
            .get(&id("one"))
            .map(|browser| browser.viewport)
    };
    assert_eq!(
        size(json!(389.6)),
        Some(Viewport::Fixed {
            width: 390,
            height: 1
        })
    );
    assert_eq!(size(json!(0)), None);
    assert_eq!(size(json!(-5)), None);
}

#[test]
fn anything_else_starts_without_tabs() {
    assert_eq!(with("more", json!(1)), Browsers::default());
    assert_eq!(with("title", Value::Null), Browsers::default());
    assert_eq!(with("faviconUrl", json!(1)), Browsers::default());
    let mut lacking = record();
    lacking.as_object_mut().unwrap().remove("lastError");
    assert_eq!(Browsers::read(Some(&kept(lacking))), Browsers::default());
    assert_eq!(Browsers::read(Some("{")), Browsers::default());
    assert_eq!(Browsers::read(None), Browsers::default());
}

#[test]
fn a_tab_is_called_after_its_title_or_its_place() {
    let mut browser = Browser::new(id("one"), Some("https://example.com/a"), 0);
    assert_eq!(browser.label(), "example.com");
    browser.title = "  A page ".into();
    assert_eq!(browser.label(), "A page");
    assert_eq!(Browser::new(id("one"), None, 0).label(), "about:blank");
}

#[test]
fn devices_are_found_by_their_size() {
    let device = Device::of(Viewport::Fixed {
        width: 834,
        height: 1194,
    })
    .unwrap();
    assert_eq!(device.label(), "iPad Pro 11\" · 834×1194");
    assert_eq!(
        Device::of(Viewport::Responsive).unwrap().label(),
        "Responsive"
    );
    assert_eq!(
        Device::of(Viewport::Fixed {
            width: 1,
            height: 1
        }),
        None
    );
}
