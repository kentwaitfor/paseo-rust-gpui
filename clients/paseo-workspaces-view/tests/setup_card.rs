//! Uses the card about the setup of worktrees as a person would.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::theme::Preference;
use paseo_workspaces::{HostId, SetupPlace};
use paseo_workspaces_view::names::{close_setup_card, open_setup, setup_card};
use paseo_workspaces_view::{SetupCard, SetupCardEvent};

struct Sidebar(Entity<SetupCard>);

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(320.)).child(self.0.clone())
    }
}

#[test]
fn the_card_leads_to_the_settings_or_goes_away() {
    let place = SetupPlace {
        host: HostId("host".into()),
        project: "one".into(),
        folder: "/work".into(),
    };
    let heard = Rc::<RefCell<Vec<_>>>::default();
    let (events, shown) = (Rc::clone(&heard), place.clone());
    let window = size(px(1200.), px(800.));
    let mut driver = Driver::open(window, Preference::Auto, move |_, cx| {
        let card = cx.new(|_| SetupCard::new(shown));
        cx.subscribe(
            &card,
            move |_: &mut Sidebar, _, event: &SetupCardEvent, _| {
                events.borrow_mut().push(event.clone());
            },
        )
        .detach();
        Sidebar(card)
    });

    let card = driver.find(&setup_card("one")).expect("it is there");
    let cross = driver.find(&close_setup_card("one")).unwrap();
    let button = driver.find(&open_setup("one")).unwrap();
    assert_eq!(card.size.width, px(320.));
    // Below the line at its top.
    assert_eq!((cross.right(), cross.top()), (px(304.), px(13.)));
    assert_eq!((button.left(), button.right()), (px(16.), px(304.)));
    assert_eq!(card.bottom() - button.bottom(), px(12.));

    driver.click(&open_setup("one"));
    driver.click(&close_setup_card("one"));
    let told = [
        SetupCardEvent::OpenSettings(place.clone()),
        SetupCardEvent::Closed(place),
    ];
    assert_eq!(heard.take(), told);
}
