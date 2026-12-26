//! Something with a title, content and buttons: a dialog in the middle of a wide window, and a sheet
//! from the bottom of a phone.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Empty, Entity, EventEmitter, FocusHandle, Focusable,
    KeyBinding, KeyDownEvent, Keystroke, Pixels, Role, ScrollHandle, SharedString, Stateful,
    Subscription, Window, actions, canvas, div, px, relative,
};

use super::header::{Heading, close_button, heading, search_row};
use super::{Gone, Leave, Panel, Stops, panel};
use crate::control::{Control, Press};
use crate::curve::{ease, ease_out};
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{self, Name, Named};
use crate::overlay::Covered;
use crate::overlay::Overlay;
use crate::pointer::sizing;
use crate::popup::{focus_beside, is_compact};
use crate::scrolled::scrolled;
use crate::shell::{FocusNext, FocusPrevious};
use crate::system_view::{covers, shades};
use crate::text_field::TextField;
use crate::theme::{ActiveTheme, radius};

actions!(sheet, [CloseSheet]);

const CONTEXT: &str = "Sheet";
const FADE: Duration = Duration::from_millis(160);
const HEIGHT: f32 = 0.85;
const HEIGHT_WITH_PAGES: f32 = 0.8;

pub(crate) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseSheet, Some(CONTEXT))]);
}

