//! All controls in the sheet of a narrow window. Its owner takes over each choice at once.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, point, px, size};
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
use paseo_ui::names::{Name, SHEET_BACK, SHEET_CLOSE};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(900.));
const CARD: Name = Name::new("agent-controls-model-sheet-card");
const MODELS_KEY: &str = match Keyboard::NATIVE {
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

struct Try {
    driver: Driver,
    own: Entity<MessageBox>,
    heard: Rc<RefCell<Vec<BoxEvent>>>,
}

fn feed(controls: Controls) -> Feed {
    Feed {
        controls: Some(controls),
        is_connected: true,
        situation: Situation::default(),
        ..Feed::default()
    }
}

impl Try {
    fn open(size: Size<Pixels>, pointer: Pointer, controls: Controls) -> Self {
        Self::open_in(px(260.), size, pointer, controls)
    }

    fn open_in(width: Pixels, size: Size<Pixels>, pointer: Pointer, controls: Controls) -> Self {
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
                    Rc::new(|_| Box::pin(async { None })),
                    Rc::new(|_| Box::pin(async { None })),
                )
            });
            let written = ("", vec![]);
            let own = cx.new(|cx| MessageBox::new("a", feed(controls), written, album, window, cx));
            cx.subscribe(&own, move |_, _, event: &BoxEvent, _| {
                if *event != BoxEvent::Changed {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
            out.replace(Some(own.clone()));
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            let body = cx.new(|_| Place(own, width)).into();
            shell.show(Screen { header: None, body }, cx);
            shell
        });
        let own = made.take().expect("it was opened");
        let mut this = Self { driver, own, heard };
        this.settle();
        this
    }

    /// With the sheet open.
    fn on_phone(controls: Controls) -> Self {
        let mut this = Self::open(PHONE, Pointer::Finger, controls);
        this.click(&names::MODEL);
        this
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.settle();
    }

    fn press(&mut self, keys: &str) {
        self.driver.press(keys);
        self.settle();
    }

    fn show(&mut self, controls: Controls) {
        let own = self.own.clone();
        self.driver
            .update(|_, cx| own.update(cx, |own, cx| own.show(feed(controls), cx)));
        self.settle();
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn at(&mut self, name: &Name) -> [f32; 4] {
        let place = self.driver.find(name);
        let place = place.unwrap_or_else(|| panic!("there is no {}", name.as_str()));
        let (from, size) = (place.origin, place.size);
        [from.x, from.y, size.width, size.height].map(Into::into)
    }

    fn heard(&self) -> Vec<BoxEvent> {
        self.heard.take()
    }

    fn title(&mut self) -> String {
        let sheet = self.driver.heard(&names::SHEET).expect("it is open");
        sheet.label.expect("it has a title")
    }
}

fn model(provider: &str, id: &str, is_older: bool) -> Model {
    Model {
        provider: provider.into(),
        provider_label: provider.into(),
        model: id.into(),
        label: id.into(),
        description: Some(format!("The {id} one")),
        is_older,
    }
}

fn provider(id: &str, models: Models) -> Provider {
    Provider {
        id: id.into(),
        label: id.into(),
        models,
        picked: Vec::new(),
    }
}

/// With `count` models, the last of which is older.
fn ready(id: &str, count: usize) -> Provider {
    let own = |at| model(id, &format!("{id}-{at}"), at == count);
    provider(id, Models::Ready((1..=count).map(own).collect()))
}

