//! What `clients/compare/preview-in-browser.mjs` runs in real browsers. Cargo has no tests there.

#[cfg(not(target_family = "wasm"))]
fn main() {
    println!("This is for browsers, see clients/compare/preview-in-browser.mjs");
}

#[cfg(target_family = "wasm")]
fn main() {
    page::start();
}

#[cfg(target_family = "wasm")]
mod page {
    use std::cell::RefCell;

    use gpui::prelude::*;
    use gpui::{AnyWindowHandle, App, AsyncApp, Context, Entity, Window, WindowOptions, div, px};
    use paseo_html_preview::HtmlPreview;
    use paseo_ui::device::Device;
    use paseo_ui::font;
    use paseo_ui::menu::{Entry, Item, Menu, Opens};
    use paseo_ui::names::Name;
    use paseo_ui::question::{Question, ask};
    use paseo_ui::shell;
    use paseo_ui::theme::{Preference, ThemeName};
    use wasm_bindgen::prelude::*;

    /// The preview below a header with a menu.
    struct Tab {
        preview: Entity<HtmlPreview>,
        menu: Entity<Menu<()>>,
        is_shown: bool,
    }

    impl Render for Tab {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let header = div().h(px(40.)).w(px(100.)).child(self.menu.clone());
            let preview = self.is_shown.then(|| self.preview.clone());
            let below = div().relative().flex_1().min_h_0().children(preview);
            let all = div().size_full().flex().flex_col().bg(gpui::white());
            let all = all.font_family(font::interface(cx));
            all.child(header.relative()).child(below)
        }
    }

    type Shown = (Entity<Tab>, AnyWindowHandle, AsyncApp);

    thread_local! {
        static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    }

    pub fn start() {
        gpui_platform::web_init();
        gpui_platform::application().run(|cx| {
            shell::init(
                Preference::Always(ThemeName::Light),
                Device::forgetful(),
                cx,
            );
            cx.open_window(WindowOptions::default(), |window, cx| {
                let preview =
                    cx.new(|cx| HtmlPreview::new("", window, cx).expect("a browser has pages"));
                let menu = cx.new(|cx| {
                    let mut menu = Menu::new(Name::new("menu"), Opens::Below, cx);
                    let item = |name| Entry::from(Item::new(Name::new(name), name, ()));
                    menu.show(vec![item("first"), item("second"), item("third")], cx);
                    menu
                });
                let tab = cx.new(|_| Tab {
                    preview,
                    menu,
                    is_shown: true,
                });
                let shown = (tab.clone(), window.window_handle(), cx.to_async());
                SHOWN.set(Some(shown));
                tab
            })
            .detach_and_log_err(cx);
        });
    }

    fn change(act: impl FnOnce(&mut Tab, &mut Window, &mut Context<Tab>)) {
        let (tab, window, cx) = SHOWN.with_borrow(|shown| shown.clone().expect("it has started"));
        let change = |_, window: &mut Window, cx: &mut App| {
            tab.update(cx, |tab, cx| {
                act(tab, window, cx);
                cx.notify();
            });
        };
        cx.clone().update_window(window, change).expect("a window");
    }

    #[wasm_bindgen]
    pub fn show_file(html: String) {
        change(|tab, _, cx| {
            tab.preview
                .update(cx, |preview, cx| preview.show(&html, cx))
        });
    }

    #[wasm_bindgen]
    pub fn show_tab(is_shown: bool) {
        change(|tab, _, _| tab.is_shown = is_shown);
    }

    #[wasm_bindgen]
    pub fn open_menu() {
        change(|tab, window, cx| tab.menu.update(cx, |menu, cx| menu.open(window, cx)));
    }

    #[wasm_bindgen]
    pub fn ask_something() {
        change(|_, window, cx| {
            let question = Question::new("Delete it?", "It can't be undone.", "Delete");
            ask(question, window, cx).detach();
        });
    }
}
