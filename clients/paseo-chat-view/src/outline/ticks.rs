//! How the ticks look, and the start of a prompt beside them.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, HitboxBehavior, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, Pixels, Role, Stateful, Window, canvas, container_query, div, point, px,
};
use paseo_chat::outline;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, radius};

use super::glide::{Glide, Mark};
use super::list::Lines;
use super::place::{GAP, Room, WIDTH};
use super::rail::{Over, Rail};
use crate::names;
use crate::row::OUTLINE_FROM;

const PREVIEW_HEIGHT: Pixels = px(48.);

impl Rail {
    /// How a tick looks once nothing moves.
    fn mark(&self, tick: usize, cx: &App) -> Mark {
        let colors = &cx.theme().colors;
        let is_current = self.current_tick() == Some(tick);
        let attention = self.attention();
        let growth = attention.filter(|_| !cx.reduce_motion());
        let growth = growth.map_or(0., |own| outline::growth(own.abs_diff(tick)));
        let width = if is_current { px(18.) } else { px(10.) };
        let color = if attention == Some(tick) {
            colors.foreground
        } else if is_current {
            colors.foreground_extra_muted
        } else {
            colors.tree_guide
        };
        Mark {
            width: width + (px(26.) - width) * growth,
            height: px(2.) + px(2.) * growth,
            color: color.into(),
        }
    }

    fn current_tick(&self) -> Option<usize> {
        self.ticks().of_prompt(self.current()?)
    }

    /// Moves what is on its way. Tells whether there is more to come.
    fn go_on(&mut self, cx: &App) -> bool {
        let now = self.now(cx);
        let wanted: Vec<_> = (0..self.ticks().count())
            .map(|tick| self.mark(tick, cx))
            .collect();
        self.marks.truncate(wanted.len());
        for (tick, mark) in wanted.into_iter().enumerate() {
            match self.marks.get_mut(tick) {
                Some(own) => own.towards(mark, now),
                None => self.marks.push(Glide::at(mark)),
            }
        }
        let is_moving = self.marks.iter().any(|mark| mark.is_moving(now));
        let list = self.list.as_mut();
        let is_scrolling = list.is_some_and(|list| {
            let Some(glide) = list.glide else {
                return false;
            };
            list.scroll.set_offset(point(px(0.), -glide.now(now)));
            list.glide = Some(glide).filter(|glide| glide.is_moving(now));
            list.glide.is_some()
        });
        is_moving || is_scrolling
    }

    fn name(&self, tick: usize) -> Name {
        if self.ticks().has_list() {
            names::outline_ticks(tick)
        } else {
            names::outline_tick(self.prompts[tick].seq)
        }
    }

    fn label(&self, tick: usize) -> String {
        let (own, all) = (self.ticks().prompts(tick), self.prompts.len());
        let (first, preview) = (own.start + 1, &self.prompts[own.start].preview);
        match own.len() {
            1 if self.ticks().has_list() => format!("Prompt {first} of {all}: {preview}"),
            1 => format!("{first} of {all}: {preview}"),
            _ => format!("Prompts {first}–{} of {all}: {preview}", own.end),
        }
    }

    fn draw_tick(&self, tick: usize, height: Pixels, view: &Entity<Self>, cx: &App) -> AnyElement {
        let mark = self.marks[tick].now(self.now(cx));
        let name = self.name(tick);
        let view = view.clone();
        let button = div()
            .named(name.clone())
            .role(Role::Tab)
            .aria_selected(self.current_tick() == Some(tick))
            .aria_label(self.label(tick))
            .w(WIDTH)
            .h(height)
            .flex_none()
            .flex()
            .items_center()
            .pl_1()
            .rounded(radius::BASE)
            .child(
                div()
                    .flex_none()
                    .w(mark.width)
                    .h(mark.height)
                    .rounded(radius::FULL)
                    .bg(mark.color),
            );
        Control::new(name, button, Ring::Around(radius::BASE))
            .focus_handle(self.focus[tick].0.clone())
            .on_click(Box::new(move |event, _, cx| {
                view.update(cx, |rail, cx| rail.press(tick, event, cx));
            }))
            .into_any_element()
    }

