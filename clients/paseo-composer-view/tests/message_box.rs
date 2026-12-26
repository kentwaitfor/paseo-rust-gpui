//! Writes in the box as a person would. Its places are those of Paseo's web app, as the pictures of
//! `parity/screens` show them.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Bounds, ClipboardItem, Context, Entity, Image, ImageFormat, Pixels, Size, Window, div, px, size,
};
use paseo_attachments::Item;
use paseo_attachments_view::{Album, names as attached};
use paseo_client::directory::Choice;
use paseo_client::prompts::When;
use paseo_client::references::Found;
use paseo_completion::{File, Own, Provided};
use paseo_composer::controls::{Chosen, Controls, Level, Mode, ModeSign, Shape, ToggleOption};
use paseo_composer::models::{Models, Offer, Provider, Row as Model};
use paseo_composer::{Context as Held, Queue, SendKey, Situation, Waiting};
use paseo_composer_view::{
    BoxEvent, Commands, Feed, MessageBox, Offers, Repository, Wanted, names,
};
use paseo_protocol::ActiveTurnBehavior;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::metrics::{Metric, Tone};
use paseo_ui::names::Name;
use paseo_ui::picker::PICKER;
use paseo_ui::pointer::Pointer;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::Preference;
use serde_json::json;

#[path = "message_box/creating.rs"]
mod creating;
#[path = "message_box/holding.rs"]
mod holding;
#[path = "message_box/large.rs"]
mod large;
#[path = "message_box/writing.rs"]
mod writing;

