//! Shows a preview with a stand-in for the web page, without a window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, Bounds, Context, Entity, Window, div, point, px, size};
use paseo_html_preview::{Document, HtmlPreview, PREVIEW, Page};
use paseo_ui::driver::Driver;
use paseo_ui::menu::{Entry, Item, Menu, Opens};
use paseo_ui::names::Name;
use paseo_ui::system_view::{Place, SystemView, system_view};
use paseo_ui::theme::Preference;

#[derive(Debug, Clone, PartialEq)]
enum Told {
    Load(Document),
    Place(Place),
    Hide,
}

#[derive(Default)]
struct Sheet(RefCell<Vec<Told>>);

impl SystemView for Sheet {
    fn place(&self, place: &Place) {
        self.0.borrow_mut().push(Told::Place(place.clone()));
    }

    fn hide(&self) {
        self.0.borrow_mut().push(Told::Hide);
    }
}

impl Page for Sheet {
    fn load(&self, document: &Document) {
        self.0.borrow_mut().push(Told::Load(document.clone()));
    }

    fn element(self: Rc<Self>) -> AnyElement {
        system_view(PREVIEW, self).into_any_element()
    }
}

const MENU: Name = Name::new("menu");

/// The preview below a header with a menu.
struct Tab {
    preview: Entity<HtmlPreview>,
    menu: Entity<Menu<()>>,
    is_shown: bool,
}

impl Render for Tab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let header = div().h(px(40.)).w(px(100.)).child(self.menu.clone());
        let preview = self.is_shown.then(|| self.preview.clone());
        let below = div().relative().h(px(560.)).w_full().children(preview);
        div().size_full().child(header.relative()).child(below)
    }
}

struct Person {
    driver: Driver,
    tab: Entity<Tab>,
    page: Rc<Sheet>,
}

impl Person {
    fn sees(html: &'static str) -> Self {
        let made = Rc::new(RefCell::new(None));
        let page = Rc::new(Sheet::default());
        let (out, own) = (made.clone(), page.clone());
        let area = size(px(800.), px(600.));
        let driver = Driver::open(area, Preference::Auto, move |_, cx| {
            out.replace(Some(cx.entity()));
            let preview = cx.new(|_| HtmlPreview::on(own, html));
            let menu = cx.new(|cx| {
                let mut menu = Menu::new(MENU, Opens::Below, cx);
                let item = |name| Entry::from(Item::new(Name::new(name), "Item", ()));
                menu.show(vec![item("first"), item("second")], cx);
                menu
            });
            Tab {
                preview,
                menu,
                is_shown: true,
            }
        });
        let tab = made.take().expect("it was made");
        Self { driver, tab, page }
    }

    fn does(&mut self, act: impl FnOnce(&mut Tab, &mut Window, &mut Context<Tab>)) -> Vec<Told> {
        self.page.0.take();
        let tab = self.tab.clone();
        self.driver.update(|window, cx| {
            tab.update(cx, |tab, cx| {
                act(tab, window, cx);
                cx.notify();
            });
        });
        self.driver.wait(Duration::from_millis(500));
        self.page.0.take()
    }
}

fn whole() -> Place {
    let bounds = Bounds::new(point(px(0.), px(40.)), size(px(800.), px(560.)));
    Place {
        bounds,
        visible: bounds,
        covers: vec![],
        shade: 0.,
        takes_input: true,
    }
}

#[test]
fn the_page_is_where_the_preview_is_and_hides_with_it() {
    let mut person = Person::sees("one");
    let one = Document::new("one");
    let told = person.page.0.take();
    assert_eq!(told, [Told::Load(one), Told::Place(whole())]);

    // Nothing changed for it.
    assert_eq!(person.does(|_, _, _| {}), []);
    assert_eq!(person.does(|tab, _, _| tab.is_shown = false), [Told::Hide]);
    // It goes on where it was.
    let again = person.does(|tab, _, _| tab.is_shown = true);
    assert_eq!(again, [Told::Place(whole())]);
}

#[test]
fn a_changed_file_loads_once() {
    let mut person = Person::sees("one");
    let show = |html: &'static str| {
        move |tab: &mut Tab, _: &mut Window, cx: &mut Context<Tab>| {
            tab.preview.update(cx, |preview, cx| preview.show(html, cx));
        }
    };
    assert_eq!(person.does(show("one")), []);
    let two = Document::new("two");
    assert_eq!(person.does(show("two")), [Told::Load(two)]);
}

#[test]
fn a_menu_over_the_page_is_seen_and_gets_what_is_pressed() {
    let mut person = Person::sees("one");
    let told = person.does(|tab, window, cx| {
        tab.menu.update(cx, |menu, cx| menu.open(window, cx));
    });
    let Some(Told::Place(place)) = told.last() else {
        panic!("it was not told where it is: {told:?}");
    };
    let menu = person.driver.find(&MENU).expect("it is open");
    assert!(place.covers.iter().any(|cover| cover.bounds == menu));
    assert!(!place.takes_input);

    let told = person.does(|tab, window, cx| {
        tab.menu.update(cx, |menu, cx| menu.close(window, cx));
    });
    assert_eq!(told, [Told::Place(whole())]);
}

/// Electron shows no page with a longer address.
#[test]
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn a_large_file_is_not_shown_on_desktops() {
    let mut person = Person::sees("one");
    let told = person.does(|tab, _, cx| {
        let html = "a".repeat(2 * 1024 * 1024);
        tab.preview
            .update(cx, |preview, cx| preview.show(&html, cx));
    });
    assert_eq!(told, [Told::Hide]);
    let text = Name::new("file-html-preview-too-large");
    let heard = person.driver.heard(&text);
    assert!(heard.is_some());
}
