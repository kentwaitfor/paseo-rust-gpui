//! Uses the interface as a person would, for tests. It opens no window, so tests can run while
//! somebody works on the same machine.

use std::path::Path;
use std::sync::Arc;

use gpui::{
    App, Bounds, Context, ElementId, HeadlessAppContext, Modifiers, Pixels, Render, Size,
    TestAppContext, VisualTestContext, Window,
};
use serde_json::Value;

use crate::names::Name;
use crate::theme::{self, Preference};

/// An open view and the hands to use it. Text has made-up widths, the same on every machine.
pub struct Driver {
    window: VisualTestContext,
}

impl Driver {
    pub fn open<V: Render + 'static>(
        size: Size<Pixels>,
        preference: Preference,
        view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
    ) -> Self {
        let mut app = TestAppContext::single();
        app.update(|cx| theme::init(preference, cx));
        let window = app.open_window(size, view);
        let mut window = VisualTestContext::from_window(window.into(), &app);
        // Then the window also tells what a screen reader would hear.
        window.simulate_accessibility_activation();
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        Self { window }
    }

    /// Where an element is, or `None` if it is not there.
    pub fn find(&mut self, name: &Name) -> Option<Bounds<Pixels>> {
        // GPUI asks for a constant, and a test does not have many names.
        let name: &'static str = name.as_str().to_owned().leak();
        self.window.debug_bounds(name)
    }

    /// Clicks in the middle of an element.
    pub fn click(&mut self, name: &Name) {
        let Some(place) = self.find(name) else {
            panic!("there is no {} to click", name.as_str());
        };
        self.window
            .simulate_click(place.center(), Modifiers::default());
    }

    /// Presses keys, as in `cmd-k` or `up up enter`.
    pub fn press(&mut self, keys: &str) {
        self.window.simulate_keystrokes(keys);
    }

    /// Types text into whatever has the focus.
    pub fn type_text(&mut self, text: &str) {
        self.window.simulate_input(text);
    }

    pub fn resize(&mut self, size: Size<Pixels>) {
        self.window.simulate_resize(size);
        self.window.run_until_parked();
    }

    /// What a screen reader would say about an element, or `None` if it would pass over it.
    pub fn heard(&mut self, name: &Name) -> Option<Heard> {
        let tree = self
            .window
            .update(|window, _| window.debug_a11y_tree_json())?;
        let tree: Value = serde_json::from_str(&tree).expect("GPUI writes JSON");
        let nodes = tree["nodes"].as_object()?;
        let id = format!("{:?}", ElementId::from(name.shared()));
        let node = nodes.values().find(|node| node["element_id"] == id)?;
        let text = |key: &str| node["aria"][key].as_str().map(String::from);
        Some(Heard {
            role: text("role")?,
            label: text("label"),
            value: text("value"),
        })
    }

    /// For what the other methods can't do.
    pub fn update<R>(&mut self, change: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let result = self.window.update(change);
        self.window.run_until_parked();
        result
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub role: String,
    pub label: Option<String>,
    pub value: Option<String>,
}

/// Draws a view with the system's own fonts and graphics, and saves it as a PNG with two pixels to
/// a point.
pub fn picture<V: Render + 'static>(
    file: &Path,
    size: Size<Pixels>,
    preference: Preference,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) {
    let fonts = gpui_platform::current_platform(true).text_system();
    let mut app = HeadlessAppContext::with_platform(
        fonts,
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    app.update(|cx| theme::init(preference, cx));
    let window = app
        .open_window(size, |window, cx| {
            gpui::AppContext::new(cx, |cx| view(window, cx))
        })
        .expect("a window that is never shown");
    app.run_until_parked();
    let image = app
        .capture_screenshot(window.into())
        .expect("a machine that can draw");
    image.save(file).expect("a place for the picture");
}
