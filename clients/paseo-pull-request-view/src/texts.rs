//! What people wrote, as text that can be selected.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Subscription, Window};
use paseo_content::markdown::prepare::Growth;
use paseo_content::markdown::prepare::{Destinations, Options};
use paseo_pull_request::Message;
use paseo_ui::content::{Choices, Density, Followed, Markdown, Picture, Place, Press, Selection};
use paseo_ui::layout::Viewport;

/// It comes from outside, so nothing in it leads to files.
const OPTIONS: Options<'static> = Options {
    workspace: None,
    commands: &[],
    sigils: &[],
    destinations: Destinations::Https,
    hides_svg: false,
};

/// Somebody pressed a link to here.
pub(crate) struct Pressed(pub(crate) String);

pub(crate) struct Texts {
    selection: Entity<Selection>,
    /// By the message that they are of.
    written: HashMap<String, Written>,
}

struct Written {
    view: Entity<Markdown>,
    place: Place,
    _heard: Subscription,
}

impl EventEmitter<Pressed> for Texts {}

impl Texts {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            selection: cx.new(Selection::new),
            written: HashMap::new(),
        }
    }

    pub(crate) const fn selection(&self) -> &Entity<Selection> {
        &self.selection
    }

    pub(crate) fn get(&self, message: &Message) -> Option<Entity<Markdown>> {
        Some(self.written.get(&message.id)?.view.clone())
    }

    /// Takes the messages that can be seen, from the first to the last.
    pub(crate) fn write<'a>(
        &mut self,
        messages: impl Iterator<Item = &'a Message>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let size = window.viewport_size();
        let density = Density {
            is_small: true,
            is_muted: false,
            is_narrow: Viewport::new(size.width.into(), size.height.into()).is_compact(),
        };
        let choices = Choices::of(cx);
        let mut before = std::mem::take(&mut self.written);
        for (at, message) in messages.enumerate() {
            let place = Place {
                message: at,
                part: 0,
            };
            // One that is somewhere else now would be selected in the wrong order.
            let written = before
                .remove(&message.id)
                .filter(|text| text.place == place);
            let written =
                written.unwrap_or_else(|| {
                    let view =
                        cx.new(|cx| {
                            Markdown::new(&message.body, OPTIONS, choices.clone(), density)
                                .selected_in(&self.selection, place, cx)
                        });
                    let heard = cx.subscribe(&view, |_, _, (link, _): &(Followed, Press), cx| {
                        cx.emit(Pressed(link.url.clone()));
                    });
                    Written {
                        view,
                        place,
                        _heard: heard,
                    }
                });
            written.view.update(cx, |view, cx| {
                view.set_look(choices.clone(), density, cx);
                view.set_source(&message.body, Growth::Complete, OPTIONS, cx);
                for source in view.missing_pictures() {
                    // There is no way yet to load something from the web.
                    view.set_picture(&source, Picture::Unavailable, cx);
                }
            });
            self.written.insert(message.id.clone(), written);
        }
    }
}