const WIDE: Size<Pixels> = size(px(1440.), px(900.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const NOW: When = When::Now(ActiveTurnBehavior::Steer);

/// The box where a chat has it.
struct Place(Entity<MessageBox>);

impl Render for Place {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.0.read(cx).is_large() {
            return div().size_full().child(self.0.clone());
        }
        let is_wide = window.viewport_size().width > px(500.);
        let sidebar = if is_wide { px(320.) } else { px(0.) };
        let own = div().w_full().max_w(px(820.)).child(self.0.clone());
        let dock = div().px_4().pb_4().flex().justify_center().child(own);
        let screen = div().size_full().pl(sidebar).flex().flex_col();
        screen.justify_end().child(dock)
    }
}

struct Writer {
    driver: Driver,
    own: Entity<MessageBox>,
    heard: Rc<RefCell<Vec<BoxEvent>>>,
}

impl Writer {
    fn open(size: Size<Pixels>, pointer: Pointer, feed: Feed) -> Self {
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
            let own = cx.new(|cx| MessageBox::new("a", feed, ("", vec![]), album, window, cx));
            cx.subscribe(&own, move |_, _, event: &BoxEvent, _| {
                // These only say that something may be another one.
                if !matches!(
                    event,
                    BoxEvent::Changed | BoxEvent::Focused | BoxEvent::ListedReferences
                ) {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
            out.replace(Some(own.clone()));
            Place(own)
        });
        let own = made.take().expect("it was opened");
        Self { driver, own, heard }
    }

    /// With a mouse in a wide window, and the caret in the box.
    fn at_desk(feed: Feed) -> Self {
        let mut writer = Self::open(WIDE, Pointer::Mouse, feed);
        writer.driver.click(&names::TEXT);
        writer
    }

    fn text(&mut self) -> String {
        let own = self.own.clone();
        self.driver.update(|_, cx| own.read(cx).text(cx).to_owned())
    }

    fn heard(&self) -> Vec<BoxEvent> {
        self.heard.take()
    }

    fn sent(&mut self, result: Result<(), &str>) {
        let own = self.own.clone();
        let result = result.map_err(Into::into);
        self.driver.update(|window, cx| {
            own.update(cx, |own, cx| own.sent(result, window, cx));
        });
    }

    fn label(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn at(&mut self, name: &Name) -> [f32; 4] {
        let Bounds { origin, size } = self.driver.find(name).expect("it is there");
        [origin.x, origin.y, size.width, size.height].map(Into::into)
    }
}

fn feed() -> Feed {
    Feed {
        is_connected: true,
        situation: Situation {
            has_queue: true,
            ..Situation::default()
        },
        sent: Rc::from(["second".to_owned(), "first".to_owned()]),
        context: Some(Held::default()),
        ..Feed::default()
    }
}

fn working() -> Feed {
    let mut feed = feed();
    feed.situation.is_working = true;
    feed
}

fn waiting(id: &str) -> Waiting {
    Waiting {
        id: id.into(),
        sender: None,
        text: format!("Text of {id}"),
        attachments: None,
        switch: None,
        can_edit: true,
        is_busy: false,
    }
}

fn send(text: &str, when: When) -> BoxEvent {
    BoxEvent::Send {
        text: text.into(),
        items: vec![],
        when,
    }
}

#[test]
fn it_is_where_paseo_has_it() {
    let mut wide = Writer::open(WIDE, Pointer::Mouse, feed());
    assert_eq!(wide.at(&names::BOX), [470., 768., 820., 116.]);
    assert_eq!(wide.at(&names::SEND), [1251., 843., 28., 28.]);
    let mut phone = Writer::open(PHONE, Pointer::Finger, feed());
    assert_eq!(phone.at(&names::BOX), [16., 708., 358., 120.]);
    assert_eq!(phone.at(&names::SEND), [329., 783., 36., 36.]);
    // As in Paseo's web page on a phone.
    assert!(phone.is_there(&names::FOCUS_HINT));
}

#[test]
fn it_grows_with_the_text_up_to_half_of_the_window() {
    let mut writer = Writer::at_desk(feed());
    writer.driver.press("shift-enter shift-enter shift-enter");
    let [_, top, _, height] = writer.at(&names::BOX);
    assert!(height > 116., "{height}");
    assert_eq!(top + height, 884., "it grows upwards");
    for _ in 0..40 {
        writer.driver.press("shift-enter");
    }
    let [.., height] = writer.at(&names::BOX);
    assert_eq!(height, 116. - 46. + 450.);
}

#[test]
fn return_sends_and_shift_makes_a_new_line() {
    let mut writer = Writer::at_desk(feed());
    writer.driver.press("enter");
    writer.driver.type_text("  ");
    writer.driver.press("enter");
    assert!(writer.heard().is_empty(), "there is nothing to send");

    writer.driver.type_text("one");
    writer.driver.press("shift-enter");
    writer.driver.type_text("two");
    writer.driver.press("enter");
    assert_eq!(writer.heard(), [send("one\ntwo", NOW)]);
    assert_eq!(writer.text(), "");

    // As long as it is on its way, nothing else goes.
    writer.driver.type_text("three");
    writer.driver.press("enter");
    assert!(writer.heard().is_empty());
    assert_eq!(writer.text(), "three\n");
    writer.sent(Ok(()));
    assert_eq!(writer.text(), "three\n");
    writer.driver.press("enter");
    assert_eq!(writer.heard(), [send("three", NOW)]);
}

#[test]
fn control_with_return_lets_a_message_wait_for_a_working_agent() {
    let mut writer = Writer::at_desk(working());
    writer.driver.type_text("now");
    writer.driver.press("enter");
    writer.sent(Ok(()));
    writer.driver.type_text("later");
    writer.driver.press("ctrl-enter");
    assert_eq!(
        writer.heard(),
        [send("now", NOW), send("later", When::Later)]
    );
}

#[test]
fn a_finger_sends_only_with_the_button() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed());
    writer.driver.click(&names::TEXT);
    writer.driver.type_text("one");
    writer.driver.press("enter");
    writer.driver.type_text("two");
    assert!(writer.heard().is_empty());
    writer.driver.click(&names::SEND);
    assert_eq!(writer.heard(), [send("one\ntwo", NOW)]);
}

#[test]
fn a_message_that_failed_comes_back() {
    let mut writer = Writer::at_desk(feed());
    writer.driver.type_text("one");
    writer.driver.click(&names::SEND);
    assert!(writer.driver.has_focus(&names::TEXT));
    writer.sent(Err("It broke"));
    assert_eq!(writer.text(), "one");
    assert_eq!(writer.label(&names::ERROR).as_deref(), Some("It broke"));

    // The next one takes away what went wrong.
    writer.driver.press("enter");
    assert!(!writer.is_there(&names::ERROR));
    // What is written by now is worth more than what failed.
    writer.driver.type_text("two");
    writer.sent(Err("It broke"));
    assert_eq!(writer.text(), "two");
    assert!(writer.is_there(&names::ERROR));
}

#[test]
fn a_working_agent_can_be_stopped_while_nothing_is_written() {
    let mut writer = Writer::at_desk(working());
    assert_eq!(writer.label(&names::STOP).as_deref(), Some("Stop agent"));
    writer.driver.click(&names::STOP);
    assert_eq!(writer.heard(), [BoxEvent::Stop]);
    writer.driver.type_text("one");
    assert!(!writer.is_there(&names::STOP));
    let label = writer.label(&names::SEND);
    assert_eq!(label.as_deref(), Some("Send and steer"));

    // While a message is on its way, a press stops the agent too.
    writer.driver.press("enter");
    writer.heard();
    writer.driver.type_text("two");
    let label = writer.label(&names::SEND);
    assert_eq!(label.as_deref(), Some("Interrupt agent"));
    writer.driver.click(&names::SEND);
    assert_eq!(writer.heard(), [BoxEvent::Stop]);

    let mut writer = Writer::at_desk(Feed {
        is_connected: false,
        ..working()
    });
    writer.driver.click(&names::STOP);
    assert!(writer.heard().is_empty());
}

#[test]
fn the_arrows_bring_back_what_was_sent() {
    let mut writer = Writer::at_desk(feed());
    writer.driver.press("up");
    assert_eq!(writer.text(), "second");
    writer.driver.press("up");
    assert_eq!(writer.text(), "first");
    writer.driver.press("down down");
    assert_eq!(writer.text(), "");
    writer.driver.type_text("own");
    writer.driver.press("up");
    assert_eq!(writer.text(), "own");
}

#[test]
fn something_can_be_done_with_each_message_that_waits() {
    let taken = Waiting {
        can_edit: false,
        ..waiting("b")
    };
    let busy = Waiting {
        is_busy: true,
        ..waiting("c")
    };
    let mut writer = Writer::at_desk(Feed {
        queue: Queue {
            waiting: vec![waiting("a"), taken, busy],
            is_paused: true,
            has_failed: false,
        },
        ..working()
    });
    writer.driver.click(&names::edit("a"));
    writer.driver.click(&names::send_now("a"));
    writer.driver.click(&names::cancel("b"));
    writer.driver.click(&names::cancel("c"));
    assert!(!writer.is_there(&names::edit("b")));
    assert_eq!(
        writer.heard(),
        [
            BoxEvent::Edit("a".into()),
            BoxEvent::SendNow("a".into()),
            BoxEvent::Cancel("b".into()),
        ]
    );
}

#[test]
fn many_messages_that_wait_leave_the_box_its_place() {
    let feed = Feed {
        queue: Queue {
            waiting: (0..30).map(|at| waiting(&at.to_string())).collect(),
            ..Queue::default()
        },
        ..feed()
    };
    for (size, pointer, highest) in [(WIDE, Pointer::Mouse, 240.), (PHONE, Pointer::Finger, 140.)] {
        let mut writer = Writer::open(size, pointer, feed.clone());
        let [_, top, _, height] = writer.at(&names::QUEUE);
        assert_eq!(height, highest);
        let [_, below, ..] = writer.at(&names::BOX);
        assert_eq!(top + height + 12., below);
    }
}

#[test]
fn the_hint_goes_when_the_caret_comes() {
    let mut writer = Writer::open(WIDE, Pointer::Mouse, feed());
    assert!(writer.is_there(&names::FOCUS_HINT));
    writer.driver.click(&names::TEXT);
    assert!(!writer.is_there(&names::FOCUS_HINT));
}

fn model(id: &str, is_older: bool) -> Model {
    Model {
        provider: "somebody".into(),
        provider_label: "Somebody".into(),
        model: id.into(),
        label: id.into(),
        description: Some(format!("The {id} one")),
        is_older,
    }
}

fn offer(models: Models) -> Offer {
    Offer {
        can_switch: false,
        providers: vec![Provider {
            id: "somebody".into(),
            label: "Somebody".into(),
            models,
            picked: Vec::new(),
        }],
        provider: "somebody".into(),
        model: "fast".into(),
        profiles: None,
        can_edit_profiles: true,
    }
}

fn controls() -> Controls {
    let level = |id: &str| Level {
        id: id.into(),
        label: id.into(),
    };
    let mode = |id: &str| Mode {
        id: id.into(),
        label: id.into(),
        description: None,
        sign: ModeSign::Check,
        is_unattended: false,
        only_plans: false,
    };
    Controls {
        has_provider: true,
        model: "somebody/Fast".into(),
        models: offer(Models::Ready(vec![
            model("fast", false),
            model("slow", false),
            model("first", true),
        ])),
        chosen: Chosen {
            model: Some("fast".into()),
            levels: ["Low", "High"].map(level).into(),
            level: Some("High".into()),
        },
        modes: ["Build", "Plan"].map(mode).into(),
        mode: Some("Build".into()),
        usual_mode: None,
        options: vec![Shape::Toggle(ToggleOption {
            key: "fast_mode".into(),
            label: "Fast".into(),
            icon: Some("zap".into()),
            tooltip: "Fast: Off".into(),
            is_on: false,
        })],
    }
}

fn choosing() -> Feed {
    Feed {
        controls: Some(controls()),
        ..feed()
    }
}

#[test]
fn what_can_be_chosen_is_in_a_row_below_the_text() {
    let mut writer = Writer::at_desk(choosing());
    let [left, top, width, height] = writer.at(&names::CONTROLS);
    // Paseo has a button for the voice behind the meter.
    assert_eq!([left, top, left + width, height], [513., 843., 1219., 28.]);
    let label = writer.label(&names::MODEL);
    assert_eq!(label.as_deref(), Some("Select model (somebody/Fast)"));
    let label = writer.label(&names::THINKING);
    assert_eq!(label.as_deref(), Some("Select thinking option (High)"));
    let label = writer.label(&names::MODE);
    assert_eq!(label.as_deref(), Some("Select agent mode (Build)"));
    let names = [names::MODEL, names::THINKING, names::MODE];
    let mut before = left;
    for name in names {
        let [left, top, width, height] = writer.at(&name);
        assert_eq!([left, top, height], [before, 843., 28.]);
        before = left + width + 4.;
    }
    let fast = names::option("fast_mode");
    assert_eq!(writer.at(&fast), [before, 843., 28., 28.]);

    writer.driver.click(&fast);
    let on = Choice::Option("fast_mode".into(), true.into());
    assert_eq!(writer.heard(), [BoxEvent::Choose(on)]);
    assert!(writer.driver.has_focus(&names::TEXT));
}

#[test]
fn a_list_opens_above_its_button() {
    let mut writer = Writer::at_desk(choosing());
    writer.driver.click(&names::MODE);
    let [left, top, width, height] = writer.at(&PICKER);
    assert_eq!([left, width], [writer.at(&names::MODE)[0], 260.]);
    assert!(top + height < 843.);
    writer.driver.press("down enter");
    let plan = BoxEvent::Choose(Choice::Mode("Plan".into()));
    assert_eq!(writer.heard(), [plan]);
    assert!(!writer.is_there(&PICKER));
    assert!(writer.driver.has_focus(&names::TEXT));

    writer.driver.click(&names::THINKING);
    assert_eq!(writer.at(&PICKER)[2], 200.);
    writer.driver.press("up enter");
    let low = BoxEvent::Choose(Choice::Thinking("Low".into()));
    assert_eq!(writer.heard(), [low]);
}

#[test]
fn keys_go_to_the_next_mode_and_level() {
    let mut writer = Writer::at_desk(choosing());
    writer.driver.press("shift-tab");
    writer.driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-shift-/",
        Keyboard::Other => "ctrl-shift-/",
    });
    let chosen = [Choice::Mode("Plan".into()), Choice::Thinking("Low".into())];
    assert_eq!(writer.heard(), chosen.map(BoxEvent::Choose));
    assert!(writer.driver.has_focus(&names::TEXT));

    // Without a connection there is nothing to choose, and the key does what it does elsewhere.
    let mut writer = Writer::at_desk(Feed {
        is_connected: false,
        ..choosing()
    });
    writer.driver.click(&names::MODE);
    assert!(!writer.is_there(&PICKER));
    writer.driver.click(&names::TEXT);
    writer.driver.press("shift-tab");
    assert!(writer.heard().is_empty());
}

