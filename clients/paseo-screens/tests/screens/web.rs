//! Files of the web.

use std::sync::Arc;

use paseo_client::chat::{Content, Reply};
use paseo_client::directory::Turn;
use paseo_screens::{Fetched, Web};

use super::rewind::show_row;
use super::{App, Asked, PICTURE};

impl Web for Asked {
    fn load(&self, address: &str) -> Fetched {
        self.note(format!("load {address}"));
        Box::pin(async { Some(Arc::from(PICTURE)) })
    }
}

#[test]
fn a_picture_of_the_web_is_loaded_once_it_is_to_see() {
    let mut app = App::open_chat(Turn::default());
    let text = "![A sun](https://example.com/sun.svg)";
    let reply = Reply {
        text: text.into(),
        message_id: None,
    };
    show_row(&mut app, Content::Reply(reply));
    assert_eq!(app.asked.take(), ["load https://example.com/sun.svg"]);
}
