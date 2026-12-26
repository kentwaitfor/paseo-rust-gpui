//! What a tab asks its page, and what the answers change.

use std::cell::RefCell;
use std::rc::Rc;

use paseo_browser::{
    Address, Browser, BrowserId, Browsers, Engine, Heard, Icons, Pages, Running, Told, Trouble,
};
use paseo_browser_link::{Ask, PageAsk, PageId, PageTell, Tell, View};

const VIEW: View = View {
    width: 400,
    height: 300,
    scale: 1.,
};

#[derive(Clone, Default)]
struct Asked(Rc<RefCell<Vec<Ask>>>);

impl Engine for Asked {
    fn ask(&mut self, ask: &Ask) {
        self.0.borrow_mut().push(ask.clone());
    }
}

struct Tab {
    pages: Pages,
    asked: Asked,
    id: BrowserId,
}

impl Tab {
    /// Its page is number 1.
    fn at(address: Option<&str>) -> Self {
        let id = BrowserId("tab".into());
        let (mut pages, asked) = (
            Pages::new(Browsers::default(), Icons::default()),
            Asked::default(),
        );
        pages.add(Browser::new(id.clone(), address, 0));
        pages.runs(Running::Yes(Box::new(asked.clone())));
        pages.show(&id, VIEW);
        Self { pages, asked, id }
    }

    /// What was asked since the last time.
    fn asked(&self) -> Vec<Ask> {
        self.asked.0.take()
    }

    fn asked_of_page(&self) -> Vec<PageAsk> {
        let of_page = |ask| match ask {
            Ask::Page {
                page: PageId(1),
                ask,
            } => Some(ask),
            _ => None,
        };
        self.asked().into_iter().filter_map(of_page).collect()
    }

    fn told(&mut self, tell: PageTell) -> Heard {
        self.pages.hear(Told::Said(Tell::Page {
            page: PageId(1),
            tell,
        }))
    }

    fn loading(&mut self, loading: bool) {
        self.told(PageTell::Loading {
            loading,
            back: true,
            forward: false,
        });
    }

    fn now(&self) -> &Browser {
        self.pages.browsers().get(&self.id).unwrap()
    }

    fn error(&self) -> Option<&str> {
        self.now().error.as_deref()
    }
}

fn address(text: &str) -> String {
    text.into()
}

fn opened(page: u32, at: &str, view: View) -> Ask {
    Ask::Open {
        page: PageId(page),
        address: at.into(),
        view,
    }
}

#[test]
fn the_first_time_opens_the_page_and_the_next_ones_change_its_size() {
    let mut tab = Tab::at(Some("example.com"));
    assert_eq!(tab.asked(), [opened(1, "https://example.com", VIEW)]);
    tab.pages.show(&tab.id.clone(), VIEW);
    assert_eq!(tab.asked(), []);
    let view = View { width: 500, ..VIEW };
    tab.pages.show(&tab.id.clone(), view);
    assert_eq!(tab.asked_of_page(), [PageAsk::Resize { view }]);
}

#[test]
fn a_tab_that_may_not_go_to_its_address_opens_empty() {
    let tab = Tab::at(Some("file:///etc/hosts"));
    assert_eq!(tab.asked(), [opened(1, "about:blank", VIEW)]);
    assert_eq!(tab.error(), Some("Blocked unsupported browser URL: file:"));
    assert_eq!(tab.now().address.as_str(), "file:///etc/hosts");
}

#[test]
fn an_address_goes_to_the_page() {
    let mut tab = Tab::at(None);
    tab.told(PageTell::Icon {
        address: Some(address("https://example.com/icon")),
    });
    tab.asked();
    let id = tab.id.clone();
    tab.pages.go(&id, "  ");
    assert_eq!(tab.asked(), []);
    tab.pages.go(&id, " localhost:3000 ");
    let load = PageAsk::Load {
        address: address("http://localhost:3000"),
    };
    assert_eq!(tab.asked_of_page(), [load]);
    assert_eq!(tab.now().address.typed(), "http://localhost:3000");
    assert!(tab.now().is_loading);
    assert_eq!(tab.now().icon, None);
}

