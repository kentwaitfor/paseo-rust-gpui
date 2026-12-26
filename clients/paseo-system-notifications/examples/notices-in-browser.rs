//! What `clients/compare/notices-in-browser.mjs` runs in real browsers. Cargo has no tests there.

#[cfg(not(target_family = "wasm"))]
fn main() {
    println!("This is for browsers, see clients/compare/notices-in-browser.mjs");
}

#[cfg(target_family = "wasm")]
fn main() {}

#[cfg(target_family = "wasm")]
mod page {
    use std::cell::RefCell;
    use std::rc::Rc;

    use paseo_notifications::{Board, Destination, Notice, Place, System};
    use paseo_system_notifications::{Browser, Event};
    use wasm_bindgen::prelude::*;

    /// The app, as far as it is about notices.
    #[wasm_bindgen]
    pub struct App {
        board: Board<Browser>,
        events: Rc<RefCell<Vec<Event>>>,
    }

    #[wasm_bindgen]
    impl App {
        #[wasm_bindgen(constructor)]
        pub fn new() -> Self {
            let events = Rc::new(RefCell::new(Vec::new()));
            let told = events.clone();
            let system = Browser::new(Some("/picture.png".into()), move |event| {
                told.borrow_mut().push(event);
            });
            let mut board = Board::new(system, Place::Browser);
            let _ = board.can_open();
            Self { board, events }
        }

        pub fn permission(&self) -> String {
            format!("{:?}", self.board.system().permission())
        }

        pub fn tell(&mut self, title: String) -> String {
            let opens = Destination::Host { host: "h".into() };
            let body = "body".into();
            let sent = self.board.tell(Notice {
                title,
                body,
                opens: Some(opens),
            });
            format!("{sent:?}")
        }

        /// Hands the board what happened, and says it.
        pub fn go_on(&mut self) -> String {
            let events = self.events.take();
            let mut said = Vec::new();
            for event in events {
                let opened = match &event {
                    Event::Answered(is_granted) => {
                        self.board.answered(*is_granted);
                        None
                    }
                    Event::Clicked(id) => self.board.clicked(*id),
                    Event::Closed(id) | Event::Failed(id, _) => {
                        self.board.closed(*id);
                        None
                    }
                };
                let opened = opened.map(|opened| format!(" opens {opened:?}"));
                said.push(format!("{event:?}{}", opened.unwrap_or_default()));
            }
            said.join(", ")
        }
    }
}
