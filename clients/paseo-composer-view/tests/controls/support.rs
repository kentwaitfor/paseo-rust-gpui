//! A box in a window, whose owner takes over each choice at once.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, px, size};
use paseo_attachments_view::Album;
use paseo_client::directory::Choice;
use paseo_composer::Situation;
use paseo_composer::controls::{
    Chosen, Controls, Level, Mode, ModeSign, SelectOption, Shape, ToggleOption,
};
use paseo_composer::models::{Models, Offer, Provider, Row as Model};
use paseo_composer_view::{BoxEvent, Feed, MessageBox, names};
use paseo_protocol::AgentOptionChoice;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

pub const PHONE: Size<Pixels> = size(px(390.), px(844.));
pub const DESKTOP: Size<Pixels> = size(px(1200.), px(900.));
pub const CARD: Name = Name::new("agent-controls-model-sheet-card");
pub const MODELS_KEY: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-/",
    Keyboard::Other => "ctrl-/",
};

/// The box, which has at most this width.
struct Place(Entity<MessageBox>, Pixels);

impl Render for Place {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let own = div().w_full().max_w(self.1).child(self.0.clone());
        let screen = div().size_full().flex().flex_col();
        screen.justify_end().child(own)
    }
}

pub struct Try {
    pub driver: Driver,
    pub own: Entity<MessageBox>,
    heard: Rc<RefCell<Vec<BoxEvent>>>,
}

pub fn feed(controls: Controls) -> Feed {
    Feed {
        controls: Some(controls),
        is_connected: true,
        situation: Situation::default(),
        ..Feed::default()
    }
}

impl Try {
    pub fn open(size: Size<Pixels>, pointer: Pointer, controls: Controls) -> Self {
        Self::open_in(px(260.), size, pointer, controls)
    }

    pub fn open_in(
        width: Pixels,
        size: Size<Pixels>,
        pointer: Pointer,
        controls: Controls,
    ) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let (out, events) = (made.clone(), heard.clone());
        let device = Device {
            pointer,
            ..Device::forgetful()
        };
        let driver = Driver::open_on(device, size, Preference::Auto, move |window, cx| {
            let album = cx.new(|_| {
                Album::new(
                    Rc::new(|_, _| Box::pin(async { None })),
                    Rc::new(|_| Box::pin(async { None })),
                )
            });
            let written = ("", vec![]);
            let own = cx.new(|cx| MessageBox::new("a", feed(controls), written, album, window, cx));
            cx.subscribe(&own, move |_, _, event: &BoxEvent, _| {
                if !matches!(event, BoxEvent::Changed | BoxEvent::Focused) {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
            out.replace(Some(own.clone()));
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            let body = cx.new(|_| Place(own, width)).into();
            shell.show(
                Screen {
                    header: None,
                    actions: None,
                    body,
                },
                cx,
            );
            shell
        });
        let own = made.take().expect("it was opened");
        let mut this = Self { driver, own, heard };
        this.settle();
        this
    }

    /// With the sheet open.
    pub fn on_phone(controls: Controls) -> Self {
        let mut this = Self::open(PHONE, Pointer::Finger, controls);
        this.click(&names::MODEL);
        this
    }

    pub fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    pub fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.settle();
    }

    pub fn press(&mut self, keys: &str) {
        self.driver.press(keys);
        self.settle();
    }

    pub fn show(&mut self, controls: Controls) {
        let own = self.own.clone();
        self.driver
            .update(|_, cx| own.update(cx, |own, cx| own.show(feed(controls), cx)));
        self.settle();
    }

    pub fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    pub fn at(&mut self, name: &Name) -> [f32; 4] {
        let place = self.driver.find(name);
        let place = place.unwrap_or_else(|| panic!("there is no {}", name.as_str()));
        let (from, size) = (place.origin, place.size);
        [from.x, from.y, size.width, size.height].map(Into::into)
    }

    pub fn heard(&self) -> Vec<BoxEvent> {
        self.heard.take()
    }

    pub fn title(&mut self) -> String {
        let sheet = self.driver.heard(&names::SHEET).expect("it is open");
        sheet.label.expect("it has a title")
    }
}

pub fn model(provider: &str, id: &str, is_older: bool) -> Model {
    Model {
        provider: provider.into(),
        provider_label: provider.into(),
        model: id.into(),
        label: id.into(),
        description: Some(format!("The {id} one")),
        is_older,
    }
}

pub fn provider(id: &str, models: Models) -> Provider {
    Provider {
        id: id.into(),
        label: id.into(),
        models,
        picked: Vec::new(),
    }
}

/// With `count` models, the last of which is older.
pub fn ready(id: &str, count: usize) -> Provider {
    let own = |at| model(id, &format!("{id}-{at}"), at == count);
    provider(id, Models::Ready((1..=count).map(own).collect()))
}

pub fn select(key: &str, labels: &[&str]) -> Shape {
    let choice = |label: &&str| AgentOptionChoice {
        value: label.to_lowercase(),
        label: (*label).into(),
        description: None,
    };
    Shape::Select(SelectOption {
        key: key.into(),
        label: key.into(),
        icon: None,
        tooltip: key.into(),
        chosen: Some(labels[0].to_lowercase()),
        choices: labels.iter().map(choice).collect(),
        is_icon: false,
        is_changed: false,
    })
}

pub fn modes(count: usize) -> Vec<Mode> {
    let mode = |at: usize| Mode {
        id: format!("m{at}"),
        label: format!("Mode {at}"),
        description: None,
        sign: ModeSign::Check,
        is_unattended: at == 2,
        only_plans: false,
    };
    (1..=count).map(mode).collect()
}

pub fn controls() -> Controls {
    let level = |id: &str| Level {
        id: id.to_lowercase(),
        label: id.into(),
    };
    Controls {
        has_provider: true,
        model: "one/one-1".into(),
        models: Offer {
            can_switch: true,
            providers: vec![
                ready("one", 20),
                ready("two", 3),
                provider("three", Models::Failed("Not signed in".into())),
            ],
            provider: "one".into(),
            model: "one-1".into(),
            profiles: None,
            can_edit_profiles: true,
        },
        chosen: Chosen {
            model: Some("one-1".into()),
            levels: ["Off", "Low", "High"].map(level).into(),
            level: Some("low".into()),
        },
        modes: modes(3),
        mode: Some("m1".into()),
        usual_mode: None,
        options: vec![
            Shape::Toggle(ToggleOption {
                key: "fast".into(),
                label: "Fast".into(),
                icon: Some("zap".into()),
                tooltip: "Fast: Off".into(),
                is_on: false,
            }),
            select("speed", &["Normal", "Flex"]),
            select("length", &["As long as it takes", "Short"]),
            select("branch", &["A", "B", "C", "D", "E", "F", "G", "H"]),
        ],
    }
}

pub fn alone(count: usize) -> Controls {
    let mut controls = controls();
    controls.models.providers = vec![ready("one", count)];
    controls.models.can_switch = false;
    controls
}

pub fn option(key: &str, value: &str) -> BoxEvent {
    BoxEvent::Choose(Choice::Option(key.into(), value.into()))
}

pub fn picked(provider: &str, model: &str) -> [BoxEvent; 1] {
    [BoxEvent::Pick {
        provider: provider.into(),
        model: model.into(),
    }]
}

pub fn part(name: &Name, part: &str) -> Name {
    Name::of(name.as_str(), part)
}