#[test]
fn a_refused_address_leaves_the_page_where_it_is() {
    let mut tab = Tab::at(None);
    tab.asked();
    tab.pages.go(&tab.id.clone(), "javascript:alert(1)");
    assert_eq!(tab.asked(), []);
    assert_eq!(
        tab.error(),
        Some("Blocked unsupported browser URL: javascript:")
    );
    assert!(tab.now().address.is_blank());
}

#[test]
fn the_button_stops_a_page_that_loads_and_loads_one_that_does_not() {
    let mut tab = Tab::at(None);
    let id = tab.id.clone();
    tab.asked();
    tab.loading(true);
    tab.pages.refresh(&id);
    assert_eq!(tab.asked_of_page(), [PageAsk::Stop]);
    assert!(!tab.now().is_loading);
    tab.pages.refresh(&id);
    assert_eq!(tab.asked_of_page(), [PageAsk::Reload { anew: false }]);
}

#[test]
fn a_page_tells_where_it_is() {
    let mut tab = Tab::at(None);
    tab.loading(true);
    tab.told(PageTell::Address {
        address: address("https://example.com/a"),
    });
    tab.told(PageTell::Icon {
        address: Some(address("https://example.com/icon")),
    });
    tab.told(PageTell::Title { title: "A".into() });
    tab.loading(false);
    let now = tab.now();
    assert_eq!(now.address.as_str(), "https://example.com/a");
    assert_eq!(
        (now.can_go_back, now.can_go_forward, now.is_loading),
        (true, false, false)
    );
    assert_eq!(now.label(), "A");
    // The picture stays as long as the address does.
    tab.told(PageTell::Address {
        address: address("https://example.com/a"),
    });
    assert!(tab.now().icon.is_some());
    tab.told(PageTell::Address {
        address: address("https://example.com/b"),
    });
    assert_eq!(tab.now().icon, None);
}

#[test]
fn a_page_has_its_address_until_it_has_left() {
    let mut tab = Tab::at(None);
    tab.told(PageTell::Address {
        address: address("https://example.com/a"),
    });
    tab.told(PageTell::Leaves {
        address: address("https://example.org/file"),
    });
    tab.loading(true);
    assert_eq!(tab.now().address.as_str(), "https://example.com/a");
    // This time it does not leave.
    tab.told(PageTell::LoadFailed {
        address: "https://example.org/file".into(),
        reason: "ERR_ABORTED".into(),
    });
    tab.loading(false);
    assert_eq!(tab.now().address.as_str(), "https://example.com/a");
    tab.told(PageTell::Leaves {
        address: address("https://example.org/b"),
    });
    tab.told(PageTell::Address {
        address: address("https://example.org/b"),
    });
    assert_eq!(tab.now().address.as_str(), "https://example.org/b");
}

#[test]
fn a_page_that_failed_has_the_address_that_failed() {
    let mut tab = Tab::at(None);
    tab.told(PageTell::Address {
        address: address("https://example.com/a"),
    });
    tab.told(PageTell::LoadFailed {
        address: "https://example.org/b".into(),
        reason: "ERR_CONNECTION_REFUSED".into(),
    });
    assert_eq!(tab.now().address.as_str(), "https://example.org/b");
    assert!(tab.error().is_some());
}

#[test]
fn a_page_that_failed_says_so_until_it_loads_again() {
    let mut tab = Tab::at(None);
    let id = tab.id.clone();
    let failed = |reason: &str| PageTell::LoadFailed {
        address: "http://a/".into(),
        reason: reason.into(),
    };
    tab.told(failed("ERR_ABORTED"));
    assert_eq!(tab.error(), None);
    assert!(tab.pages.is_shown(&id));
    tab.told(failed("ERR_NAME_NOT_RESOLVED"));
    tab.loading(false);
    assert_eq!(tab.error(), Some("ERR_NAME_NOT_RESOLVED: http://a/"));
    assert!(!tab.pages.is_shown(&id));
    tab.told(failed(" "));
    assert_eq!(tab.error(), Some("Failed to load page: http://a/"));
    tab.loading(true);
    assert_eq!(tab.error(), None);
    assert!(!tab.pages.is_shown(&id));
    tab.told(PageTell::Address {
        address: address("http://a/"),
    });
    assert!(tab.pages.is_shown(&id));
}

