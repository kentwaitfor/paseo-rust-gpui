//! Draws what a plugin wants to show, and tells it what a person does.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Anchor, Animation, AnimationExt, AnyElement, App, Bounds, Context, ElementId, Entity,
    Focusable, HitboxBehavior, MouseButton, Pixels, Refineable, SharedString, Transformation,
    Window, anchored, canvas, deferred, div, percentage, point, px, rgb, svg,
};
use paseo_ui::theme::{ActiveTheme, radius};
use serde_json::{Value, json};

use crate::icons;
use crate::plugin::{Kept, Plugin, Told};
use crate::tree::{Input, Kind, Node, NodeId, Props, Tree};
use crate::words;

/// Of Paseo's dialogs.
const FADE: Duration = Duration::from_millis(160);
/// How long the mouse rests before a tooltip comes.
const DELAY: Duration = Duration::from_millis(300);

/// One place in the app where a plugin draws.
pub struct Surface {
    plugin: Entity<Plugin>,
    name: String,
    /// How it lies where the app puts it.
    lie: fn(gpui::Div) -> gpui::Div,
}

impl Surface {
    pub fn new(
        plugin: Entity<Plugin>,
        name: &str,
        lie: fn(gpui::Div) -> gpui::Div,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&plugin, |_, _, cx| cx.notify()).detach();
        Self {
            plugin,
            name: name.into(),
            lie,
        }
    }
}

impl Render for Surface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let plugin = self.plugin.read(cx);
        let content = (self.lie)(div().flex());
        if let Some(reason) = &plugin.stopped {
            return content.child(missing(&format!("The plugin was stopped: {reason}").into()));
        }
        let painter = Painter {
            entity: &self.plugin,
            plugin,
            tree: &plugin.tree,
            window,
            cx,
        };
        let root = plugin
            .tree
            .root(&self.name)
            .and_then(|root| plugin.tree.node(root));
        content.children(root.into_iter().flat_map(|root| painter.children(root)))
    }
}

struct Painter<'a> {
    entity: &'a Entity<Plugin>,
    plugin: &'a Plugin,
    tree: &'a Tree,
    window: &'a Window,
    cx: &'a App,
}

