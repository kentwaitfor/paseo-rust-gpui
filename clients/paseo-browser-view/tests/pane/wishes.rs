//! What a page asks of its window.

use gpui::AnyWindowHandle;
#[cfg(not(target_os = "macos"))]
use gpui::ClipboardItem;
#[cfg(not(target_os = "macos"))]
use paseo_browser_link::{Copied, Edit};
use paseo_browser_link::{FileWish, Held, Key, Menu, Message, Place, QuestionId, Writing};
use paseo_ui::question::{NO, QUESTION, YES};

use super::*;

const ASKED: QuestionId = QuestionId(3);
const WINDOW: PageId = PageId(900);

impl Person {
    fn is_in_page(&mut self) {
        self.has_no_mac();
        self.driver.click_at(at(100., BAR + 50.));
        self.asked();
    }

    /// Whether the page got it since the last time.
    fn gets_key(&self, name: &str) -> bool {
        let is_key =
            |ask: &PageAsk| matches!(ask, PageAsk::KeyDown { key, .. } if key.name == name);
        self.asked_of_page().iter().any(is_key)
    }

    fn says(&mut self, asks: bool) {
        let message = Message {
            text: "Really?".into(),
            asks,
        };
        self.tells(PageTell::Says {
            question: ASKED,
            message,
        });
    }

    fn copied(&mut self) -> Option<String> {
        let copied = self.driver.update(|_, cx| cx.read_from_clipboard());
        copied.and_then(|item| item.text())
    }

    fn windows(&mut self) -> Vec<AnyWindowHandle> {
        self.driver.update(|_, cx| cx.windows())
    }
}

fn answer(yes: bool) -> PageAsk {
    PageAsk::Answer {
        question: ASKED,
        yes,
    }
}