fn select(key: &str, labels: &[&str]) -> Shape {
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

fn modes(count: usize) -> Vec<Mode> {
    let mode = |at: usize| Mode {
        id: format!("m{at}"),
        label: format!("Mode {at}"),
        description: None,
        sign: ModeSign::Check,
        is_unattended: at == 2,
    };
    (1..=count).map(mode).collect()
}

fn controls() -> Controls {
    let level = |id: &str| Level {
        id: id.to_lowercase(),
        label: id.into(),
    };
    Controls {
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
        },
        chosen: Chosen {
            model: Some("one-1".into()),
            levels: ["Off", "Low", "High"].map(level).into(),
            level: Some("low".into()),
        },
        modes: modes(3),
        mode: Some("m1".into()),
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

fn alone(count: usize) -> Controls {
    let mut controls = controls();
    controls.models.providers = vec![ready("one", count)];
    controls.models.can_switch = false;
    controls
}

fn option(key: &str, value: &str) -> BoxEvent {
    BoxEvent::Choose(Choice::Option(key.into(), value.into()))
}

fn picked(provider: &str, model: &str) -> [BoxEvent; 1] {
    [BoxEvent::Pick {
        provider: provider.into(),
        model: model.into(),
    }]
}

fn part(name: &Name, part: &str) -> Name {
    Name::of(name.as_str(), part)
}

#[test]
fn the_first_page_has_all_from_the_model_to_the_mode() {
    let mut on = Try::on_phone(controls());
    assert_eq!(on.title(), "Agent settings");
    assert!(!on.is_there(&SHEET_BACK));
    let label = on.driver.heard(&names::SHEET_MODEL).unwrap().label;
    assert_eq!(label.as_deref(), Some("Select model (one/one-1)"));
    let parts = [
        names::SHEET_MODEL,
        names::SHEET_THINKING,
        names::option("speed"),
        names::option("length"),
        names::option("fast"),
        names::option("branch"),
        names::mode("m1"),
        names::mode("m3"),
    ];
    let places = parts.map(|name| on.at(&name));
    assert!(
        places.is_sorted_by(|one, next| one[1] < next[1]),
        "{places:?}"
    );
    // The first card is 16 from the sides, and 8 below the header.
    let [x, y, width, height] = places[0];
    assert_eq!((x, width, height), (17., 356., 44.));
    let top = on.at(&CARD)[1];
    assert!((y - (top + 24. + 65. + 8. + 1.)).abs() < 0.5, "{y} {top}");
}

#[test]
fn what_is_on_the_first_page_is_chosen_there() {
    let mut on = Try::on_phone(controls());
    on.click(&part(&names::option("speed"), "flex"));
    on.click(&part(&names::option("length"), "short"));
    on.click(&names::option("fast"));
    let expected = [
        option("speed", "flex"),
        option("length", "short"),
        BoxEvent::Choose(Choice::Option("fast".into(), true.into())),
    ];
    assert_eq!(on.heard(), expected);
    let level = on.at(&part(&names::SHEET_THINKING, "high"));
    let place = point(px(level[0] + level[2] / 2.), px(level[1] + 10.));
    on.driver.click_at(place);
    let high = BoxEvent::Choose(Choice::Thinking("high".into()));
    assert_eq!(on.heard(), [high]);
    on.settle();
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn a_mode_is_chosen_from_the_end_of_the_page() {
    let mut without = controls();
    without.options.clear();
    let mut on = Try::on_phone(without);
    on.click(&names::mode("m2"));
    let mode = BoxEvent::Choose(Choice::Mode("m2".into()));
    assert_eq!(on.heard(), [mode]);
    assert!(on.is_there(&names::SHEET_HOME));
}

#[test]
fn a_long_list_has_a_page_and_leads_back() {
    let mut on = Try::on_phone(controls());
    let mut few = controls();
    few.options.drain(..3);
    on.show(few);
    on.click(&names::option("branch"));
    assert_eq!(on.title(), "branch");
    assert!(!on.is_there(&names::PICKS_SEARCH));
    on.click(&SHEET_BACK);
    assert_eq!(on.title(), "Agent settings");
    on.click(&names::option("branch"));
    on.click(&part(&names::option("branch"), "b"));
    assert_eq!(on.heard(), [option("branch", "b")]);
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn many_modes_can_be_searched() {
    let mut many = controls();
    many.options.clear();
    many.modes = modes(12);
    let mut on = Try::on_phone(many);
    on.click(&names::MODE_CARD);
    assert_eq!(on.title(), "Mode");
    // A phone shows its keyboard only when somebody asks for it.
    assert!(!on.driver.has_focus(&names::PICKS_SEARCH));
    on.click(&names::PICKS_SEARCH);
    on.driver.type_text("MODE 1");
    on.settle();
    assert!(on.is_there(&names::mode("m12")));
    assert!(!on.is_there(&names::mode("m2")));
    on.click(&part(&names::PICKS_SEARCH, "clear"));
    assert!(on.is_there(&names::mode("m2")));
}

#[test]
fn one_provider_is_open_at_a_time() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    assert_eq!(on.title(), "Model");
    let open = names::open_provider("one");
    let [x, _, width, height] = on.at(&open);
    assert_eq!([x, width, height], [17., 356., 44.]);
    assert_eq!(on.at(&names::STACK_ROWS)[3], 220.);
    let next = on.at(&names::provider("two"))[1];
    assert!((next - on.at(&open)[1] - 44. - 220. - 11.).abs() < 0.5);
    on.click(&names::provider("two"));
    assert!(on.is_there(&names::provider("one")));
    on.click(&names::open_provider("two"));
    assert!(!on.is_there(&names::STACK_ROWS));
    on.click(&names::provider("three"));
    on.click(&names::MODELS_RETRY);
    assert_eq!(on.heard(), [BoxEvent::RetryProvider("three".into())]);
    on.click(&names::provider("two"));
    on.click(&names::model("two", "two-2"));
    assert_eq!(on.heard(), picked("two", "two-2"));
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn the_chosen_model_is_in_view() {
    let mut chosen = controls();
    chosen.models.model = "one-15".into();
    let mut on = Try::on_phone(chosen);
    on.click(&names::SHEET_MODEL);
    let list = on.at(&names::STACK_ROWS);
    let row = on.at(&names::model("one", "one-15"));
    assert!(row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3]);
}

#[test]
fn a_finger_scrolls_the_open_list_and_not_the_sheet() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    let (top, first) = (on.at(&CARD)[1], names::model("one", "one-1"));
    let row = on.at(&first);
    let from = point(px(200.), px(row[1] + 100.));
    let every = Duration::from_millis(16);
    on.driver.touch(from, &[(0., -30.); 3], every);
    on.driver.wait(every);
    on.driver.lift(true);
    on.settle();
    assert_eq!(on.at(&CARD)[1], top);
    let now = on.driver.find(&first);
    assert!(now.is_none_or(|now| now.top() < px(row[1] - 40.)));
    // Beside the list it moves the sheet.
    let two = on.at(&names::provider("two"));
    let from = point(px(200.), px(two[1] + 20.));
    on.driver.touch(from, &[(0., -30.); 4], every);
    on.driver.wait(every);
    on.driver.lift(false);
    on.settle();
    assert!(on.at(&CARD)[1] < top - 40.);
}

#[test]
fn a_finger_drags_the_slider_in_the_sheet() {
    let mut on = Try::on_phone(controls());
    let thumb = on.at(&part(&names::SHEET_THINKING, "thumb"));
    let from = point(px(thumb[0] + thumb[2] / 2.), px(thumb[1] + thumb[3] / 2.));
    let every = Duration::from_millis(16);
    on.driver.touch(from, &[(30., 0.); 5], every);
    on.driver.wait(every);
    on.driver.lift(false);
    on.settle();
    let high = BoxEvent::Choose(Choice::Thinking("high".into()));
    assert_eq!(on.heard(), [high]);
}

#[test]
fn models_that_are_alone_fill_the_page() {
    let mut on = Try::on_phone(alone(3));
    on.click(&names::SHEET_MODEL);
    let page = on.at(&names::STACK);
    // The card is only as high as its three rows and the fold, with 4 below them.
    let row = on.at(&names::model("one", "one-1"));
    let fold = on.at(&names::model_fold("one"));
    assert!(!on.is_there(&names::model("one", "one-3")));
    assert!(row[1] - page[1] < 60. && fold[1] + 36. < page[1] + page[3]);
    // Many scroll in the page.
    let mut on = Try::on_phone(alone(40));
    on.click(&names::SHEET_MODEL);
    let page = on.at(&names::STACK);
    let end = on.at(&names::model("one", "one-1"));
    let rows = (page[3] / end[3]) as usize;
    assert!(on.is_there(&names::model("one", &format!("one-{}", rows - 2))));
    assert!(!on.is_there(&names::model("one", "one-39")));
}

#[test]
fn a_search_goes_through_all_models() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    on.click(&names::STACK_SEARCH);
    on.driver.type_text("two");
    on.settle();
    assert!(on.is_there(&names::FOUND));
    assert!(on.is_there(&names::model("two", "two-3")));
    on.driver.type_text("zzz");
    on.settle();
    assert!(on.is_there(&names::NO_MODELS_FOUND));
}

#[test]
fn a_wide_window_has_a_dialog_for_the_keyboard() {
    let mut on = Try::open(DESKTOP, Pointer::Mouse, controls());
    on.click(&names::TEXT);
    on.press(MODELS_KEY);
    // 80 % of what is left between the margins.
    let card = on.at(&CARD);
    assert_eq!([card[0], card[2]], [340., 520.]);
    assert!((card[3] - 681.6).abs() < 0.5, "{}", card[3]);
    on.click(&names::SHEET_MODEL);
    assert!(on.driver.has_focus(&names::STACK_SEARCH));
    assert_eq!(on.at(&CARD)[3], card[3]);
    on.press("down enter");
    assert_eq!(on.heard(), picked("one", "one-2"));
    assert_eq!(on.title(), "Agent settings");
    // Escape takes back one thing at a time.
    on.click(&names::SHEET_MODEL);
    on.driver.type_text("two");
    on.settle();
    on.press("escape");
    assert!(on.is_there(&names::STACK));
    on.press("escape");
    assert_eq!(on.title(), "Agent settings");
    on.press("escape");
    assert!(!on.is_there(&names::SHEET));
    assert!(on.driver.has_focus(&names::TEXT));
    // The key that opens it closes it, wherever the keyboard is.
    for go in [None, Some(names::SHEET_MODEL)] {
        on.press(MODELS_KEY);
        if let Some(go) = go {
            on.click(&go);
        }
        on.press(MODELS_KEY);
        assert!(!on.is_there(&names::SHEET));
    }
}

#[test]
fn it_shows_what_changes_and_starts_anew() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    let mut next = controls();
    next.models.providers.push(ready("four", 2));
    on.show(next);
    assert!(on.is_there(&names::provider("four")));
    on.click(&SHEET_CLOSE);
    assert!(!on.is_there(&names::SHEET));
    on.click(&names::MODEL);
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn a_box_in_a_narrow_area_folds_its_controls() {
    // With what is beside it, the area is 500 wide from here on.
    for (width, folds) in [(467., true), (468., false)] {
        let mut on = Try::open_in(px(width), DESKTOP, Pointer::Mouse, controls());
        assert_eq!(on.is_there(&names::MODE), !folds, "at {width}");
        on.click(&names::MODEL);
        assert_eq!(on.is_there(&names::SHEET), folds, "at {width}");
    }
}

/// Wide enough for all but the options.
fn with_gathered() -> Try {
    let mut on = Try::open_in(px(560.), DESKTOP, Pointer::Mouse, controls());
    on.click(&names::OPTIONS);
    on
}

/// The place of a choice in the list of an option.
fn choice(option: &str, at: usize) -> Name {
    let list = Name::of(names::OPTION_CHOICES.as_str(), option);
    Name::of(list.as_str(), format!("option-{at}"))
}

#[test]
fn options_without_room_are_in_a_dialog() {
    let mut on = with_gathered();
    let sheet = on.driver.heard(&names::GATHERED).expect("it is open");
    assert_eq!(sheet.label.as_deref(), Some("Features"));
    let [x, y, width, height] = on.at(&names::option("fast"));
    assert_eq!([width, height], [478., 44.]);
    let below = on.at(&names::option("speed"));
    assert_eq!([below[0], below[1]], [x, y + 60.]);
    // One that is on or off has a list too.
    on.click(&names::option("fast"));
    let list = on.at(&choice("fast", 0));
    assert_eq!([list[0], list[2]], [x + 1., 476.]);
    on.click(&choice("fast", 0));
    on.click(&names::option("branch"));
    on.click(&choice("branch", 2));
    let heard = on.heard();
    let choose = |key: &str, value| BoxEvent::Choose(Choice::Option(key.into(), value));
    assert!(heard.contains(&choose("fast", true.into())));
    assert!(heard.contains(&choose("branch", "c".to_owned().into())));
    assert!(on.is_there(&names::GATHERED));
}

#[test]
fn escape_closes_the_list_of_an_option_first() {
    let mut on = with_gathered();
    on.click(&names::option("speed"));
    on.press("escape");
    assert!(!on.is_there(&choice("speed", 0)));
    assert!(on.is_there(&names::GATHERED));
    on.press("escape");
    assert!(!on.is_there(&names::GATHERED));
    assert!(on.driver.update(|_, cx| on.own.read(cx).is_focused()));
}

#[test]
fn gathered_options_show_what_changes() {
    let mut on = with_gathered();
    let mut fewer = controls();
    fewer.options.truncate(1);
    on.show(fewer.clone());
    assert!(on.is_there(&names::option("fast")));
    assert!(!on.is_there(&names::option("speed")));
    fewer.options.clear();
    on.show(fewer);
    assert!(!on.is_there(&names::GATHERED));
}

#[test]
fn a_level_with_a_long_name_is_chosen_from_a_list() {
    let mut own = controls();
    own.chosen.levels[2] = Level {
        id: "own".into(),
        label: "Think for quite a while".into(),
    };
    let mut on = Try::on_phone(own);
    let list = names::SHEET_THINKING;
    let own = Name::of(list.as_str(), "own");
    let [card, row] = [on.at(&list), on.at(&own)];
    assert_eq!([row[0], row[2], row[3]], [card[0] + 1., card[2] - 2., 44.]);
    on.click(&own);
    let chosen = BoxEvent::Choose(Choice::Thinking("own".into()));
    assert_eq!(on.heard(), [chosen]);
}
