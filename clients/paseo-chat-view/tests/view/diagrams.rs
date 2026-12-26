//! Diagrams in what agents write. Something small stands in for what draws them.

use gpui::{App, Task};
use paseo_ui::diagrams::{Draws, Wanted, draw_with};

use super::*;

struct Artist;

impl Draws for Artist {
    fn draw(&self, _: Wanted, _: &App) -> Task<Option<String>> {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 460"><rect width="100%" height="100%" fill="#f00"/></svg>"##;
        Task::ready(Some(svg.into()))
    }
}

#[test]
fn a_row_makes_room_for_its_diagram() {
    let mut chat = Chat::open(DESKTOP, feed(vec![]));
    chat.driver.update(|_, cx| draw_with(Artist, cx));
    let mut rows = turns(1..5);
    rows.extend([
        prompt(10, 5, "Draw it"),
        reply(11, 5, "```mermaid\nflowchart TD\n  A --> B\n```"),
        prompt(12, 6, "Thanks"),
    ]);
    chat.show(feed(rows));
    chat.settle();
    let drawn = chat.place(&names::reply("row-11"));
    assert!(drawn.size.height > px(460.), "{drawn:?}");
    let next = chat.place(&names::prompt("row-12"));
    assert!(next.top() >= drawn.bottom(), "{next:?} is over {drawn:?}");
    assert!(next.bottom() < px(700.), "the chat stays at its end");
}
