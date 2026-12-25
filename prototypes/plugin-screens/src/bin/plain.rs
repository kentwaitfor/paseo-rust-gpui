//! A window with what the port has anyway: text, a field, a list, an icon. How much larger the prototype is than this is what
//! plugins cost.

use gpui::prelude::*;
use gpui::{Context, Entity, ListAlignment, ListState, Window, WindowOptions, div, list, px, svg};
use paseo_ui::device::Device;
use paseo_ui::names::Name;
use paseo_ui::shell;
use paseo_ui::text_field::{Kind, TextField};
use paseo_ui::theme::Preference;

struct Plain {
    field: Entity<TextField>,
    list: ListState,
}

impl Render for Plain {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = |at: usize, _: &mut Window, _: &mut gpui::App| {
            div().p_2().child(format!("Row {at}")).into_any_element()
        };
        let icon = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 2 2"><path d="M0 0h2v2z"/></svg>"#;
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(svg().data(icon.as_bytes()).size(px(16.)))
            .child(self.field.clone())
            .child(list(self.list.clone(), row).flex_1())
    }
}

fn main() {
    let _: serde_json::Value = serde_json::from_str("[1]").expect("JSON");
    gpui_platform::application().run(move |cx| {
        shell::init(Preference::Auto, Device::forgetful(), cx);
        cx.open_window(WindowOptions::default(), |window, cx| {
            let name = Name::of("field", 0);
            let field = cx.new(|cx| TextField::new(name, "Field", Kind::Line, window, cx));
            let list = ListState::new(100, ListAlignment::Top, px(100.));
            cx.new(|_| Plain { field, list })
        })
        .detach_and_log_err(cx);
    });
}
