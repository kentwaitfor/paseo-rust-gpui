//! Uses a window as a person would: with a mouse and a keyboard that are not real. It needs no permission of the system
//! and nothing else installed, and the window need not be in front.

use std::time::Duration;

use gpui::{
    Bounds, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, WindowHandle, point, px,
};
use gpui::{AppContext as _, AsyncApp};

use crate::desk::Desk;
use crate::plugin::{Places, Plugin};
use crate::tree::{Kind, NodeId};

pub struct Hands {
    pub window: WindowHandle<Desk>,
    pub cx: AsyncApp,
}

impl Hands {
    /// From now on it can find what the plugin draws.
    pub fn new(window: WindowHandle<Desk>, mut cx: AsyncApp) -> Self {
        let watched = window.update(&mut cx, |desk, _, cx| {
            desk.plugin.update(cx, |plugin, cx| {
                plugin.places = Some(Places::default());
                cx.notify();
            });
        });
        watched.expect("the window is open");
        Self { window, cx }
    }

    pub async fn wait(&self, milliseconds: u64) {
        let time = Duration::from_millis(milliseconds);
        self.cx.background_executor().timer(time).await;
    }

    pub fn desk<R>(
        &mut self,
        look: impl FnOnce(&mut Desk, &mut gpui::Window, &mut gpui::Context<Desk>) -> R,
    ) -> R {
        let seen = self.window.update(&mut self.cx, look);
        seen.expect("the window is open")
    }

    pub fn plugin<R>(&mut self, look: impl FnOnce(&Plugin) -> R) -> R {
        self.desk(|desk, _, cx| look(desk.plugin.read(cx)))
    }

    pub fn plugin_and_app<R>(&mut self, look: impl FnOnce(&Plugin, &gpui::App) -> R) -> R {
        self.desk(|desk, _, cx| look(desk.plugin.read(cx), cx))
    }

    /// Waits for what a person would call by this name, and says where it is. What came last wins.
    pub async fn find(&mut self, name: &str) -> Bounds<Pixels> {
        for _ in 0..200 {
            if let Some(place) = self.plugin(|plugin| find(plugin, name)) {
                return place;
            }
            self.wait(20).await;
        }
        panic!("the plugin shows no {name}");
    }

    pub fn is_there(&mut self, name: &str) -> bool {
        self.plugin(|plugin| find(plugin, name)).is_some()
    }

    fn send(&mut self, input: PlatformInput) {
        let window = self.window;
        let sent = self
            .cx
            .update_window(window.into(), |_, window, cx| window.dispatch_event(input, cx));
        sent.expect("the window is open");
    }

    pub fn move_to(&mut self, position: Point<Pixels>) {
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
    }

    pub fn press(&mut self, position: Point<Pixels>) {
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }));
    }

    pub fn release(&mut self, position: Point<Pixels>) {
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
        }));
    }

    pub async fn click(&mut self, name: &str) {
        let place = self.find(name).await.center();
        self.move_to(place);
        self.wait(40).await;
        self.press(place);
        self.release(place);
    }

    /// To where nothing is.
    pub fn leave(&mut self) {
        self.move_to(point(px(5.), px(790.)));
    }

    /// Presses one key, such as `a`, `enter` or `cmd-v`.
    pub fn key(&mut self, key: &str) {
        let name = if key == " " { "space" } else { key };
        let os = self.cx.update(|cx| cx.platform_info().os);
        let mut key = Keystroke::parse_with_os(name, os).expect("a key");
        if key.key == "space" {
            key.key_char = Some(" ".into());
        }
        let window = self.window;
        let sent = self.cx.update_window(window.into(), |_, window, cx| {
            window.dispatch_keystroke(key, cx)
        });
        sent.expect("the window is open");
    }
}

fn find(plugin: &Plugin, name: &str) -> Option<Bounds<Pixels>> {
    let places = plugin.places.as_ref()?.borrow();
    let is_it = |id: NodeId, kind: &Kind| match kind {
        Kind::View(props) | Kind::Input(props, _) if props.label.is_some() => {
            props.label.as_deref() == Some(name)
        }
        Kind::Input(_, input) => input.placeholder == name,
        Kind::View(props) if props.pressable => plugin.tree.words(id) == name,
        Kind::Text(_) => plugin.tree.words(id) == name,
        _ => false,
    };
    let is_button = |kind: &Kind| matches!(kind, Kind::View(_) | Kind::Input(..));
    let found = plugin.tree.nodes().filter_map(|(id, node)| {
        let kind = node.kind.as_ref()?;
        let place = is_it(id, kind).then(|| places.get(&id).copied())??;
        Some(((is_button(kind), id.0), place))
    });
    found.max_by_key(|(rank, _)| *rank).map(|(_, place)| place)
}