#[test]
fn on_a_phone_all_is_behind_the_model() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, choosing());
    assert_eq!(writer.at(&names::MODEL)[3], 36.);
    for name in [names::THINKING, names::MODE, names::option("fast_mode")] {
        assert!(!writer.is_there(&name));
    }
}

const MODELS_KEY: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-/",
    Keyboard::Other => "ctrl-/",
};

fn chose(model: &str) -> [BoxEvent; 1] {
    [BoxEvent::Pick {
        provider: "somebody".into(),
        model: model.into(),
    }]
}

#[test]
fn the_models_are_in_a_list_above_their_button() {
    let mut writer = Writer::at_desk(choosing());
    writer.driver.click(&names::MODEL);
    let [left, top, width, height] = writer.at(&names::MODEL_LIST);
    // With one provider there is no rail.
    assert!((width - 360.).abs() <= 2., "{width}");
    assert!(top + height < 843.);
    assert!(!writer.is_there(&names::MODEL_RAIL));
    assert!(writer.driver.has_focus(&names::MODEL_SEARCH));

    // Above are the search, with 8 twice and a line below it, and the provider's name with 36.
    let [_, _, _, text] = writer.at(&names::MODEL_SEARCH);
    let first = top + text + 33. + 36.;
    let fast = names::model("somebody", "fast");
    assert_eq!(writer.at(&fast), [left, first, width, 36.]);
    let slow = names::model("somebody", "slow");
    assert_eq!(writer.at(&slow), [left, first + 36., width, 36.]);

    writer.driver.click(&slow);
    assert_eq!(writer.heard(), chose("slow"));
    assert!(!writer.is_there(&names::MODEL_LIST));
    assert!(writer.driver.has_focus(&names::TEXT));

    // Whoever hears it knows whether the agent has this one already.
    writer.driver.click(&names::MODEL);
    writer.driver.click(&fast);
    assert_eq!(writer.heard(), chose("fast"));
    assert!(!writer.is_there(&names::MODEL_LIST));
}

