//! Choosing an element of the page, saying something about it, and the numbers at those that were chosen.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gpui::prelude::*;
use gpui::{
    AnyElement, BoxShadow, Context, Entity, Focusable, FontWeight, Role, Subscription, Task,
    Window, div, point, px,
};
use paseo_browser::{CANCEL, Chosen, Marks, PICK, Purpose, Selection, UNMARK};
use paseo_shortcuts::Press;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::form;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::TextField;
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::toast::{self, Toast};

use crate::names;
use crate::pane::BrowserPane;

/// How long the person can take.
const LONGEST: Duration = Duration::from_secs(30);

const LOADING: &str = "Wait for the page to finish loading";
const FAILED: &str = "Couldn't start element selector";
const TELL: &str = "Message to the agent about this element…";

/// A file with a picture, as PNG.
type Png = Arc<[u8]>;

/// What the person did with an element of the page.
pub enum Picked {
    /// The agent gets it with the next message. The comment can be empty.
    Commented {
        selection: Box<Selection>,
        comment: String,
        picture: Option<Png>,
    },
    /// It goes to the clipboard.
    Copied {
        selection: Box<Selection>,
        picture: Option<Png>,
    },
}

/// The person chooses now.
pub(crate) struct Picking {
    purpose: Purpose,
    _waits: [Task<()>; 2],
}

/// Where the person says something about the element.
pub(crate) struct Card {
    selection: Box<Selection>,
    comment: Entity<TextField>,
    /// It may come after the person is done, and is left out then.
    picture: Option<Png>,
    _comes: Task<()>,
    _focus: [Subscription; 2],
}

impl BrowserPane {
    /// What the person chooses an element for, if they do.
    pub(crate) fn picks_for(&self) -> Option<Purpose> {
        self.picking.as_ref().map(|picking| picking.purpose)
    }

    /// Either of the two buttons ends what the other one began.
    pub(crate) fn toggle_picking(
        &mut self,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picking.is_some() {
            self.stop_picking(cx);
        } else {
            self.pick(purpose, window, cx);
        }
    }

    pub(crate) fn stop_picking(&mut self, cx: &mut Context<Self>) {
        if self.picking.take().is_some() {
            self.run(CANCEL, cx);
            cx.notify();
        }
    }

    fn run(&self, script: &str, cx: &mut Context<Self>) {
        self.tabs
            .update(cx, |tabs, _| drop(tabs.run(&self.id, script.into())));
    }

    fn pick(&mut self, purpose: Purpose, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = self.tabs.read(cx);
        if !tabs.is_shown(&self.id) {
            toast::show(Toast::error(FAILED), cx);
            return;
        }
        if tabs.get(&self.id).is_some_and(|browser| browser.is_loading) {
            toast::show(Toast::error(LOADING), cx);
            return;
        }
        self.card = None;
        let answer = self
            .tabs
            .update(cx, |tabs, _| tabs.run(&self.id, PICK.into()));
        let answered = cx.spawn_in(window, async move |pane, cx| {
            let chosen = answer.recv().await.map_or(Chosen::Nothing, Chosen::told);
            // The tab may be gone.
            let _ = pane.update_in(cx, |pane, window, cx| pane.chose(chosen, window, cx));
        });
        let too_long = cx.spawn(async move |pane, cx| {
            cx.background_executor().timer(LONGEST).await;
            let _ = pane.update(cx, |pane, cx| {
                pane.stop_picking(cx);
                toast::show(Toast::error(FAILED), cx);
            });
        });
        self.picking = Some(Picking {
            purpose,
            _waits: [answered, too_long],
        });
        cx.notify();
    }

