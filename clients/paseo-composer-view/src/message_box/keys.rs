//! The shortcuts of the app that are for the box.

use gpui::{App, Context, Window};
use paseo_client::directory::Choice;
use paseo_composer::controls::Controls;
use paseo_shortcuts::{Action, Digit};
use paseo_ui::shortcuts::Answers;

use super::{BoxEvent, MessageBox};

impl Answers for MessageBox {
    fn can_run(&self, action: Action, _: &Window, cx: &App) -> bool {
        match action {
            // The button that it opens above is not there in the large box.
            // Nor in a box for a terminal.
            Action::ToggleModels if self.launching().is_none() => {
                let row = self.row.read(cx);
                let is_open = row.has_open_models(cx);
                let can_open = row.is_folded() || !self.is_large && row.list_of_models().is_some();
                is_open || self.is_focused && can_open
            }
            Action::NextMode | Action::NextEffort => {
                self.is_focused && self.next_choice(action).is_some()
            }
            _ => false,
        }
    }

    fn run(
        &mut self,
        action: Action,
        _: Option<Digit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if action == Action::ToggleModels {
            // The list looks at the row while it opens.
            let models = self.row.read(cx).models_outside_sheet();
            match models {
                Some(models) => models.update(cx, |models, cx| models.toggle(window, cx)),
                None => self.row.update(cx, |row, cx| row.toggle_sheet(window, cx)),
            }
            return true;
        }
        let Some(choice) = self.next_choice(action) else {
            return false;
        };
        cx.emit(BoxEvent::Choose(choice));
        true
    }
}

impl MessageBox {
    fn next_choice(&self, action: Action) -> Option<Choice> {
        let controls = self.feed.controls.as_ref();
        let controls = controls.filter(|_| self.feed.is_open())?;
        match action {
            Action::NextMode => Controls::next_mode(controls),
            Action::NextEffort => Controls::next_level(controls),
            _ => None,
        }
    }
}