#[test]
fn another_provider_can_be_chosen_and_cancelled() {
    let own = controls();
    let mut models = own.models.clone();
    let other = Model {
        provider: "other".into(),
        ..model("else", false)
    };
    models.providers.push(Provider {
        id: "other".into(),
        label: "Other".into(),
        models: Models::Ready(vec![other]),
        picked: Vec::new(),
    });
    let mut writer = Writer::at_desk(Feed {
        controls: Some(Controls { models, ..own }),
        ..feed()
    });
    writer.driver.click(&names::MODEL);
    writer.driver.click(&names::provider("other"));
    writer.driver.click(&names::model("other", "else"));
    let picked = BoxEvent::Pick {
        provider: "other".into(),
        model: "else".into(),
    };
    assert_eq!(writer.heard(), [picked]);
    assert!(!writer.is_there(&names::SWITCH));

    let feed = Feed {
        switch: Some("Switching to Other on next message".into()),
        ..choosing()
    };
    let own = writer.own.clone();
    let update = |_: &mut Window, cx: &mut gpui::App| own.update(cx, |own, cx| own.show(feed, cx));
    writer.driver.update(update);
    // It ends 12 above the box: a button of 28, with 4 and a line around it.
    assert_eq!(writer.at(&names::SWITCH), [470., 718., 820., 38.]);
    writer.driver.click(&names::SWITCH_CANCEL);
    assert_eq!(writer.heard(), [BoxEvent::CancelSwitch]);
}