impl Painter<'_> {
    fn children(&self, node: &Node) -> Vec<AnyElement> {
        let children = node.children.iter();
        children.filter_map(|child| self.draw(*child)).collect()
    }

    fn draw(&self, id: NodeId) -> Option<AnyElement> {
        let node = self.tree.node(id)?;
        if node.hidden {
            return None;
        }
        let kept = self.plugin.kept.get(&id);
        Some(match (node.kind.as_ref()?, kept) {
            (Kind::View(props), _) => self.react(id, props, div().children(self.children(node))),
            (Kind::Text(props), _) => {
                self.react(id, props, words::draw(self.tree, id, props, self.window))
            }
            (Kind::Scroll { props, is_sideways }, Some(Kept::Scroll(scroll))) => {
                self.scroll(id, props, *is_sideways, scroll, node)
            }
            (Kind::Input(props, input), Some(Kept::Field(kept))) => {
                let is_empty = kept.field.read(self.cx).text().is_empty();
                let has_ring = !props.style.has_no_ring
                    && kept.field.focus_handle(self.cx).is_focused(self.window);
                let ring = has_ring.then(|| self.ring(props));
                let field = kept.field.clone().into_any_element();
                self.input(id, props, input, field, is_empty, ring)
            }
            (Kind::Overlay, Some(Kept::Overlay(focus))) => self.overlay(id, focus, node),
            (Kind::Floating(distance), _) => self.floating(id, *distance, node),
            (
                Kind::Icon {
                    name,
                    size,
                    stroke,
                    color,
                },
                _,
            ) => svg()
                .data(&icons::svg(name, *stroke)?)
                .size(px(*size))
                .flex_none()
                .text_color(*color)
                .into_any_element(),
            (Kind::Spinner { size, color }, _) => spinner(px(*size), *color),
            // The renderer has complained about it.
            (Kind::Words(words), _) => words.clone().into_any_element(),
            (Kind::Missing(name), _) => missing(name).into_any_element(),
            _ => return None,
        })
    }

    /// Tells the plugin that something happened to an element.
    fn teller(&self, id: NodeId, name: &'static str) -> impl Fn(Value, &mut App) + 'static {
        let plugin = self.entity.clone();
        move |event, cx| plugin.update(cx, |plugin, _| plugin.send(id, name, event))
    }

    /// Gives an element its style and what it listens to.
    fn react(&self, id: NodeId, props: &Props, element: gpui::Div) -> AnyElement {
        let element = self.dress(id, props, element);
        let events = props.events;
        let listens = events.press
            || events.press_in
            || events.press_out
            || events.hover_in
            || events.hover_out;
        if !listens && props.role.is_none() && props.tooltip.is_none() {
            return element.into_any_element();
        }
        let mut element = element.id(name(id));
        if let Some(role) = props.role {
            element = element.role(role);
        }
        if let Some(label) = &props.label {
            element = element.aria_label(label.clone());
        }
        if let Some(text) = &props.tooltip {
            element = element.child(self.tooltip(id, text, props.tooltip_at_once));
        }
        let is_usable = !props.disabled;
        if props.pressable && is_usable {
            element = element.cursor_pointer();
        }
        let press = json!({});
        if events.press && is_usable {
            let tell = self.teller(id, "onPress");
            let press = press.clone();
            element = element.on_click(move |_, _, cx| {
                cx.stop_propagation();
                tell(press.clone(), cx);
            });
        }
        if events.press_in && is_usable {
            let tell = self.teller(id, "onPressIn");
            element = element.on_mouse_down(MouseButton::Left, move |_, _, cx| tell(json!({}), cx));
        }
        if events.press_out {
            let (inside, outside) = (self.teller(id, "onPressOut"), self.teller(id, "onPressOut"));
            element = element
                .on_mouse_up(MouseButton::Left, move |_, _, cx| inside(json!({}), cx))
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| outside(json!({}), cx));
        }
        if events.hover_in || events.hover_out {
            let (enter, leave) = (self.teller(id, "onHoverIn"), self.teller(id, "onHoverOut"));
            element = element.on_hover(move |over, _, cx| match over {
                true if events.hover_in => enter(json!({}), cx),
                false if events.hover_out => leave(json!({}), cx),
                _ => {}
            });
        }
        element.into_any_element()
    }

    fn dress(&self, id: NodeId, props: &Props, mut element: gpui::Div) -> gpui::Div {
        element.style().refine(&props.style.layout);
        if props.blocks {
            element = element.occlude();
        }
        if props.shadow {
            element = element.shadow(vec![shadow(self.cx)]);
        }
        if let Some(sides) = self.borders(props) {
            // One of no color, so that nothing inside is cut off before the edge.
            element = element
                .border_color(gpui::transparent_black())
                .children(sides);
        }
        if props.events.layout {
            element = element.child(self.watch(id, None));
        }
        if self.plugin.places.is_some() {
            element = element.child(self.note(id));
        }
        element
    }

    /// GPUI has one color for all four borders of a box. Where they differ, each is drawn as a box of its own. Two that meet
    /// overlap instead of being cut at a slant, and they do not follow round corners.
    fn borders(&self, props: &Props) -> Option<Vec<gpui::Div>> {
        let style = &props.style;
        let colors = [
            style.border_colors.top,
            style.border_colors.right,
            style.border_colors.bottom,
            style.border_colors.left,
        ];
        if colors.iter().all(Option::is_none) {
            return None;
        }
        let general = style.layout.border_color.unwrap_or_else(gpui::black);
        let rem = self.window.rem_size();
        let width =
            |side: Option<gpui::AbsoluteLength>| side.map_or(px(0.), |width| width.to_pixels(rem));
        let widths = &style.layout.border_widths;
        let [top, right, bottom, left] =
            [widths.top, widths.right, widths.bottom, widths.left].map(width);
        let edge = || {
            div()
                .absolute()
                .top(-top)
                .right(-right)
                .bottom(-bottom)
                .left(-left)
        };
        let color = |at: usize| colors[at].unwrap_or(general);
        // Without its own size, the box on the other side would decide.
        let sides = [
            div()
                .absolute()
                .top(-top)
                .left(-left)
                .right(-right)
                .h(top)
                .bg(color(0)),
            div()
                .absolute()
                .top(-top)
                .bottom(-bottom)
                .right(-right)
                .w(right)
                .bg(color(1)),
            div()
                .absolute()
                .bottom(-bottom)
                .left(-left)
                .right(-right)
                .h(bottom)
                .bg(color(2)),
            div()
                .absolute()
                .top(-top)
                .bottom(-bottom)
                .left(-left)
                .w(left)
                .bg(color(3)),
        ];
        // Where all look the same, one frame does it, and with round corners.
        if (1..4).all(|at| color(at) == color(0)) {
            let mut frame = edge().border_color(color(0));
            let style = frame.style();
            style.border_widths = widths.clone();
            style.corner_radii = props.style.layout.corner_radii.clone();
            return Some(vec![frame]);
        }
        let drawn = sides.into_iter().zip([top, right, bottom, left]);
        Some(
            drawn
                .filter(|(_, width)| *width > px(0.))
                .map(|(side, _)| side)
                .collect(),
        )
    }

    fn scroll(
        &self,
        id: NodeId,
        props: &Props,
        is_sideways: bool,
        scroll: &gpui::ScrollHandle,
        node: &Node,
    ) -> AnyElement {
        let element = div().children(self.children(node));
        let element = self.dress(id, props, element).id(name(id));
        let element = if is_sideways {
            element.overflow_x_scroll().overflow_y_hidden()
        } else {
            element.overflow_y_scroll().overflow_x_hidden()
        };
        let events = props.events;
        element
            .track_scroll(scroll)
            .when(events.scroll || events.content_size, |element| {
                element.child(self.watch(id, Some(scroll.clone())))
            })
            .into_any_element()
    }

    fn input(
        &self,
        id: NodeId,
        props: &Props,
        input: &Input,
        field: AnyElement,
        is_empty: bool,
        ring: Option<gpui::Div>,
    ) -> AnyElement {
        let style = &props.style.words;
        let line = words::line_height(style, self.window);
        let size = words::size(style);
        // The field of the port has its own color for it.
        let placeholder = is_empty.then(|| {
            let color = input.placeholder_color.or(style.color);
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .truncate()
                .text_color(color.unwrap_or_else(gpui::black))
                .child(input.placeholder.clone())
        });
        let inside = div().relative().w_full().children(placeholder).child(field);
        let element = div()
            .font(words::font(style))
            .text_size(size)
            .line_height(line)
            .text_color(style.color.unwrap_or_else(gpui::black))
            .child(inside)
            .children(ring);
        self.dress(id, props, element).into_any_element()
    }

    /// What a browser draws around the field that has the focus.
    fn ring(&self, props: &Props) -> gpui::Div {
        const GAP: Pixels = px(2.);
        const WIDTH: Pixels = px(2.);
        let layout = &props.style.layout;
        let rem = self.window.rem_size();
        let border = layout.border_widths.top;
        let border = border.map_or(px(0.), |width| width.to_pixels(rem));
        let corner = layout.corner_radii.top_left;
        let corner = corner.map_or(px(0.), |corner| corner.to_pixels(rem));
        div()
            .absolute()
            .inset(-(border + GAP + WIDTH))
            .rounded(corner + GAP + WIDTH)
            .border(WIDTH)
            .border_color(self.cx.theme().colors.accent)
    }

    /// Something over the whole window. It keeps the mouse and the keyboard from what is below.
    fn overlay(&self, id: NodeId, focus: &gpui::FocusHandle, node: &Node) -> AnyElement {
        let size = self.window.viewport_size();
        let dismiss = self.teller(id, "onDismiss");
        let content = div()
            .id(name(id))
            .occlude()
            .track_focus(focus)
            .w(size.width)
            .h(size.height)
            .flex()
            .flex_col()
            .on_key_down(move |event, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    dismiss(json!({}), cx);
                }
            })
            .children(self.children(node))
            .with_animation(name(id), Animation::new(FADE), |content, part| {
                content.opacity(part)
            });
        out_of_flow(anchored().position(point(px(0.), px(0.))).child(content), 1)
    }

    /// Something above its parent. A press anywhere else closes it.
    fn floating(&self, id: NodeId, distance: f32, node: &Node) -> AnyElement {
        let size = self.window.viewport_size();
        let dismiss = self.teller(id, "onDismiss");
        let behind = div()
            .id(name(id))
            .occlude()
            .w(size.width)
            .h(size.height)
            .on_click(move |_, _, cx| dismiss(json!({}), cx));
        let content = anchored()
            .anchor(Anchor::BottomLeft)
            .snap_to_window_with_margin(px(8.))
            .child(div().occlude().children(self.children(node)));
        div()
            .absolute()
            .top(px(-distance))
            .left_0()
            .child(out_of_flow(
                anchored().position(point(px(0.), px(0.))).child(behind),
                2,
            ))
            .child(out_of_flow(content, 3))
            .into_any_element()
    }

    /// A tooltip above its parent while the mouse is over that.
    fn tooltip(&self, id: NodeId, text: &SharedString, at_once: bool) -> AnyElement {
        let colors = &self.cx.theme().colors;
        let label = div()
            .py_1()
            .px_2()
            .rounded(radius::XL)
            .border_1()
            .border_color(colors.border_accent)
            .bg(colors.popover)
            .shadow(vec![shadow(self.cx)])
            .text_color(colors.foreground)
            .text_size(px(14.))
            .line_height(px(19.6))
            .whitespace_nowrap()
            .child(text.clone());
        Tip {
            id: ElementId::NamedInteger("tip".into(), id.0.into()),
            delay: if at_once { Duration::ZERO } else { DELAY },
            label: Some(label.into_any_element()),
        }
        .into_any_element()
    }

    /// Tells the plugin where the parent is, and how far it is scrolled.
    fn watch(&self, id: NodeId, scroll: Option<gpui::ScrollHandle>) -> AnyElement {
        let plugin = self.entity.clone();
        let look = move |place: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let (place, scrolled, content) = match &scroll {
                Some(scroll) => {
                    let (offset, most) = (scroll.offset(), scroll.max_offset());
                    let size = scroll.bounds().size;
                    let content = gpui::size(size.width + most.x, size.height + most.y);
                    (scroll.bounds(), point(-offset.x, -offset.y), content)
                }
                None => (place, point(px(0.), px(0.)), place.size),
            };
            let now = Told {
                place: Some(place),
                scrolled,
                content,
            };
            if plugin.read(cx).told.get(&id) != Some(&now) {
                let plugin = plugin.clone();
                cx.defer(move |cx| plugin.update(cx, |plugin, _| plugin.tell_place(id, now)));
            }
        };
        let probe = canvas(look, |_, _, _, _| {});
        probe
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element()
    }

    /// Writes down where the parent is, for tests.
    fn note(&self, id: NodeId) -> AnyElement {
        let places = self.plugin.places.clone().expect("somebody wants to know");
        let probe = canvas(
            move |place, _, _| {
                places.borrow_mut().insert(id, place);
            },
            |_, _, _, _| {},
        );
        probe
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element()
    }
}

