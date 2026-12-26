//! How many lines changed in the workspace, above the message box.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Window, div, px, size};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use paseo_ui::driver::Driver;
use paseo_ui::theme::Preference;
use paseo_workspaces_view::names::{CHANGED_LINES, TRACK};
use paseo_workspaces_view::{OpenChanges, TrackView};

struct Page(Entity<TrackView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative().size_full().child(self.0.clone())
    }
}

fn now(_: &App) -> Zoned {
    Timestamp::UNIX_EPOCH.to_zoned(TimeZone::UTC)
}

#[test]
fn they_are_there_while_there_are_any_and_lead_to_the_changes() {
    let made = Rc::new(Cell::new(None));
    let presses = Rc::new(Cell::new(0));
    let (out, heard) = (made.clone(), presses.clone());
    let area = size(px(880.), px(600.));
    let mut driver = Driver::open(area, Preference::Auto, move |_, cx| {
        let track = cx.new(|cx| TrackView::new(now, cx));
        cx.subscribe(&track, move |_: &mut Page, _, _: &OpenChanges, _| {
            heard.set(heard.get() + 1);
        })
        .detach();
        out.set(Some(track.clone()));
        Page(track)
    });
    let track: Entity<TrackView> = made.take().expect("it was made");
    let show = |driver: &mut Driver, lines| {
        driver.update(|_, cx| track.update(cx, |track, cx| track.show_changes(lines, cx)));
    };
    for nothing in [None, Some((0, 0))] {
        show(&mut driver, nothing);
        assert!(driver.find(&TRACK).is_none(), "{nothing:?}");
    }
    show(&mut driver, Some((0, 1200)));
    let pill = driver.find(&CHANGED_LINES).expect("it is there");
    assert_eq!((pill.size.height, pill.bottom()), (px(32.), px(590.)));
    driver.click(&CHANGED_LINES);
    assert_eq!(presses.get(), 1);
}