#[test]
fn older_models_are_behind_a_row() {
    let mut writer = Writer::at_desk(choosing());
    writer.driver.click(&names::MODEL);
    let first = names::model("somebody", "first");
    assert!(!writer.is_there(&first));
    let fold = names::model_fold("somebody");
    assert_eq!(writer.label(&fold).as_deref(), Some("Older models (1)"));
    writer.driver.click(&fold);
    assert!(writer.is_there(&first));
    assert!(writer.driver.has_focus(&names::MODEL_SEARCH));
    writer.driver.click(&fold);
    assert!(!writer.is_there(&first));
}

#[test]
fn keys_open_search_and_choose_a_model() {
    let mut writer = Writer::at_desk(choosing());
    writer.driver.click(&names::TEXT);
    writer.driver.press(MODELS_KEY);
    assert!(writer.is_there(&names::MODEL_LIST));
    writer.driver.press(MODELS_KEY);
    assert!(!writer.is_there(&names::MODEL_LIST));
    assert!(writer.driver.has_focus(&names::TEXT));

    writer.driver.press(MODELS_KEY);
    writer.driver.press("down enter");
    assert_eq!(writer.heard(), chose("slow"));

    // A search also finds the older ones.
    writer.driver.press(MODELS_KEY);
    writer.driver.type_text("first");
    assert!(!writer.is_there(&names::model("somebody", "slow")));
    writer.driver.press("enter");
    assert_eq!(writer.heard(), chose("first"));

    writer.driver.press(MODELS_KEY);
    writer.driver.type_text("nothing like it");
    assert!(writer.is_there(&names::NO_MODELS_FOUND));
    writer.driver.press("escape");
    assert!(!writer.is_there(&names::MODEL_LIST));
    assert!(writer.driver.has_focus(&names::TEXT));
}

#[test]
fn a_provider_that_failed_can_be_tried_again() {
    let failed = Feed {
        controls: Some(Controls {
            models: offer(Models::Failed("Not signed in".into())),
            ..controls()
        }),
        ..feed()
    };
    let mut writer = Writer::at_desk(failed);
    writer.driver.click(&names::MODEL);
    writer.driver.click(&names::MODELS_RETRY);
    let retry = BoxEvent::RetryProvider("somebody".into());
    assert_eq!(writer.heard(), [retry]);
    let label = writer.label(&names::MODELS_RETRY);
    assert_eq!(label.as_deref(), Some("Retrying..."));
    // It is asked once until there is an answer.
    writer.driver.click(&names::MODELS_RETRY);
    assert!(writer.heard().is_empty());

    let own = writer.own.clone();
    writer
        .driver
        .update(|_, cx| own.update(cx, |own, cx| own.retried(cx)));
    let label = writer.label(&names::MODELS_RETRY);
    assert_eq!(label.as_deref(), Some("Retry"));
}

fn file(id: &str) -> Item {
    let file = json!({
        "type": "uploaded_file", "id": id, "fileName": format!("{id}.csv"), "size": 1,
        "mimeType": "text/csv", "path": "/there",
    });
    Item::File(serde_json::from_value(file).expect("a file"))
}

#[test]
fn what_goes_with_a_message_is_above_the_text() {
    let mut writer = Writer::open(WIDE, Pointer::Mouse, feed());
    let own = writer.own.clone();
    writer.driver.update(|_, cx| {
        own.update(cx, |own, cx| own.add(vec![file("a"), file("b")], cx));
    });
    // As in the web app, but for the width of the text.
    assert_eq!(writer.at(&names::BOX), [470., 728., 820., 156.]);
    assert_eq!(writer.at(&names::TRAY), [487., 745., 786., 28.]);
    assert_eq!(writer.at(&names::ATTACH), [481., 843., 28., 28.]);
    writer
        .driver
        .click(&attached::remove("composer-a", "file:a"));
    writer.driver.click(&names::SEND);
    let sent = BoxEvent::Send {
        text: String::new(),
        items: vec![file("b")],
        when: NOW,
    };
    assert_eq!(writer.heard(), [sent]);
    assert!(!writer.is_there(&names::TRAY));
    writer.sent(Err("No"));
    assert!(writer.is_there(&names::TRAY), "it did not go");
}

