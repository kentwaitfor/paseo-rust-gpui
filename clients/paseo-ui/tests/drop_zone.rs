//! Files that are dragged here from another program.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Focusable, Window, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::drop_zone::DropZone;
use paseo_ui::names::Name;
use paseo_ui::text_field::{Kind, TextField};
use paseo_ui::theme::Preference;

struct Page {
    field: Entity<TextField>,
    taken: Rc<RefCell<Vec<PathBuf>>>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let taken = self.taken.clone();
        DropZone::new("zone", self.field.clone(), move |paths, _, _| {
            taken.borrow_mut().extend(paths);
        })
    }
}

#[test]
fn files_are_taken_right_after_a_key() {
    let taken = Rc::new(RefCell::default());
    let seen = taken.clone();
    let mut driver = Driver::open(size(px(300.), px(200.)), Preference::Auto, |window, cx| {
        let field = cx.new(|cx| TextField::new(Name::new("field"), "Name", Kind::Line, window, cx));
        window.focus(&field.focus_handle(cx), cx);
        Page { field, taken }
    });
    let here = point(px(150.), px(100.));
    for file in ["before", "after"] {
        driver.drag_files(vec![file.into()], here);
        driver.drop_files(here);
        assert_eq!(seen.take(), [PathBuf::from(file)]);
        // The mouse stays outside of the window.
        driver.press("a");
    }
}