/// What is in a sheet. It emits [`Done`] when it needs the sheet no longer.
pub trait Filling: EventEmitter<Done> + Sized + 'static {
    /// How much of a phone the sheet covers at first, and at most.
    const COVERS: [f32; 2] = [0.65, 0.9];
    /// The most of a wide window that the dialog takes.
    const WIDTH: Pixels = px(520.);
    /// How high the dialog is if that does not depend on what is in it. Then the body fills it, and
    /// scrolls by itself.
    const HEIGHT: Option<Pixels> = None;
    /// Whether it has pages. They take turns in the sheet and scroll by themselves, with the room
    /// around them that they want. The dialog is always as high as it can be then.
    const HAS_PAGES: bool = false;
    /// Whether the dialog shows neither title nor footer. The body draws all up to the edges and
    /// scrolls by itself, and the button that closes the dialog is over its corner. It needs a
    /// [`Self::HEIGHT`]. A phone has all parts, and there the title comes with Paseo's logo.
    const IS_BARE: bool = false;
    /// Whether it stays, behind another sheet that opens. Otherwise the other one takes its place.
    const STAYS_BEHIND: bool = false;
    /// Whether it belongs to a workspace. It goes when something like the settings fills the window,
    /// and is not there afterwards.
    const GOES_WITH_PAGE: bool = false;
    /// Whether the field to search in has the keyboard from the start.
    const STARTS_IN_SEARCH: bool = false;
    /// Whether the body scrolls by itself, inside the usual room around it. The dialog is as high as
    /// the body wants, until the window has no more.
    const SCROLLS_INSIDE: bool = false;
    /// Whether a button in its corner closes it. Without one, it looks like a page of the sheet
    /// behind it, and should have a way [back](Self::has_back).
    const HAS_CLOSE: bool = true;

    fn title(&self) -> SharedString;

    /// Before the title.
    fn icon(&self) -> Option<Icon> {
        None
    }

    /// What stands below the title.
    fn subtitle(&self, _: Sizing, _: &Window, _: &Context<Self>) -> Option<AnyElement> {
        None
    }

    /// The buttons beside the one that closes the sheet.
    fn header_actions(&mut self, _: Sizing, _: &mut Window, _: &mut Context<Self>) -> Vec<Control> {
        Vec::new()
    }

    /// A field to search in, below the title.
    fn search(&self) -> Option<Entity<TextField>> {
        None
    }

    /// The field that has the keyboard from the start, also on a phone.
    fn first_field(&self) -> Option<Entity<TextField>> {
        self.search().filter(|_| Self::STARTS_IN_SEARCH)
    }

    /// Whether what had the keyboard is gone, which this says once. In a dialog, its first button
    /// gets it then.
    fn lost_keyboard(&mut self) -> bool {
        false
    }

    /// Whether the dialog is as high as it can be now, and the body fills it and scrolls by itself.
    /// A sheet on a phone still scrolls all of it.
    fn is_long(&self) -> bool {
        false
    }

    /// What scrolls between the title and the footer.
    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement;

    /// Whether there is something at the bottom, below a line.
    fn has_footer(&self) -> bool {
        true
    }

    /// The row of buttons at the bottom.
    fn footer(&mut self, _: Sizing, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }

    /// Whether the user may close it now.
    fn may_close(&self) -> bool {
        true
    }

    /// The user wants to close it. False if it stays, such as until a question about it is
    /// answered.
    fn close(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.may_close()
    }

    /// What scrolls the page that is to see.
    fn scroll(&self) -> Option<ScrollHandle> {
        None
    }

    /// Where something on the page scrolls that has nothing to do with the sheet. A finger there
    /// does not move the sheet.
    fn apart(&self) -> Option<Bounds<Pixels>> {
        None
    }

    /// Whether there is a page to go back to.
    fn has_back(&self) -> bool {
        false
    }

    /// What the button says that goes back.
    fn back_label(&self) -> &'static str {
        "Back"
    }

    fn go_back(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    /// Escape was pressed. False if the sheet should close.
    fn escape(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// Hears the keys that nothing in the sheet took. True if this one was for it.
    fn hear_key(&mut self, _: &Keystroke, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// The sheet begins to leave.
    fn left(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}

/// The filling needs its sheet no longer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done;

/// How a sheet looks. A window can change from one to the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Dialog,
    Sheet,
}

pub(crate) struct Form<F> {
    name: Name,
    filling: Entity<F>,
    /// Until it begins to leave.
    overlay: Option<Overlay>,
    /// Since it came, or since it began to leave.
    age: Duration,
    looked_at: Duration,
    /// The time since it came.
    clock: Box<dyn Fn(&App) -> Duration>,
    /// What it is in on a phone.
    panel: Entity<Panel>,
    scroll: ScrollHandle,
    is_new: bool,
    focus: FocusHandle,
    focus_before: Option<FocusHandle>,
    _filling: [Subscription; 2],
    _panel: [Subscription; 2],
}

impl<F: Filling> EventEmitter<Gone> for Form<F> {}

impl<F: Filling> Form<F> {
    pub(crate) fn new(
        name: Name,
        filling: Entity<F>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if F::GOES_WITH_PAGE {
            let go = cx.observe_global_in::<Covered>(window, |sheet, window, cx| {
                // What had the keyboard before is covered as well.
                sheet.focus_before = None;
                sheet.leave(window, cx);
            });
            go.detach();
        }
        let opened = cx.background_executor().now();
        let focus_before = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        if let Some(field) = filling.read(cx).first_field() {
            window.focus(&field.focus_handle(cx), cx);
        }
        let [low, high] = F::COVERS;
        let panel = cx.new(|cx| Panel::new(Stops::Two(low, high), cx).comes_back());
        Self {
            _panel: [
                cx.observe(&panel, |_, _, cx| cx.notify()),
                cx.subscribe(&panel, |sheet, _, _: &Gone, cx| {
                    if sheet.is_leaving() {
                        cx.emit(Gone);
                    }
                }),
            ],
            panel,
            name,
            overlay: Some(Overlay::new(cx)),
            age: Duration::ZERO,
            looked_at: Duration::ZERO,
            clock: Box::new(move |cx| cx.background_executor().now() - opened),
            scroll: ScrollHandle::new(),
            is_new: true,
            focus,
            focus_before,
            _filling: [
                cx.observe(&filling, |_, _, cx| cx.notify()),
                cx.subscribe_in(&filling, window, |sheet, _, Done, window, cx| {
                    sheet.leave(window, cx);
                }),
            ],
            filling,
        }
    }

    const fn is_leaving(&self) -> bool {
        self.overlay.is_none()
    }

    pub(crate) const fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// The user wants to be done with it. False if it stays.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let filling = self.filling.clone();
        let may_close = filling.update(cx, |filling, cx| filling.close(window, cx));
        if may_close {
            self.leave(window, cx);
        }
        may_close
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.overlay.take().is_none() {
            return;
        }
        // One that turns around while it still comes is not fully there.
        self.age = FADE.saturating_sub(self.age);
        self.looked_at = (self.clock)(cx);
        self.panel.update(cx, Panel::close);
        if let Some(before) = self.focus_before.take() {
            window.focus(&before, cx);
        }
        self.filling
            .update(cx, |filling, cx| filling.left(window, cx));
        cx.notify();
    }

    fn move_on(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Shape {
        let now = (self.clock)(cx);
        let time = now.saturating_sub(self.looked_at);
        self.looked_at = now;
        self.age = (self.age + time).min(FADE);
        let is_shown = self.panel.read(cx).is_shown();
        let filling = self.filling.read(cx);
        let scroll = filling.scroll().unwrap_or_else(|| self.scroll.clone());
        let apart = filling.apart();
        if is_compact(window) {
            if !is_shown && self.is_leaving() {
                cx.emit(Gone);
            } else if is_shown {
                self.panel
                    .update(cx, |panel, _| panel.hold_by(scroll, apart));
            } else {
                self.panel.update(cx, |panel, cx| panel.open(scroll, cx));
            }
            return Shape::Sheet;
        }
        if is_shown {
            self.panel.update(cx, Panel::hide);
        }
        if self.age < FADE {
            window.request_animation_frame();
        } else if self.is_leaving() {
            cx.emit(Gone);
        }
        Shape::Dialog
    }

    /// The places of the tab key are known once this has been drawn.
    fn after_first_picture(cx: &Context<Self>) -> impl IntoElement {
        let sheet = cx.entity();
        canvas(
            |_, _, _| (),
            move |_: Bounds<Pixels>, (), window, cx| {
                window.defer(cx, move |window, cx| {
                    sheet.update(cx, |sheet, cx| sheet.focus_first(window, cx));
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn follow_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .filling
            .update(cx, |filling, _| filling.lost_keyboard())
        {
            window.focus(&self.focus, cx);
            self.is_new = true;
        }
    }

    /// A dialog puts the keyboard on its first button. On a phone it stays where it was.
    fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.is_new) && !is_compact(window) && self.focus.is_focused(window)
        {
            focus_beside(&self.focus, false, window, cx);
        }
    }

    fn press_close(cx: &Context<Self>) -> Press {
        Box::new(cx.listener(|sheet, _, window, cx| {
            sheet.close(window, cx);
        }))
    }

    /// The title, the content and the footer.
    fn parts(
        &self,
        card: Stateful<Div>,
        shape: Shape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let sizing = sizing(window, cx);
        let filling = self.filling.read(cx);
        let is_bare = shape == Shape::Dialog && F::IS_BARE;
        let has_footer = filling.has_footer() && !is_bare;
        let back = filling.has_back().then(|| {
            let own = self.filling.clone();
            let go = move |_: &_, window: &mut Window, cx: &mut App| {
                own.update(cx, |filling, cx| filling.go_back(window, cx));
            };
            (filling.back_label(), Box::new(go) as Press)
        });
        let is_filled = F::HEIGHT.is_some() || shape == Shape::Dialog && filling.is_long();
        let (title, search, icon) = (filling.title(), filling.search(), filling.icon());
        let close = (names::SHEET_CLOSE, Self::press_close(cx));
        let (header, close) = if is_bare {
            let close = close_button(close, sizing, cx.theme());
            (None, Some(div().absolute().top_4().right_4().child(close)))
        } else {
            let (subtitle, actions) = self.filling.update(cx, |filling, cx| {
                let subtitle = filling.subtitle(sizing, window, cx);
                let actions = filling.header_actions(sizing, window, cx);
                let actions = actions.into_iter().map(IntoElement::into_any_element);
                (subtitle, actions.collect())
            });
            let words = Heading {
                icon: icon.map(|icon| (icon, cx.theme().colors.foreground)),
                has_logo: F::IS_BARE,
                mark: None,
                title,
                subtitle,
                actions,
            };
            let close = F::HAS_CLOSE.then_some(close);
            let header = heading(words, back, close, sizing, window, cx)
                .children(search.map(|field| search_row(field, window, cx)));
            (Some(header), None)
        };
        let (body, footer) = self.filling.update(cx, |filling, cx| {
            let body = filling.body(sizing, window, cx).into_any_element();
            let footer = has_footer.then(|| filling.footer(sizing, window, cx).into_any_element());
            (body, footer)
        });
        let theme = cx.theme();
        let fills = F::HAS_PAGES || F::IS_BARE;
        let content = div()
            .id("sheet-body")
            .flex_grow(if shape == Shape::Sheet || is_filled || fills {
                1.
            } else {
                0.
            })
            .flex_shrink(1.)
            .min_h_0();
        let content = if fills {
            // Nothing of its height depends on what is in it.
            content.flex_basis(px(0.)).flex().flex_col().child(body)
        } else if F::SCROLLS_INSIDE {
            let content = match shape {
                Shape::Sheet => content.flex_basis(px(0.)),
                Shape::Dialog => content,
            };
            content.flex().flex_col().p_6().child(body)
        } else if is_filled {
            let room = div().p_6().flex().flex_col().gap_4().child(body);
            content
                .flex_basis(px(0.))
                .flex()
                .flex_col()
                .child(room.flex_1().min_h_0())
        } else {
            content
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .child(scrolled(
                    &self.scroll,
                    div().p_6().flex().flex_col().gap_4().child(body),
                ))
        };
        card.flex()
            .flex_col()
            .overflow_hidden()
            .bg(theme.colors.surface0)
            .children(header)
            .child(content)
            .children(footer.map(|footer| {
                div()
                    .flex_none()
                    .map(|room| match F::HAS_PAGES {
                        true => room.px_4(),
                        false => room.px_6(),
                    })
                    .py_3()
                    .border_t_1()
                    .border_color(theme.colors.border)
                    .child(footer)
            }))
            .children(close)
    }

    fn backdrop(&self) -> Name {
        Name::of(self.name.as_str(), "backdrop")
    }

    fn card(&self) -> Name {
        Name::of(self.name.as_str(), "card")
    }

    fn dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let part = self.age.as_secs_f32() / FADE.as_secs_f32();
        let opacity = if self.is_leaving() {
            1. - ease(part)
        } else {
            ease_out(part)
        };
        let card = div()
            .named(self.card())
            .w_full()
            .max_w(F::WIDTH)
            .map(|card| match F::HAS_PAGES {
                true => card.h(relative(HEIGHT_WITH_PAGES)),
                false => card.max_h(relative(HEIGHT)),
            })
            .when_some(F::HEIGHT, Styled::h)
            .when(self.filling.read(cx).is_long(), |card| {
                card.h(relative(HEIGHT))
            })
            .flex_shrink(1.)
            .min_h_0()
            .occlude()
            .rounded(radius::XL)
            .border_1()
            .border_color(cx.theme().colors.border_accent)
            .child(covers(radius::XL));
        let card = self.parts(card, Shape::Dialog, window, cx);
        div()
            .size_full()
            .opacity(opacity)
            .child(
                div()
                    .named(self.backdrop())
                    .absolute()
                    .size_full()
                    .bg(gpui::black().opacity(0.55))
                    .child(shades(0.55 * opacity))
                    .on_click(Self::press_close(cx)),
            )
            .child(
                div()
                    .absolute()
                    .size_full()
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(card),
            )
            .into_any_element()
    }

    fn sheet(&self, cx: &Context<Self>) -> AnyElement {
        let (own, leaving) = (cx.entity(), cx.entity());
        let leave: Leave =
            Rc::new(move |window, cx| leaving.update(cx, |sheet, cx| sheet.close(window, cx)));
        let make = move |window: &mut Window, cx: &mut App| {
            let insets = window.insets();
            // The panel leaves room for the keyboard.
            let below = (insets.safe_area.bottom - insets.ime.bottom).max(px(0.));
            let whole = div().id("sheet-parts").size_full().pb(below);
            own.update(cx, |sheet, cx| {
                let parts = sheet.parts(whole, Shape::Sheet, window, cx);
                parts.into_any_element()
            })
        };
        panel(self.panel.clone(), self.card(), leave, make)
            .in_place(self.backdrop())
            .into_any_element()
    }
}

impl<F: Filling> Render for Form<F> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_keyboard(window, cx);
        let shape = self.move_on(window, cx);
        let content = match shape {
            Shape::Sheet => self.sheet(cx),
            Shape::Dialog => self.dialog(window, cx),
        };
        div()
            .named(self.name.clone())
            .role(Role::Dialog)
            .aria_label(self.filling.read(cx).title())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_action(cx.listener(|sheet, _: &CloseSheet, window, cx| {
                let filling = sheet.filling.clone();
                if !filling.update(cx, |filling, cx| filling.escape(window, cx)) {
                    sheet.close(window, cx);
                }
            }))
            .on_key_down(cx.listener(|sheet, event: &KeyDownEvent, window, cx| {
                let filling = sheet.filling.clone();
                if filling.update(cx, |filling, cx| {
                    filling.hear_key(&event.keystroke, window, cx)
                }) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|sheet, _: &FocusNext, window, cx| {
                focus_beside(&sheet.focus, false, window, cx);
            }))
            .on_action(cx.listener(|sheet, _: &FocusPrevious, window, cx| {
                focus_beside(&sheet.focus, true, window, cx);
            }))
            .children(self.is_new.then(|| Self::after_first_picture(cx)))
            .child(content)
    }
}