#[test]
fn a_message_waits_for_its_files() {
    let mut writer = Writer::at_desk(feed());
    writer.driver.type_text("Look");
    let own = writer.own.clone();
    let upload = writer
        .driver
        .update(|_, cx| own.update(cx, |own, cx| own.uploads(vec!["a.csv".into()], cx)));
    assert!(writer.is_there(&names::SPINNER));
    writer.driver.press("enter");
    assert!(writer.heard().is_empty());
    writer.driver.press("backspace");
    let own = writer.own.clone();
    writer.driver.update(|_, cx| {
        own.update(cx, |own, cx| own.uploaded(&upload, vec![file("a")], cx));
    });
    writer.driver.press("enter");
    let sent = BoxEvent::Send {
        text: "Look".into(),
        items: vec![file("a")],
        when: NOW,
    };
    assert_eq!(writer.heard(), [sent]);
}

#[test]
fn a_menu_adds_pictures_and_files() {
    let mut writer = Writer::open(WIDE, Pointer::Mouse, feed());
    writer.driver.click(&names::ATTACH);
    let [left, top, width, height] = writer.at(&names::ATTACH_MENU);
    assert_eq!([left, top, width, height], [481., 741., 220., 94.]);
    writer.driver.click(&names::ADD_PICTURE);
    writer.driver.click(&names::ATTACH);
    writer.driver.click(&names::ADD_FILE);
    let wanted = [Wanted::Pictures, Wanted::Files].map(BoxEvent::Attach);
    assert_eq!(writer.heard(), wanted);

    let mut feed = feed();
    feed.is_connected = false;
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed);
    let [left, top, width, height] = writer.at(&names::ATTACH);
    assert_eq!([left.round(), top, width, height], [22., 783., 36., 36.]);
    writer.driver.click(&names::ATTACH);
    assert!(!writer.is_there(&names::ATTACH_MENU));
}

#[test]
fn a_picture_can_be_pasted() {
    let mut writer = Writer::at_desk(feed());
    let paste = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-v",
        Keyboard::Other => "ctrl-v",
    };
    let mut pasted = |format| {
        writer.driver.update(|_, cx| {
            let image = Image::from_bytes(format, b"bytes".to_vec());
            cx.write_to_clipboard(ClipboardItem::new_image(&image));
        });
        writer.driver.press(paste);
        writer.is_there(&names::TRAY)
    };
    assert!(!pasted(ImageFormat::Svg), "agents can't look at drawings");
    assert!(pasted(ImageFormat::Png));
    writer.driver.press("enter");
    let heard = writer.heard();
    let [BoxEvent::Send { items, .. }] = &heard[..] else {
        panic!("one message: {heard:?}");
    };
    let [Item::Picture(picture)] = &items[..] else {
        panic!("one picture: {items:?}");
    };
    assert_eq!(picture.name.as_deref(), Some("image.png"));
    assert_eq!(&*picture.bytes, b"bytes");
}

fn session() -> Rc<[Metric]> {
    let metric = |label: &'static str, value: &'static str| Metric {
        label: label.into(),
        value: value.into(),
        tone: Tone::Plain,
    };
    Rc::from([metric("Turns", "3"), metric("Cost", "$1.20")])
}

fn used() -> Held {
    let usage = json!({
        "contextWindowUsedTokens": 12_400, "contextWindowMaxTokens": 200_000,
        "totalCostUsd": 0.254,
    });
    Held::of(Some(&serde_json::from_value(usage).expect("a usage")))
}

#[test]
fn the_meter_tells_more_if_the_provider_does() {
    let feed = Feed {
        context: Some(used()),
        ..feed()
    };
    let mut writer = Writer::at_desk(feed.clone());
    writer.driver.hover(&names::METER);
    let [_, _, width, height] = writer.at(&names::METER_DETAILS);
    assert_eq!(width, 218.);

    let mut writer = Writer::at_desk(Feed {
        session: session(),
        ..feed
    });
    writer.driver.hover(&names::METER);
    let [_, _, width, more] = writer.at(&names::METER_DETAILS);
    assert_eq!(width, 300.);
    // Two lines and more space, but the session's cost is not told twice.
    assert!(more > height, "{more} is not more than {height}");
}

#[test]
fn a_phone_opens_the_details_of_the_meter_from_below() {
    let mut writer = Writer::open(PHONE, Pointer::Finger, feed());
    writer.driver.click(&names::METER);
    for _ in 0..60 {
        writer.driver.wait(Duration::from_millis(16));
    }
    let [left, top, width, height] = writer.at(&names::METER_DETAILS);
    let whole = f32::from(PHONE.height);
    assert_eq!((left, width), (0., f32::from(PHONE.width)));
    assert_eq!(top + height, whole);
    assert!(height < whole / 3.);
}