#[test]
fn the_menu_opens_in_the_page_and_does_what_it_says() {
    let mut person = Person::at(None);
    person.is_in_page();
    let menu = Menu {
        link: Some("https://example.com/a".into()),
        writing: Some(Writing {
            can_cut: false,
            can_copy: false,
        }),
        ..Menu::default()
    };
    let opens = PageTell::Menu {
        at: Point { x: 30., y: 40. },
        menu,
    };
    person.tells(opens.clone());
    let menu = person.driver.find(&names::PAGE_MENU).expect("the menu");
    assert_eq!(menu.origin, at(30., BAR + 40.));
    person.driver.click(&names::page_menu_item(1));
    assert_eq!(person.copied().as_deref(), Some("https://example.com/a"));
    assert!(person.driver.find(&names::PAGE_MENU).is_none());
    // For the page nothing happened to the keyboard.
    assert!(
        !person
            .asked_of_page()
            .contains(&PageAsk::Focus { focused: false })
    );
    // Without a selection there is nothing to cut.
    person.tells(opens);
    person.driver.click(&names::page_menu_item(3));
    assert!(person.driver.find(&names::PAGE_MENU).is_some());
    person.driver.press("escape");
    person.asked();
    person.driver.press("a");
    assert!(person.gets_key("a"));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_page_gets_the_clipboard_only_when_somebody_pastes() {
    let mut person = Person::at(None);
    person.is_in_page();
    let copy = |cx: &mut gpui::App| cx.write_to_clipboard(ClipboardItem::new_string("one".into()));
    person.driver.update(|_, cx| copy(cx));
    person.driver.press("ctrl-c");
    let shared = |asked: &[Ask]| {
        let clipboard = |ask: &Ask| match ask {
            Ask::Clipboard { copied } => copied.text.clone(),
            _ => None,
        };
        asked.iter().filter_map(clipboard).collect::<Vec<_>>()
    };
    assert!(shared(&person.asked()).is_empty());
    person.driver.press("ctrl-v");
    let asked = person.asked();
    assert_eq!(shared(&asked), ["one"]);
    assert!(matches!(asked[0], Ask::Clipboard { .. }), "{asked:?}");
    // It has it already.
    person.driver.press("ctrl-v");
    assert!(shared(&person.asked()).is_empty());
    let copied = Copied {
        text: Some("two".into()),
        png: None,
    };
    person.told(Told::Said(Tell::Copied { copied }));
    assert_eq!(person.copied().as_deref(), Some("two"));
    person.driver.press("shift-insert");
    assert!(shared(&person.asked()).is_empty());
    person.driver.update(|_, cx| copy(cx));
    person.tells(PageTell::Menu {
        at: Point { x: 0., y: 0. },
        menu: Menu::default(),
    });
    person.driver.click(&names::page_menu_item(1));
    let asked = person.asked();
    assert_eq!(shared(&asked), ["one"]);
    let pastes = PageAsk::Edit { edit: Edit::Paste };
    let pastes = |ask: &Ask| matches!(ask, Ask::Page { ask, .. } if *ask == pastes);
    assert!(asked.iter().any(pastes), "{asked:?}");
}

#[test]
fn a_message_waits_for_its_answer() {
    let mut person = Person::at(None);
    person.asked();
    person.says(false);
    assert!(person.driver.find(&QUESTION).is_some());
    assert!(person.driver.find(&NO).is_none());
    person.driver.press("escape");
    person.settle();
    assert_eq!(person.asked_of_page().last(), Some(&answer(true)));
    person.says(true);
    // One more has to wait, such as from another tab.
    person.says(true);
    person.driver.click(&NO);
    person.settle();
    assert_eq!(person.asked_of_page().last(), Some(&answer(false)));
    person.driver.wait(std::time::Duration::from_millis(200));
    person.driver.click(&YES);
    person.settle();
    assert_eq!(person.asked_of_page().last(), Some(&answer(true)));
}

#[test]
fn a_person_chooses_every_file() {
    let mut person = Person::at(None);
    person.asked();
    let wants = |wish| PageTell::WantsFiles {
        question: ASKED,
        wish,
    };
    let files = |files: &[&str]| PageAsk::Files {
        question: ASKED,
        files: files.iter().map(Into::into).collect(),
    };
    person.tells(wants(FileWish::Several));
    let chosen = vec!["/a".into(), "/b".into()];
    person.driver.choose_files(Some(chosen));
    person.settle();
    assert_eq!(person.asked_of_page(), [files(&["/a", "/b"])]);
    person.tells(wants(FileWish::One));
    person.driver.choose_files(None);
    person.settle();
    assert_eq!(person.asked_of_page(), [files(&[])]);
    let name = "report.pdf".into();
    person.tells(wants(FileWish::Save { name }));
    person.driver.choose_place(Some("/c/report.pdf".into()));
    person.settle();
    assert_eq!(person.asked_of_page(), [files(&["/c/report.pdf"])]);
}

#[test]
fn a_page_can_have_the_whole_screen() {
    let mut person = Person::at(None);
    person.is_in_page();
    let is_large = |person: &mut Person| {
        let page = names::page(&person.id);
        let page = person.driver.find(&page).expect("the page");
        let window = person.driver.update(|window, _| window.viewport_size());
        let is_full = person.driver.update(|window, _| window.is_fullscreen());
        assert_eq!(page.size == window, is_full, "{page:?} {window:?}");
        is_full
    };
    assert!(!is_large(&mut person));
    person.tells(PageTell::Fullscreen { on: true });
    assert!(is_large(&mut person));
    person.asked();
    // The page does not get this key.
    person.driver.press("escape");
    let asked = person.asked_of_page();
    assert_eq!(asked.first(), Some(&PageAsk::LeaveFullscreen));
    let is_key = |ask: &PageAsk| matches!(ask, PageAsk::KeyDown { .. });
    assert!(!asked.iter().any(is_key), "{asked:?}");
    person.tells(PageTell::Fullscreen { on: false });
    assert!(!is_large(&mut person));
    // It does not stay large without the page.
    person.tells(PageTell::Fullscreen { on: true });
    person.tells(PageTell::PageCrashed {
        reason: String::new(),
    });
    assert!(!person.driver.update(|window, _| window.is_fullscreen()));
}

#[test]
fn a_page_gets_tab() {
    let mut person = Person::at(None);
    person.is_in_page();
    for key in ["tab", "shift-tab", "a"] {
        person.driver.press(key);
        assert!(person.gets_key(key.trim_start_matches("shift-")));
    }
}

#[test]
fn a_window_of_a_page_goes_with_it() {
    let mut person = Person::at(None);
    let place = Place {
        width: Some(500),
        height: Some(400),
        ..Place::default()
    };
    let popup = PageTell::Popup {
        page: WINDOW,
        place,
    };
    person.asked();
    person.tells(popup.clone());
    let windows = person.windows();
    assert_eq!(windows.len(), 2);
    let sized = |ask: &Ask| {
        matches!(ask, Ask::Page { page: WINDOW, ask: PageAsk::Resize { view } }
            if view.width == 500 && view.height <= 400)
    };
    let asked = person.asked();
    assert!(asked.iter().any(sized), "{asked:?}");
    // The same page again gets no second window.
    person.tells(popup.clone());
    assert_eq!(person.windows().len(), 2);
    let of_window = |tell| Told::Said(Tell::Page { page: WINDOW, tell });
    // Keys that the page has no use for do what they do in Electron.
    let reload = PageTell::KeyUnused {
        key: Key::named("r"),
        repeated: false,
        held: Held {
            control: true,
            ..Held::default()
        },
        writes: false,
    };
    person.has_no_mac();
    person.told(of_window(reload));
    let asked = person.asked_of_page();
    assert!(
        asked.contains(&PageAsk::Reload { anew: false }),
        "{asked:?}"
    );
    person.told(of_window(PageTell::Closed));
    assert_eq!(person.windows().len(), 1);

    person.tells(popup);
    let own = person.driver.update(|window, _| window.window_handle());
    let opened = person.windows().into_iter().find(|window| *window != own);
    let opened = opened.expect("a window");
    person.asked();
    let close = |cx: &mut gpui::App| opened.update(cx, |_, window, _| window.remove_window());
    person
        .driver
        .update(|_, cx| close(cx).expect("it is there"));
    person.settle();
    assert!(person.asked().contains(&Ask::Page {
        page: WINDOW,
        ask: PageAsk::Close
    }));
}