    fn draw_ticks(&self, room: Room, view: &Entity<Self>, cx: &App) -> Stateful<Div> {
        let (rail, height) = (room.rail(), room.tick());
        let scrolled = view.clone();
        div()
            .named(names::OUTLINE)
            .role(Role::TabList)
            .absolute()
            .left(rail.left())
            .top(rail.top())
            .w(rail.size.width)
            .h(rail.size.height)
            .occlude()
            .on_scroll(move |event, _, cx| {
                scrolled.update(cx, |rail, cx| rail.scrolled(event, cx));
            })
            .flex()
            .flex_col()
            .justify_center()
            .children((0..self.ticks().count()).map(|tick| self.draw_tick(tick, height, view, cx)))
    }

    /// How the prompt of the tick with the attention starts.
    fn draw_preview(&self, room: Room, window: &Window, cx: &App) -> Option<Stateful<Div>> {
        let tick = self.attention().filter(|_| !self.ticks().has_list())?;
        let prompt = self.prompts.get(tick)?;
        #[expect(clippy::cast_precision_loss, reason = "there are only a few")]
        let middle = room.first_tick() + room.tick() * (tick as f32 + 0.5);
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        let text = div()
            .w_full()
            .line_clamp(2)
            .text_ellipsis()
            .child(prompt.preview.to_string());
        let preview = div()
            .named(names::OUTLINE_PREVIEW)
            .absolute()
            .left(room.rail().right() + GAP)
            .top(middle - PREVIEW_HEIGHT / 2.)
            .w(px(260.))
            .h(PREVIEW_HEIGHT)
            .flex()
            .flex_col()
            .justify_center()
            .px_3()
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface2)
            .shadow(vec![theme.shadows.md.cast()])
            .text_size(size)
            .line_height(font::line_height(size, window))
            .text_color(theme.colors.foreground)
            .child(text);
        Some(preview)
    }

    fn draw(&self, room: Room, view: &Entity<Self>, window: &Window, cx: &App) -> Div {
        let list = self.list.as_ref().map(|list| {
            let hovered = self.attention().map(|tick| self.ticks().prompts(tick));
            Lines {
                prompts: &self.prompts,
                current: self.current(),
                hovered: hovered.unwrap_or_default(),
                follows: list.follows,
                scroll: &list.scroll,
                place: room.list(),
            }
            .draw(view, window, cx)
        });
        div()
            .absolute()
            .inset_0()
            .child(self.draw_ticks(room, view, cx))
            .children(self.draw_preview(room, window, cx))
            .children(list)
            .child(Self::follow_mouse(view.clone(), room, self.list.is_some()))
    }

    fn follow_mouse(view: Entity<Self>, room: Room, has_list: bool) -> impl IntoElement {
        canvas(
            move |all, window, _| {
                let mut watch = |mut place: gpui::Bounds<Pixels>| {
                    place.origin += all.origin;
                    window.insert_hitbox(place, HitboxBehavior::Normal)
                };
                let rail = watch(room.rail());
                (rail, has_list.then(|| watch(room.list())))
            },
            move |all, (rail, list), window, _| {
                let (moved, left, pressed) = (view.clone(), view.clone(), view);
                let (on_rail, on_list) = (rail.clone(), list.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let at = event.position - all.origin;
                    let over = if on_rail.is_hovered(window) {
                        Over::Rail(room.tick_at(at))
                    } else if on_list.as_ref().is_some_and(|list| list.is_hovered(window)) {
                        Over::List
                    } else {
                        Over::Nothing
                    };
                    moved.update(cx, |rail, cx| rail.mouse_moved(at, over, cx));
                });
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase.capture() {
                        left.update(cx, Self::leave_window);
                    }
                });
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    let is_on = |list: &gpui::Hitbox| list.is_hovered(window);
                    let is_outside = !is_on(&rail) && !list.as_ref().is_some_and(is_on);
                    if phase.capture() && has_list && is_outside {
                        pressed.update(cx, Self::leave);
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

impl Render for Rail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.prompts.len() < 2 {
            return div();
        }
        self.follow_window(window, cx);
        if self.go_on(cx) {
            window.request_animation_frame();
        }
        let view = cx.entity();
        let content = container_query(move |size, window, cx| {
            if size.width < OUTLINE_FROM {
                if view.read(cx).list.is_some() {
                    let view = view.clone();
                    window.defer(cx, move |_, cx| view.update(cx, Self::leave));
                }
                return div();
            }
            view.update(cx, |rail, _| rail.height = size.height);
            let own = view.read(cx);
            own.draw(own.room(), &view, window, cx)
        });
        div()
            .absolute()
            .inset_0()
            .child(content.absolute().inset_0())
    }
}
