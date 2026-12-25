//! The choice of a model alone, for a form. The form draws the button.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, SharedString, WeakEntity, Window};
use paseo_composer::models::Offer;
use paseo_ui::control::Control;
use paseo_ui::icon::Icon;
use paseo_ui::popover::{Opens, Popover, PopoverEvent};
use paseo_ui::sheet::Done;
use paseo_ui::shell::Shell;
use paseo_ui::theme::icon;

use super::button::Button;
use super::models::{ModelList, size_for};
use super::sheet::Sheet;
use super::{Asked, Hear};
use crate::names;
use crate::sizes::{Sizes, is_compact};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelPicked {
    Model {
        provider: String,
        model: String,
    },
    /// Look again whether this provider works.
    Retry(String),
}

/// [`Self::button`] draws it with a button like that of a chat. For another button, make it a child of
/// that one, which has to be `relative`. In a narrow window it is a sheet.
pub struct ModelPicker {
    offer: Offer,
    /// The daemon looks at a provider again.
    is_retrying: bool,
    list: Entity<Popover>,
    /// What is in it while it is open.
    content: WeakEntity<ModelList>,
    sheet: Option<WeakEntity<Sheet>>,
}

impl EventEmitter<ModelPicked> for ModelPicker {}

impl ModelPicker {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let own = cx.weak_entity();
        let make = move |window: &mut Window, cx: &mut Context<ModelList>| {
            let content = cx.weak_entity();
            let now = own.update(cx, |own, _| {
                own.content = content;
                (own.offer.clone(), own.is_retrying)
            });
            // It has the box that this is in.
            let (offer, is_retrying) = now.unwrap_or_default();
            ModelList::new(offer, is_retrying, Self::hears(own.clone()), window, cx)
        };
        let size = size_for(&Offer::default());
        let list = cx.new(|cx| Popover::new(names::MODEL_BOX, Opens::Below, size, make, cx));
        cx.subscribe(&list, |_, _, _: &PopoverEvent, cx| cx.notify())
            .detach();
        Self {
            offer: Offer::default(),
            is_retrying: false,
            list,
            content: WeakEntity::new_invalid(),
            sheet: None,
        }
    }

    fn hears(own: WeakEntity<Self>) -> Hear {
        Rc::new(move |asked, window, cx| {
            let _ = own.update(cx, |own, cx| own.hear(asked, window, cx));
        })
    }

    fn hear(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<Self>) {
        match asked {
            Asked::Pick { provider, model } => cx.emit(ModelPicked::Model { provider, model }),
            Asked::Retry(provider) => {
                self.is_retrying = true;
                cx.emit(ModelPicked::Retry(provider));
            }
            Asked::CloseList => self.list.update(cx, |list, cx| list.close(window, cx)),
            Asked::SheetLeft => {
                self.sheet = None;
                cx.notify();
            }
            // Without profiles and other controls, nothing asks for these.
            Asked::Choose(_) | Asked::Profile(_) => {}
        }
    }

    pub fn show(&mut self, offer: Offer, cx: &mut Context<Self>) {
        if self.offer != offer {
            self.offer = offer;
            self.changed(cx);
        }
    }

    /// The daemon has looked again.
    pub fn retried(&mut self, cx: &mut Context<Self>) {
        self.is_retrying = false;
        self.changed(cx);
    }

    fn changed(&self, cx: &mut Context<Self>) {
        let (offer, is_retrying) = (&self.offer, self.is_retrying);
        self.list
            .update(cx, |list, cx| list.set_size(size_for(offer), cx));
        // They are only there while they are open.
        let _ = self
            .content
            .update(cx, |list, cx| list.show(offer.clone(), is_retrying, cx));
        if let Some(sheet) = &self.sheet {
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.show_models(offer.clone(), is_retrying, cx);
            });
        }
        cx.notify();
    }

    pub fn is_open(&self, cx: &App) -> bool {
        self.sheet.is_some() || self.list.read(cx).is_open()
    }

    /// `text` names the model that is chosen now, or says that none is.
    pub fn button(
        own: &Entity<Self>,
        text: SharedString,
        is_disabled: bool,
        window: &Window,
        cx: &App,
    ) -> Control {
        let provider = &own.read(cx).offer.provider;
        let button = Button {
            name: names::MODEL,
            label: format!("Select model ({text})").into(),
            tooltip: None,
            icon: (!provider.is_empty()).then(|| Icon::of_provider(provider)),
            highlight: None,
            text: Some(text),
            more: None,
            has_arrow: true,
            is_open: own.read(cx).is_open(cx),
            opens: Some(own.clone().into_any_element()),
        };
        let sizes = Sizes {
            glyph: icon::MD,
            ..Sizes::now(window, cx)
        };
        let own = own.clone();
        button
            .draw(is_disabled, sizes, window, cx)
            .on_click(Box::new(move |_, window, cx| {
                own.update(cx, |own, cx| own.toggle(window, cx));
            }))
    }

    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sheet) = &self.sheet {
            // It tells when it leaves.
            let _ = sheet.update(cx, |_, cx| cx.emit(Done));
        } else if self.list.read(cx).is_open() || !is_compact(window) {
            // As it opens, it asks this for what to show.
            let list = self.list.clone();
            window.defer(cx, move |window, cx| {
                list.update(cx, |list, cx| list.toggle(window, cx));
            });
        } else {
            self.open_sheet(window, cx);
        }
        cx.notify();
    }

    fn open_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shell) = window.root::<Shell>().flatten() else {
            return;
        };
        let (own, offer, is_retrying) = (cx.entity(), self.offer.clone(), self.is_retrying);
        let hear = Self::hears(own.downgrade());
        let sheet = cx.new(|cx| Sheet::of_models(offer, is_retrying, &own, hear, window, cx));
        self.sheet = Some(sheet.downgrade());
        // The form may be in a sheet too.
        shell.update(cx, |shell, cx| {
            shell.open_sheet(names::MODEL_SHEET, sheet, window, cx);
        });
    }
}

impl Render for ModelPicker {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.list.clone()
    }
}
