//! The choice of a model in a form.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, px};
use paseo_composer::models::Offer;
use paseo_composer_view::{ModelPicked, ModelPicker, names};
use paseo_ui::control::{Control, Ring};
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, Named};
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::theme::Preference;

use crate::support::{DESKTOP, PHONE, controls};

const BUTTON: Name = Name::new("form-model");

struct Form(Entity<ModelPicker>);

impl Render for Form {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let picker = self.0.clone();
        let button = div().named(BUTTON).w(px(200.)).h(px(32.));
        let button = Control::new(BUTTON, button, Ring::Around(px(8.)));
        let button = button.on_click(Box::new(move |_, window, cx| {
            picker.update(cx, |picker, cx| picker.toggle(window, cx));
        }));
        let own = div().relative().w(px(200.)).child(button);
        div().size_full().p_8().child(own.child(self.0.clone()))
    }
}

struct Try {
    driver: Driver,
    picker: Entity<ModelPicker>,
    heard: Rc<RefCell<Vec<ModelPicked>>>,
}

fn open(size: Size<Pixels>, offer: Offer) -> Try {
    let made = Rc::new(RefCell::new(None));
    let heard = Rc::new(RefCell::new(Vec::new()));
    let (out, events) = (made.clone(), heard.clone());
    let driver = Driver::open_on(
        Device::forgetful(),
        size,
        Preference::Auto,
        move |window, cx| {
            let picker = cx.new(ModelPicker::new);
            picker.update(cx, |picker, cx| picker.show(offer, cx));
            cx.subscribe(&picker, move |_, _, event: &ModelPicked, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(picker.clone()));
            let mut shell = Shell::new(window, cx);
            shell.start(cx);
            let body = cx.new(|_| Form(picker)).into();
            shell.show(
                Screen {
                    header: None,
                    actions: None,
                    body,
                },
                cx,
            );
            shell
        },
    );
    let picker = made.take().expect("it was opened");
    let mut this = Try {
        driver,
        picker,
        heard,
    };
    this.settle();
    this
}

impl Try {
    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.settle();
    }

    fn is_open(&mut self) -> bool {
        let picker = self.picker.clone();
        self.driver.update(|_, cx| picker.read(cx).is_open(cx))
    }

    fn picks_one(&mut self, provider: Option<&str>) {
        self.click(&BUTTON);
        assert!(self.is_open());
        if let Some(provider) = provider {
            self.click(&names::provider(provider));
        }
        self.click(&names::model("one", "one-2"));
        let picked = ModelPicked::Model {
            provider: "one".into(),
            model: "one-2".into(),
        };
        assert_eq!(self.heard.take(), [picked]);
        assert!(!self.is_open());
    }
}

#[test]
fn at_a_desk_it_is_a_list_at_the_button() {
    let mut on = open(DESKTOP, controls().models);
    on.picks_one(None);
    assert!(on.driver.find(&names::MODEL_LIST).is_none());
}

#[test]
fn on_a_phone_it_is_a_sheet() {
    let mut on = open(PHONE, controls().models);
    on.click(&BUTTON);
    assert!(on.driver.find(&names::MODEL_SHEET).is_some());
    on.driver.press("escape");
    on.settle();
    assert!(on.driver.find(&names::MODEL_SHEET).is_none());
    assert!(!on.is_open());
    on.picks_one(None);
    assert!(on.driver.find(&names::MODEL_SHEET).is_none());
}