/// With three commands and with files.
fn offering() -> Feed {
    let commands = ["fast", "fix", "review"].map(|name| Provided {
        name: name.into(),
        description: format!("Does {name}"),
        ..Provided::default()
    });
    Feed {
        offers: Offers {
            commands: Commands::Ready(Rc::from(commands)),
            provider: Some("Mock".into()),
            has_own: true,
            has_files: true,
            is_connected: true,
        },
        ..feed()
    }
}

impl Writer {
    fn found(&mut self, query: &str, paths: &[&str]) {
        let files = paths.iter().map(|path| File {
            path: (*path).into(),
            is_folder: false,
        });
        let files = files.collect();
        let own = self.own.clone();
        self.driver.update(|_, cx| {
            own.update(cx, |own, cx| own.found_files(query, Ok(files), cx));
        });
    }
}

#[test]
fn commands_are_offered_above_the_box() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("/f");
    let [left, top, width, height] = writer.at(&names::COMPLETION);
    let [own_left, own_top, own_width, _] = writer.at(&names::BOX);
    assert_eq!((left, width), (own_left, own_width));
    assert_eq!(height, 82., "two rows");
    assert_eq!(top + height, own_top - 12.);
    // The best one is the closest to the text.
    assert!(!writer.is_there(&names::completion("/review")));
    let [_, best, ..] = writer.at(&names::completion("/fix"));
    let [_, other, ..] = writer.at(&names::completion("/fast"));
    assert_eq!((best - other).abs(), 36.);

    writer.driver.type_text("a");
    writer.driver.press("tab");
    assert_eq!(writer.text(), "/fast ");
    assert!(!writer.is_there(&names::COMPLETION));
    assert_eq!(
        writer.heard(),
        [BoxEvent::ListCommands],
        "it is not sent yet"
    );
}

#[test]
fn a_press_on_a_command_writes_it() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("/r");
    writer.driver.click(&names::completion("/review"));
    assert_eq!(writer.text(), "/review ");
    assert!(writer.driver.has_focus(&names::TEXT));
    writer.driver.type_text("it");
    assert_eq!(writer.text(), "/review it");
}

#[test]
fn escape_takes_away_a_command_but_not_from_a_working_agent() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("/f");
    writer.driver.press("escape");
    assert_eq!(writer.text(), "");
    let mut feed = offering();
    feed.situation.is_working = true;
    let mut writer = Writer::at_desk(feed);
    writer.driver.type_text("/f");
    writer.driver.press("escape");
    assert_eq!(writer.text(), "/f");
}

#[test]
fn paseos_own_commands_run_at_once() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("/exi");
    writer.driver.press("enter");
    assert_eq!(
        writer.heard(),
        [BoxEvent::ListCommands, BoxEvent::Run(Own::Exit)]
    );
    assert_eq!(writer.text(), "");
    // Another name for the same is not to see, but works.
    writer.driver.type_text("/new");
    assert!(writer.is_there(&names::completion("/clear")));
    writer.driver.press("enter");
    assert_eq!(
        writer.heard(),
        [BoxEvent::ListCommands, BoxEvent::Run(Own::Clear)]
    );

    let mut feed = offering();
    feed.offers.has_own = false;
    let mut writer = Writer::at_desk(feed);
    writer.driver.type_text("/exit");
    assert!(!writer.is_there(&names::completion("/exit")));
}

#[test]
fn files_are_looked_for_after_a_moment() {
    let mut writer = Writer::at_desk(offering());
    writer.driver.type_text("See @rea");
    writer.driver.wait(Duration::from_millis(200));
    // As in Paseo, all files are looked for as soon as there is an `@`.
    let searches = ["", "rea"].map(|text| BoxEvent::SearchFiles(text.into()));
    assert_eq!(writer.heard(), searches);
    assert!(writer.is_there(&names::COMPLETION_LOADING));
    writer.found("other", &["wrong.md"]);
    assert!(!writer.is_there(&names::completion("wrong.md")));
    writer.found("rea", &["README.md", "docs/read.md"]);
    writer.driver.press("up up enter");
    assert_eq!(writer.text(), "See \"README.md\"");
}

#[test]
fn commands_that_failed_can_be_asked_for_again() {
    let mut feed = offering();
    feed.offers.commands = Commands::Failed("It broke".into());
    let mut writer = Writer::at_desk(feed);
    writer.driver.type_text("/");
    writer.driver.click(&names::COMPLETION_RETRY);
    assert_eq!(
        writer.heard(),
        [BoxEvent::ListCommands, BoxEvent::RetryCommands]
    );
    // There is nothing to choose, so the key does what it always does.
    writer.driver.press("enter");
    assert_eq!(writer.heard(), [send("/", NOW)]);
}