fn name(id: NodeId) -> ElementId {
    ElementId::NamedInteger("node".into(), id.0.into())
}

/// Draws over what is not, and takes no room.
fn out_of_flow(content: impl IntoElement, priority: usize) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .child(deferred(content).with_priority(priority))
        .into_any_element()
}

fn shadow(cx: &App) -> gpui::BoxShadow {
    let shadow = cx.theme().shadows.md;
    gpui::BoxShadow {
        color: shadow.color.into(),
        offset: point(px(0.), shadow.drop),
        blur_radius: shadow.blur,
        spread_radius: px(0.),
        inset: false,
    }
}

fn spinner(size: Pixels, color: gpui::Hsla) -> AnyElement {
    const RING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" fill="none" stroke="#000" stroke-width="4">
<circle cx="16" cy="16" r="14" opacity="0.2"/><circle cx="16" cy="16" r="14" stroke-dasharray="80" stroke-dashoffset="60"/></svg>"##;
    let turn = Animation::new(Duration::from_millis(750)).repeat();
    svg()
        .data(RING.as_bytes())
        .size(size)
        .flex_none()
        .text_color(color)
        .with_animation("turn", turn, |ring, part| {
            ring.with_transformation(Transformation::rotate(percentage(part)))
        })
        .into_any_element()
}

