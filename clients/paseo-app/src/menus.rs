//! The menu bar of macOS. Its keys are the system's own: a page of the app hears them first, as in
//! Paseo, and the menu only gets what is left.

use gpui::{
    Action, App, KeyBinding, Keystroke, Menu, MenuItem, OsAction, SystemMenuType, Window, actions,
};
use objc2::MainThreadMarker;
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSDictionary, NSNumber, NSUserDefaults, ns_string};

use crate::windows::NewWindow;

actions!(
    menus,
    [
        About,
        Hide,
        HideOthers,
        ShowAll,
        Quit,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        SelectAll,
        ToggleFullScreen,
        Minimize,
        Zoom,
        BringAllToFront,
    ]
);

/// No part of the app is ever this one. So the menu shows a key, and only macOS answers it.
const ONLY_IN_THE_MENU: Option<&str> = Some("MenuBar");

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-alt-h", HideOthers, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-q", Quit, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-shift-n", NewWindow, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-z", Undo, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-shift-z", Redo, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-x", Cut, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-c", Copy, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-v", Paste, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-a", SelectAll, ONLY_IN_THE_MENU),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, ONLY_IN_THE_MENU),
        KeyBinding::new("cmd-m", Minimize, ONLY_IN_THE_MENU),
    ]);

    cx.on_action(|_: &About, _| about());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Quit, cx| cx.quit());
    press::<Undo>("cmd-z", cx);
    press::<Redo>("cmd-shift-z", cx);
    press::<Cut>("cmd-x", cx);
    press::<Copy>("cmd-c", cx);
    press::<Paste>("cmd-v", cx);
    press::<SelectAll>("cmd-a", cx);
    cx.on_action(|_: &ToggleFullScreen, cx| in_front(cx, |window, _| window.toggle_fullscreen()));
    cx.on_action(|_: &Minimize, cx| in_front(cx, |window, _| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| in_front(cx, |window, _| window.zoom_window()));
    cx.on_action(|_: &BringAllToFront, _| {
        if let Some(app) = app() {
            app.arrangeInFront(None);
        }
    });

    keep_one_full_screen();
    cx.set_menus(menus());
}

/// macOS adds an entry of its own for the full screen to "View", as it does not know that one is
/// there. This tells it not to, only while the app runs.
fn keep_one_full_screen() {
    let name = ns_string!("NSFullScreenMenuItemEverywhere");
    let never = NSNumber::new_bool(false);
    let choices = NSDictionary::from_slices(&[name], &[never.as_ref()]);
    // SAFETY: The value is a number, and macOS reads this choice as one.
    unsafe { NSUserDefaults::standardUserDefaults().registerDefaults(&choices) };
}

fn menus() -> [Menu; 5] {
    [
        // macOS shows the name of the app instead.
        Menu::new("Paseo").items([
            MenuItem::action("About Paseo", About),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("Hide Paseo", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Paseo", Quit),
        ]),
        Menu::new("File").items([MenuItem::action("New Window", NewWindow)]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([MenuItem::action("Toggle Full Screen", ToggleFullScreen)]),
        // GPUI tells macOS by this name that the list of windows belongs here.
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
            MenuItem::separator(),
            MenuItem::action("Bring All to Front", BringAllToFront),
        ]),
    ]
}

/// The fields, the chats and the terminals know what each key does, so an entry of the menu is the
/// same as its key.
fn press<A: Action>(keys: &'static str, cx: &mut App) {
    cx.on_action(move |_: &A, cx| {
        in_front(cx, move |window, cx| {
            let keys = Keystroke::parse(keys).expect("keys of this file");
            window.dispatch_keystroke(keys, cx);
        });
    });
}

/// An action may come while its window is busy, so this waits until it is done.
fn in_front(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            // It may be closed by now.
            let _ = window.update(cx, |_, window, cx| act(window, cx));
        }
    });
}

fn about() {
    if let Some(app) = app() {
        app.orderFrontStandardAboutPanel(None);
    }
}

/// None in a test, which does not run on the main thread.
fn app() -> Option<objc2::rc::Retained<NSApplication>> {
    MainThreadMarker::new().map(NSApplication::sharedApplication)
}

#[cfg(test)]
mod tests {
    use gpui::prelude::*;
    use gpui::{Context, Entity, Focusable, Render, TestAppContext, px, size};
    use paseo_ui::device::Device;
    use paseo_ui::driver::Driver;
    use paseo_ui::names::Name;
    use paseo_ui::shell;
    use paseo_ui::text_field::{Kind, TextField};
    use paseo_ui::theme::Preference;

    use super::*;

    #[test]
    fn every_entry_does_something() {
        let app = TestAppContext::single();
        app.update(|cx| {
            shell::init(Preference::Auto, Device::forgetful(), cx);
            crate::windows::init(cx);
            init(cx);
            for item in menus().into_iter().flat_map(|menu| menu.items) {
                if let MenuItem::Action { name, action, .. } = item {
                    assert!(cx.is_action_available(&*action), "{name}");
                }
            }
        });
    }

    struct Page(Entity<TextField>);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.clone()
        }
    }

    #[test]
    fn the_entries_for_text_work_in_a_field() {
        let mut field = None;
        let mut driver = Driver::open(size(px(300.), px(100.)), Preference::Auto, |window, cx| {
            init(cx);
            let kind = Kind::Line;
            let own = cx.new(|cx| TextField::new(Name::new("field"), "Name", kind, window, cx));
            window.focus(&own.focus_handle(cx), cx);
            field = Some(own.clone());
            Page(own)
        });
        let field = field.expect("a field");
        driver.type_text("one");
        let mut choose = |action: &dyn Action, then: &str| {
            driver.update(|_, cx| {
                let action = action.boxed_clone();
                cx.defer(move |cx| cx.dispatch_action(&*action));
            });
            driver.update(|_, cx| assert_eq!(field.read(cx).text(), then, "{}", action.name()));
        };
        choose(&SelectAll, "one");
        choose(&Cut, "");
        choose(&Paste, "one");
        choose(&Undo, "");
        choose(&Redo, "one");
    }
}
