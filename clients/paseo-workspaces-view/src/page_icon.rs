//! The picture that a web page has of its own, for its tab.

use std::collections::HashMap;

use gpui::prelude::*;
use gpui::{AnyElement, App, Global, Pixels, Window, px};
use paseo_ui::content::{Picture, thumbnail};

const RADIUS: Pixels = px(3.);

/// By the names of the tabs. Whoever has the pages keeps it up to date.
#[derive(Default)]
pub struct PageIcons(HashMap<String, Picture>);

impl Global for PageIcons {}

impl PageIcons {
    /// `None` for the globe.
    pub fn show(&mut self, id: &str, picture: Option<Picture>) {
        match picture {
            Some(picture) => self.0.insert(id.into(), picture),
            None => self.0.remove(id),
        };
    }
}

/// `globe` stands for a page without one.
#[derive(IntoElement)]
pub(crate) struct PageIcon {
    id: String,
    size: Pixels,
    globe: AnyElement,
}

impl PageIcon {
    pub(crate) fn new(id: &str, size: Pixels, globe: AnyElement) -> Self {
        let id = id.into();
        Self { id, size, globe }
    }
}

impl RenderOnce for PageIcon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let icons = cx.try_global::<PageIcons>();
        match icons.and_then(|icons| icons.0.get(&self.id)) {
            Some(Picture::Ready(picture)) => {
                thumbnail(picture.clone(), self.size, RADIUS).into_any_element()
            }
            _ => self.globe,
        }
    }
}