/// In a repository on GitLab.
fn in_repository() -> Feed {
    Feed {
        repository: Repository {
            host: "host".into(),
            folder: "/work".into(),
            remote: Some("git@gitlab.com:some/thing.git".into()),
            forge: Some("gitlab".into()),
            is_connected: true,
        },
        ..feed()
    }
}

fn merge_request() -> Found {
    let found = json!({
        "kind": "change_request", "forge": "gitlab", "number": 7, "title": "Fix it",
        "body": null, "url": "https://gitlab.com/some/thing/-/merge_requests/7",
    });
    serde_json::from_value(found).expect("a merge request")
}

impl Writer {
    fn found_references(&mut self, text: &str, found: Vec<Found>) {
        let own = self.own.clone();
        self.driver.update(|_, cx| {
            own.update(cx, |own, cx| own.found_references(text, Some(found), cx));
        });
    }

    fn items(&mut self) -> Vec<Item> {
        let own = self.own.clone();
        self.driver.update(|_, cx| own.read(cx).items().to_vec())
    }

    fn wants_forge(&mut self) -> bool {
        let own = self.own.clone();
        self.driver.update(|_, cx| own.read(cx).wants_forge(cx))
    }

    fn list_references(&mut self) {
        self.driver.click(&names::ATTACH);
        self.driver.click(&names::ADD_REFERENCE);
    }
}

#[test]
fn an_issue_is_picked_from_a_list_and_picked_again_to_take_it_away() {
    let option = Name::of(names::REFERENCES.as_str(), "option-0");
    let search = |text: &str| BoxEvent::SearchReferences(text.into());
    let mut writer = Writer::open(WIDE, Pointer::Mouse, in_repository());
    writer.driver.click(&names::ATTACH);
    let label = writer.label(&names::ADD_REFERENCE);
    assert_eq!(label.as_deref(), Some("Add issue or MR"));
    assert!(!writer.wants_forge());
    writer.driver.click(&names::ADD_REFERENCE);
    assert_eq!(writer.heard(), [search("")]);
    assert!(writer.wants_forge());
    writer.found_references("", vec![merge_request()]);
    let label = writer.label(&option);
    assert_eq!(label.as_deref(), Some("!7 Fix it"));
    writer.driver.click(&option);
    assert!(!writer.is_there(&names::REFERENCES), "it closes");
    assert_eq!(writer.items(), [Item::Reference(merge_request())]);
    assert!(writer.wants_forge(), "its name depends on it");

    let key = "change_request:7";
    let label = writer.label(&attached::remove("composer-a", key));
    assert_eq!(label.as_deref(), Some("Remove MR !7"));
    let label = writer.label(&attached::open("composer-a", key));
    assert_eq!(label.as_deref(), Some("Open MR !7"));

    writer.list_references();
    writer.driver.click(&option);
    assert!(writer.items().is_empty());
    assert!(!writer.wants_forge());
}

#[test]
fn a_link_brings_what_it_leads_to_until_that_is_taken_away() {
    let mut writer = Writer::at_desk(in_repository());
    writer
        .driver
        .type_text("See https://gitlab.com/some/thing/-/merge_requests/7");
    assert!(writer.heard().is_empty(), "not while somebody writes");
    writer.driver.wait(Duration::from_millis(310));
    let search = BoxEvent::SearchReferences("7".into());
    assert_eq!(writer.heard(), [search]);
    writer.found_references("7", vec![merge_request()]);
    assert_eq!(writer.items(), [Item::Reference(merge_request())]);

    let remove = attached::remove("composer-a", "change_request:7");
    writer.driver.click(&remove);
    writer.driver.click(&names::TEXT);
    writer.driver.type_text(" now");
    writer.driver.wait(Duration::from_millis(310));
    assert!(writer.heard().is_empty());
    assert!(writer.items().is_empty(), "the user did not want it");
}

#[test]
fn return_can_be_for_new_lines_only() {
    let mut feed = feed();
    feed.situation.key = SendKey::WithCommand;
    let mut writer = Writer::at_desk(feed);
    writer.driver.type_text("Hello");
    writer.driver.press("enter");
    assert_eq!(writer.text(), "Hello\n");
    assert!(writer.heard().is_empty());
    writer.driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-enter",
        Keyboard::Other => "ctrl-enter",
    });
    assert_eq!(writer.heard(), [send("Hello", NOW)]);
}

#[test]
fn a_message_waits_while_nothing_can_be_sent() {
    let blocked = Feed {
        is_blocked: true,
        ..feed()
    };
    let mut writer = Writer::at_desk(blocked);
    writer.driver.type_text("Go");
    writer.driver.click(&names::SEND);
    assert!(writer.heard().is_empty());
    assert_eq!(writer.text(), "Go");
    let own = writer.own.clone();
    writer
        .driver
        .update(|_, cx| own.update(cx, |own, cx| own.show(feed(), cx)));
    writer.driver.click(&names::SEND);
    assert_eq!(writer.heard(), [send("Go", NOW)]);
}
