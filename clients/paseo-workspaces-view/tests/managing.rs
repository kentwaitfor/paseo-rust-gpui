//! The sheet "Manage labels", used without a window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, px, size};
use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{Access, Catalog, End, LabelChange, LabelColor, LabelName};
use paseo_workspaces_view::{ManageLabels, ManageLabelsEvent, names};

const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const ONLINE: Access = Access::Online { has_failed: false };

struct Try {
    driver: Driver,
    shell: Entity<Shell>,
    sheet: Entity<ManageLabels>,
    asked: Rc<RefCell<Vec<ManageLabelsEvent>>>,
}

fn label(name: &str) -> LabelName {
    LabelName::new(name).unwrap()
}

impl Try {
    /// A daemon with the labels "Urgent" and "bug".
    fn open(window: Size<Pixels>) -> Self {
        let mut shell = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let asked = Rc::new(RefCell::new(vec![]));
        let heard = asked.clone();
        let sheet = driver.update(|window, cx| {
            let sheet = cx.new(|cx| ManageLabels::new(window, cx));
            cx.subscribe(&sheet, move |_, event: &ManageLabelsEvent, _| {
                heard.borrow_mut().push(event.clone());
            })
            .detach();
            sheet
        });
        let mut this = Self {
            driver,
            shell: shell.expect("it was made"),
            sheet,
            asked,
        };
        this.tell(&["Urgent", "bug"], ONLINE);
        this.show();
        this
    }

    fn show(&mut self) {
        let (shell, sheet) = (self.shell.clone(), self.sheet.clone());
        self.driver.update(|window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_sheet(names::MANAGER, sheet, window, cx);
            });
        });
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn update(
        &mut self,
        act: impl FnOnce(&mut ManageLabels, &mut Window, &mut Context<ManageLabels>),
    ) {
        let sheet = self.sheet.clone();
        self.driver
            .update(|window, cx| sheet.update(cx, |sheet, cx| act(sheet, window, cx)));
        self.settle();
    }

    fn tell(&mut self, all: &[&str], access: Access) {
        let label = |name: &&str| WorkspaceLabelDefinition {
            name: (*name).into(),
            color: WorkspaceLabelColor::Red,
        };
        let all: Vec<_> = all.iter().map(label).collect();
        self.update(|sheet, _, cx| sheet.follow(Catalog::new(&all, access), cx));
    }

    fn click(&mut self, name: &Name) {
        self.driver.hover(name);
        self.settle();
        self.driver.click(name);
        self.settle();
    }

    fn edit(&mut self, name: &str) {
        self.click(&names::edit_label(&label(name)));
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn lists(&mut self, name: &str) -> bool {
        self.sees(&names::managed_label(&label(name)))
    }

    fn end(&mut self, end: End) {
        self.update(|sheet, window, cx| sheet.settle(end, window, cx));
    }
}

#[test]
fn a_label_gets_another_name_and_color() {
    for window in [DESKTOP, PHONE] {
        let mut own = Try::open(window);
        own.edit("Urgent");
        assert!(!own.lists("Urgent") && own.sees(&shell::SHEET_BACK));
        own.click(&names::MANAGER_SAVE);
        assert_eq!(own.asked.take(), [], "nothing is different");

        own.driver.click(&names::MANAGER_NAME);
        own.driver.type_text("Not so ");
        own.click(&names::label_swatch(LabelColor::Teal));
        own.click(&names::MANAGER_SAVE);
        let wanted = |name: &LabelName| name.as_str().contains("Not so");
        let [ManageLabelsEvent::Save(change)] = &own.asked.take()[..] else {
            panic!("it did not save");
        };
        assert_eq!(change.label, label("Urgent"));
        assert!(change.new_name.as_ref().is_some_and(wanted), "{change:?}");
        assert_eq!(change.new_color, Some(LabelColor::Teal));

        // Nothing else happens until the daemon answers.
        own.click(&names::MANAGER_DELETE);
        own.click(&shell::SHEET_BACK);
        assert_eq!(own.asked.take(), []);
        assert!(own.sees(&names::MANAGER_SAVE));
        own.end(End::Failed("There is one already".into()));
        let problem = own.driver.heard(&names::MANAGER_PROBLEM).unwrap();
        assert_eq!(problem.label.as_deref(), Some("There is one already"));
        own.click(&names::MANAGER_SAVE);
        own.end(End::Done);
        assert!(own.lists("Urgent") && !own.sees(&shell::SHEET_BACK));
    }
}

#[test]
fn return_saves_and_escape_closes() {
    let mut own = Try::open(DESKTOP);
    own.edit("bug");
    own.driver.click(&names::MANAGER_NAME);
    own.driver.press("backspace");
    own.driver.press("enter");
    own.settle();
    let change = LabelChange {
        label: label("bug"),
        new_name: Some(label("bu")),
        new_color: None,
    };
    assert_eq!(own.asked.take(), [ManageLabelsEvent::Save(change)]);
    own.end(End::Done);

    own.edit("bug");
    own.driver.press("escape");
    own.settle();
    assert!(!own.sees(&names::MANAGER));
    own.show();
    assert!(own.lists("bug"), "it begins with the list again");
}

#[test]
fn a_search_shows_only_the_labels_that_fit() {
    let mut own = Try::open(DESKTOP);
    own.driver.click(&names::MANAGER_SEARCH);
    own.driver.type_text("UR");
    own.settle();
    assert!(own.lists("Urgent") && !own.lists("bug"));

    // A fault of the original: the field is empty after the page of a label, and the list is not whole.
    own.edit("Urgent");
    own.click(&shell::SHEET_BACK);
    assert!(own.lists("Urgent") && !own.lists("bug"));
    own.driver.click(&names::MANAGER_SEARCH);
    own.driver.type_text("b");
    own.settle();
    assert!(own.lists("bug") && !own.lists("Urgent"));

    own.click(&shell::SHEET_CLOSE);
    own.show();
    assert!(own.lists("bug") && own.lists("Urgent"));
}

#[test]
fn nothing_can_be_changed_while_the_daemon_is_away() {
    let mut own = Try::open(PHONE);
    own.edit("bug");
    own.click(&names::label_swatch(LabelColor::Teal));
    own.tell(&["Urgent", "bug"], Access::Offline);
    own.click(&names::MANAGER_SAVE);
    own.click(&names::MANAGER_DELETE);
    assert_eq!(own.asked.take(), []);
    own.click(&shell::SHEET_BACK);
    own.edit("bug");
    assert!(own.lists("bug"));

    // Somebody else deleted the label meanwhile.
    own.tell(&["Urgent", "bug"], ONLINE);
    own.edit("bug");
    own.tell(&["Urgent"], ONLINE);
    assert!(own.lists("Urgent") && !own.lists("bug"));
}