#[test]
fn a_crash_is_over_with_the_next_load() {
    let mut tab = Tab::at(None);
    let id = tab.id.clone();
    tab.asked();
    tab.told(PageTell::PageCrashed {
        reason: "killed".into(),
    });
    assert!(tab.error().unwrap().contains("crashed"));
    tab.pages.refresh(&id);
    assert_eq!(tab.asked_of_page(), [PageAsk::Reload { anew: false }]);
}

#[test]
fn a_page_that_was_lost_is_opened_again() {
    let mut tab = Tab::at(None);
    let id = tab.id.clone();
    tab.asked();
    tab.told(PageTell::Closed);
    assert_eq!(tab.error(), Some("Failed to load page"));
    // Only when somebody asks for it, or it could go on without end.
    tab.pages.show(&id, VIEW);
    assert_eq!(tab.asked(), []);
    tab.pages.go(&id, "example.com");
    assert_eq!(tab.asked(), [opened(2, "https://example.com", VIEW)]);
}

#[test]
fn a_page_may_ask_for_another_tab() {
    let mut tab = Tab::at(None);
    let wants = |address: &str| PageTell::WantsPage {
        address: address.into(),
    };
    match tab.told(wants("https://example.com/new")) {
        Heard::WantsTab { from, address } => {
            assert_eq!(from, tab.id);
            assert_eq!(address, Address::meant_by("https://example.com/new"));
        }
        _ => panic!("no tab"),
    }
    assert!(matches!(
        tab.told(wants("mailto:a@example.com")),
        Heard::Nothing
    ));
}

#[test]
fn a_closed_tab_is_gone_and_its_last_words_count_for_nothing() {
    let mut tab = Tab::at(None);
    let id = tab.id.clone();
    tab.asked();
    tab.pages.remove(&id);
    assert_eq!(tab.asked_of_page(), [PageAsk::Close]);
    assert_eq!(tab.pages.browsers().all().count(), 0);
    assert!(matches!(tab.told(PageTell::Closed), Heard::Nothing));
}

#[test]
fn without_the_program_there_are_no_pages() {
    let mut tab = Tab::at(Some("example.com"));
    let id = tab.id.clone();
    tab.loading(true);
    assert!(matches!(tab.pages.ends(), Heard::Program));
    assert_eq!(tab.pages.trouble(), Some(Trouble::Gone));
    assert!(!tab.now().is_loading);
    tab.asked();
    tab.pages.show(&id, VIEW);
    tab.pages.go(&id, "example.org");
    assert_eq!(tab.asked(), []);
    assert!(!tab.now().is_loading);
    // Another start opens it where it should be now, and with a number that is new.
    tab.pages.runs(Running::Yes(Box::new(tab.asked.clone())));
    tab.pages.show(&id, VIEW);
    assert_eq!(tab.asked(), [opened(2, "https://example.org", VIEW)]);
}

#[test]
fn a_missing_sandbox_stays_the_reason_after_the_program_has_left() {
    let mut tab = Tab::at(None);
    assert!(matches!(
        tab.pages.hear(Told::Said(Tell::NoSandbox)),
        Heard::Program
    ));
    assert!(matches!(tab.pages.ends(), Heard::Nothing));
    assert_eq!(tab.pages.trouble(), Some(Trouble::NoSandbox));
}

#[test]
fn the_picture_of_a_page_is_kept_as_long_as_a_tab_has_it() {
    let mut tab = Tab::at(None);
    let id = tab.id.clone();
    let icon = || address("https://example.com/icon");
    let arrives = |tab: &mut Tab, address: String| {
        let png = "png".into();
        tab.told(PageTell::IconPicture { address, png });
    };
    tab.told(PageTell::Icon {
        address: Some(icon()),
    });
    assert_eq!(tab.pages.icon(&id), None);
    arrives(&mut tab, icon());
    assert_eq!(tab.pages.icon(&id), Some("png"));
    // That of a page that the tab has already left.
    arrives(&mut tab, address("https://example.com/late"));
    let kept = tab.pages.icons().text();
    assert_eq!(kept, r#"{"https://example.com/icon":"png"}"#);
    assert_eq!(Icons::read(Some(&kept)), *tab.pages.icons());
    tab.pages.remove(&id);
    assert_eq!(tab.pages.icons().text(), "{}");
}