fn missing(name: &SharedString) -> gpui::Div {
    div()
        .p_2()
        .border_1()
        .border_dashed()
        .border_color(rgb(0xcc3333))
        .text_color(rgb(0xcc3333))
        .child(name.clone())
}

/// Shows a label above the element that it is in while the mouse rests there.
#[derive(IntoElement)]
struct Tip {
    id: ElementId,
    delay: Duration,
    label: Option<AnyElement>,
}

/// Since when the mouse is there, by a number that grows with each visit.
#[derive(Default)]
struct Rest {
    is_over: bool,
    is_shown: bool,
    visit: usize,
}

impl RenderOnce for Tip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id, cx, |_, _| Rest::default());
        let is_shown = state.read(cx).is_shown;
        let delay = self.delay;
        let area = canvas(
            |place, window, _| window.insert_hitbox(place, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event(move |_: &gpui::MouseMoveEvent, phase, window, cx| {
                    let is_over = hitbox.is_hovered(window);
                    if !phase.bubble() || is_over == state.read(cx).is_over {
                        return;
                    }
                    state.update(cx, |rest, cx| {
                        rest.is_over = is_over;
                        rest.visit += 1;
                        rest.is_shown = is_over && delay.is_zero();
                        cx.notify();
                        if !is_over || delay.is_zero() {
                            return;
                        }
                        let visit = rest.visit;
                        cx.spawn(async move |rest, cx| {
                            cx.background_executor().timer(delay).await;
                            let _ = rest.update(cx, |rest, cx| {
                                rest.is_shown = rest.is_over && rest.visit == visit;
                                cx.notify();
                            });
                        })
                        .detach();
                    });
                });
            },
        );
        let label = self.label.filter(|_| is_shown).map(|label| {
            let at = anchored()
                .anchor(Anchor::BottomCenter)
                .snap_to_window_with_margin(px(8.))
                .child(label);
            div()
                .absolute()
                .top(px(-8.))
                .left(gpui::relative(0.5))
                .child(deferred(at).with_priority(4))
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(area.absolute().size_full())
            .children(label)
    }
}