    fn chose(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Picking { purpose, .. }) = self.picking.take() else {
            return;
        };
        cx.notify();
        let selection = match chosen {
            Chosen::Element(selection) => selection,
            Chosen::Nothing => return,
            Chosen::Loading => {
                toast::show(Toast::error(LOADING), cx);
                return;
            }
            Chosen::Failed => {
                toast::show(Toast::error(FAILED), cx);
                return;
            }
        };
        let picture = self
            .tabs
            .update(cx, |tabs, _| tabs.capture(&self.id, &selection));
        let picture = async move {
            let png = picture.recv().await.ok().flatten()?;
            BASE64_STANDARD.decode(png).ok().map(Png::from)
        };
        match purpose {
            Purpose::Comment => self.ask_comment(selection, picture, window, cx),
            Purpose::Copy => cx
                .spawn(async move |pane, cx| {
                    let picture = picture.await;
                    let _ = pane.update(cx, |_, cx| {
                        cx.emit(Picked::Copied { selection, picture });
                    });
                })
                .detach(),
        }
    }

    fn ask_comment(
        &mut self,
        selection: Box<Selection>,
        picture: impl Future<Output = Option<Png>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lines = form::lines_of(3, cx);
        let comment = cx.new(|cx| {
            let mut field = TextField::new(names::COMMENT, TELL, lines, window, cx);
            field.set_placeholder(TELL, cx);
            field
        });
        let focus = comment.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        self.card = Some(Card {
            selection,
            comment,
            picture: None,
            _comes: cx.spawn(async move |pane, cx| {
                let picture = picture.await;
                let _ = pane.update(cx, |pane, _| {
                    if let Some(card) = &mut pane.card {
                        card.picture = picture;
                    }
                });
            }),
            _focus: [
                cx.on_focus(&focus, window, |_, _, cx| cx.notify()),
                cx.on_blur(&focus, window, |_, _, cx| cx.notify()),
            ],
        });
    }

    fn attach(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.card.take() else { return };
        cx.emit(Picked::Commented {
            selection: card.selection,
            comment: card.comment.read(cx).text().to_owned(),
            picture: card.picture,
        });
        cx.notify();
    }

    fn leave_card(&mut self, cx: &mut Context<Self>) {
        self.card = None;
        cx.notify();
    }

    /// While there is a card, these keys are for it, wherever the keyboard is.
    pub(crate) fn hear_for_card(&mut self, press: &Press, cx: &mut Context<Self>) -> bool {
        match press.key.as_str() {
            _ if self.card.is_none() => return false,
            "Escape" => self.leave_card(cx),
            "Enter" if press.ctrl || press.meta => self.attach(cx),
            _ => return false,
        }
        true
    }

    /// The elements of all pages that wait for the agent. The page shows a number at each of its own.
    pub fn set_marks(&mut self, marks: Marks, cx: &mut Context<Self>) {
        if self.marks != marks {
            self.marks = marks;
            self.show_marks(cx);
        }
    }

    /// Draws them if they or the page are other ones now.
    pub(crate) fn show_marks(&mut self, cx: &mut Context<Self>) {
        let tabs = self.tabs.read(cx);
        let Some(browser) = tabs.get(&self.id).filter(|_| tabs.is_shown(&self.id)) else {
            self.marked = None;
            return;
        };
        // A page that has loaded may have thrown away what was drawn before.
        let script = self.marks.script(&browser.address);
        let marked = script.map(|script| (script, browser.is_loading));
        if self.marked == marked {
            return;
        }
        let script = marked.as_ref().map_or(UNMARK, |(script, _)| script);
        self.run(script, cx);
        self.marked = marked;
    }

    /// Over the page.
    pub(crate) fn card(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let card = self.card.as_ref()?;
        let theme = cx.theme();
        let colors = &theme.colors;
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let close = div()
            .named(names::CLOSE_CARD)
            .role(Role::Button)
            .aria_label("Cancel")
            .flex_none()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .child(
                Icon::X
                    .draw(icon::MD, Sizing::Pointer)
                    .text_color(colors.foreground_muted),
            );
        let close = Control::new(names::CLOSE_CARD, close, Ring::Inside(radius::MD))
            .on_click(Box::new(cx.listener(|pane, _, _, cx| pane.leave_card(cx))));
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(base)
                    .line_height(line_height(base, window))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.foreground)
                    .child("Annotate element"),
            )
            .child(close);
        let element = div()
            .named(names::ELEMENT)
            .mb_2()
            .truncate()
            .text_size(small)
            .line_height(line_height(small, window))
            .text_color(colors.foreground_muted)
            .child(card.selection.label());
        let field = form::area(
            names::COMMENT_FRAME,
            &card.comment,
            form::State::Usual,
            Sizing::Pointer,
            window,
            cx,
        );
        let cancel = TextButton::new(names::CANCEL_CARD, "Cancel", Look::Bare)
            .draw(Sizing::Pointer, window, cx)
            .on_click(Box::new(cx.listener(|pane, _, _, cx| pane.leave_card(cx))));
        let attach = TextButton::new(names::ATTACH, "Attach", Look::Main)
            .draw(Sizing::Pointer, window, cx)
            .on_click(Box::new(cx.listener(|pane, _, _, cx| pane.attach(cx))));
        let shadow = BoxShadow {
            color: Color::BLACK.alpha(0.18).into(),
            offset: point(px(0.), px(6.)),
            // GPUI counts half of what a browser does.
            blur_radius: px(8.),
            spread_radius: px(0.),
            inset: false,
        };
        let card = div()
            .named(names::CARD)
            .occlude()
            .w_full()
            .max_w(px(420.))
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(radius::LG)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface0)
            .shadow(vec![shadow])
            .child(header)
            .child(element)
            .child(field)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(cancel)
                    .child(attach),
            );
        let over = div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .p_3()
            .child(card);
        Some(over.into_any_element())
    }
}
