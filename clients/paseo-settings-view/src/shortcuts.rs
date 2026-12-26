//! The keyboard shortcuts and their keys, which a person can change.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, KeystrokeEvent, Modifiers,
    ModifiersChangedEvent, Role, SharedString, Subscription, Window, div, px,
};
use paseo_shortcuts::{
    Changes, Conflict, Id, Platform, Press as Key, Recorder, Row, Section, Shortcuts, Verdict,
};
use paseo_ui::card::{Beside, Room, Texts, line, round, row, rows, section_with};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Named;
use paseo_ui::shortcuts::{
    Recording, ShortcutStore, draw_keys, has_keyboard, held, platform, pressed,
};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;

const NOT_SET: &str = "Not set";
const PRESS_KEYS: &str = "Press shortcut...";
const NEEDS_DIGIT: &str = "End with a number from 1 to 9.";
const REFUSED: &str = "This shortcut works while typing, so it needs Ctrl, Cmd or Alt.";
/// The same in every theme.
const REFUSED_COLOR: Color = Color::hex(0xfc_a5_a5);
/// Of the button with the menu, also while there is none.
const SLOT: f32 = 32.;
const GLYPH: f32 = 14.;

/// What the menu of a row offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Bind(Id),
    Clear(Id),
    Reset(Id),
}

/// While a person chooses keys. The app gets none of them.
struct Listening {
    recorder: Recorder,
    /// The modifiers that were held when one of them last changed.
    before: Modifiers,
    _recording: Recording,
    _keys: Subscription,
}

/// What a row says about its keys.
enum Notice {
    Refused,
    /// What else they do.
    AlsoUsed(Vec<&'static str>),
}

pub(crate) struct ShortcutsPage {
    store: ShortcutStore,
    focus: FocusHandle,
    listening: Option<Listening>,
    menu: Entity<Menu<Act>>,
    /// The row that the menu belongs to.
    menu_of: Option<Id>,
    sizing: Sizing,
}

impl ShortcutsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = ShortcutStore::of(cx);
        cx.observe(store.shortcuts(), |_, _, cx| cx.notify())
            .detach();
        let menu =
            cx.new(|cx| Menu::new(names::SHORTCUT_MENU, Opens::BelowAtEnd, cx).width(px(220.)));
        cx.subscribe_in(&menu, window, |this, _, event, window, cx| {
            if let MenuEvent::Chosen(act) = event {
                this.act(*act, window, cx);
            }
            cx.notify();
        })
        .detach();
        Self {
            store,
            focus: cx.focus_handle(),
            listening: None,
            menu,
            menu_of: None,
            sizing: Sizing::Pointer,
        }
    }

    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    /// Forgets the keys that were pressed.
    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        if self.listening.take().is_some() {
            cx.notify();
        }
    }

    fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Act::Bind(id) => self.listen(id, window, cx),
            Act::Clear(id) => self.store.take_away(id, cx),
            Act::Reset(id) => self.store.put_back(id, cx),
        }
    }

    fn listen(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        // Whoever has the focus hears about modifiers.
        window.focus(&self.focus, cx);
        let page = cx.weak_entity();
        // Before the app looks for something that the key does.
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            let heard = page.update(cx, |page, cx| page.hear(event, window, cx));
            if heard.unwrap_or_default() {
                cx.stop_propagation();
            }
        });
        self.listening = Some(Listening {
            recorder: Recorder::new(id),
            before: Modifiers::default(),
            _recording: self.store.record(),
            _keys: keys,
        });
        cx.notify();
    }

    fn hear(&mut self, event: &KeystrokeEvent, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(listening) = &mut self.listening else {
            return false;
        };
        let recorder = &mut listening.recorder;
        let shortcut = self.store.shortcuts().read(cx).get(recorder.id());
        if let Some(press) = pressed(&event.keystroke, window.modifiers()) {
            recorder.press(&press, shortcut);
        }
        cx.notify();
        true
    }

    /// Only a modifier that goes down counts, as in Paseo.
    fn hear_modifiers(&mut self, now: Modifiers, cx: &mut Context<Self>) {
        let Some(listening) = &mut self.listening else {
            return;
        };
        let (before, now) = (held(listening.before), held(now));
        let is_new = |of: fn(&Key) -> bool| of(&now) && !of(&before);
        if is_new(|key| key.ctrl)
            || is_new(|key| key.alt)
            || is_new(|key| key.shift)
            || is_new(|key| key.meta)
        {
            listening.recorder.hold(&now);
            cx.notify();
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let shortcuts = self.store.shortcuts().read(cx);
        let finished = self.listening.as_ref().and_then(|listening| {
            let recorder = &listening.recorder;
            let keys = recorder.finished(shortcuts, platform(cx))?;
            Some((recorder.id(), keys))
        });
        if let Some((id, keys)) = finished {
            self.store.choose(id, &keys, cx);
            self.stop(cx);
        }
    }

    fn open_menu(&mut self, own: &Own, window: &mut Window, cx: &mut Context<Self>) {
        let (id, row) = (own.id, &own.row);
        let item = |name, label, icon, act| Item::new(name, label, act).icon_of(icon, px(GLYPH));
        let bind = if own.keys.is_some() { "Rebind" } else { "Bind" };
        let bind = item(names::bind_shortcut(row), bind, Icon::Pencil, Act::Bind(id));
        let mut entries: Vec<Entry<Act>> = vec![bind.into()];
        if own.keys.is_some() {
            let clear = item(names::clear_shortcut(row), "Clear", Icon::X, Act::Clear(id));
            entries.push(clear.into());
        }
        if own.is_changed {
            let (name, label) = (names::reset_shortcut(row), "Reset to default");
            entries.push(item(name, label, Icon::Undo, Act::Reset(id)).into());
        }
        self.menu_of = Some(id);
        self.menu.update(cx, |menu, cx| {
            menu.show(entries, cx);
            menu.toggle(window, cx);
        });
        cx.notify();
    }

    fn menu_button(&self, own: Own, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let name = names::shortcut_actions(&own.row);
        let group = SharedString::from(name.as_str().to_owned());
        let is_mine = self.menu_of == Some(own.id);
        let is_open = is_mine && self.menu.read(cx).is_open();
        let colors = &theme.colors;
        let (front, back) = (colors.foreground, colors.surface2);
        let pressed = colors.surface3;
        let glyph = Icon::Ellipsis.draw(px(GLYPH), Sizing::Pointer);
        let glyph = match is_open {
            true => glyph.text_color(front),
            false => glyph
                .text_color(colors.foreground_muted)
                .group_hover(group.clone(), move |style| style.text_color(front)),
        };
        let button = div()
            .named(name.clone())
            .group(group)
            .role(Role::Button)
            .aria_label(format!("Actions for {}", own.menu_name))
            .size(px(SLOT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::LG)
            .when(is_open, |button| button.bg(back))
            .hover(move |style| style.bg(back))
            .active(move |style| style.bg(pressed))
            .child(glyph);
        let open: Press = Box::new(cx.listener(move |this, _, window, cx| {
            this.open_menu(&own, window, cx);
        }));
        div()
            .relative()
            .flex_none()
            .child(Control::new(name, button, Ring::Around(radius::LG)).on_click(open))
            .children(is_mine.then(|| self.menu.clone()))
    }

    /// The keys of a row, or those that were pressed for it so far.
    fn keys(&self, own: &Own, window: &Window, cx: &App) -> Div {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let text = |text: &'static str| {
            div()
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(text)
        };
        let column = div().flex().flex_col().items_end();
        let Some(recorder) = self.recorder_of(own.id) else {
            return column.child(match &own.keys {
                Some(keys) => draw_keys(keys.clone(), window, cx),
                None => text(NOT_SET),
            });
        };
        let shortcut = self.store.shortcuts().read(cx).get(own.id);
        let pressed = recorder.shown(platform(cx).is_mac);
        let column = column.child(match pressed.is_empty() {
            true => text(PRESS_KEYS),
            false => draw_keys(pressed, window, cx),
        });
        let is_short = !recorder.is_empty() && !recorder.can_end(shortcut);
        column.children(is_short.then(|| text(NEEDS_DIGIT)))
    }

    fn buttons(&self, own: Own, window: &Window, cx: &Context<Self>) -> Vec<AnyElement> {
        let Some(recorder) = self.recorder_of(own.id) else {
            return vec![self.menu_button(own, cx).into_any_element()];
        };
        let shortcuts = self.store.shortcuts().read(cx);
        let is_finished = recorder.finished(shortcuts, platform(cx)).is_some();
        let done = (!recorder.is_empty()).then(|| {
            TextButton::new(names::SHORTCUT_DONE, "Done", Look::Bare)
                .disabled(!is_finished)
                .draw(self.sizing, window, cx)
                .on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))))
                .into_any_element()
        });
        let cancel = TextButton::new(names::SHORTCUT_CANCEL, "Cancel", Look::Bare)
            .draw(self.sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.stop(cx))));
        done.into_iter()
            .chain([cancel.into_any_element()])
            .collect()
    }

    fn recorder_of(&self, id: Id) -> Option<&Recorder> {
        let recorder = self.listening.as_ref().map(|own| &own.recorder);
        recorder.filter(|recorder| recorder.id() == id)
    }

    fn notice(&self, id: Id, shortcuts: &Shortcuts, now: &Now) -> Option<Notice> {
        let others = match self.recorder_of(id) {
            Some(recorder) => match recorder.verdict(shortcuts, now.platform)? {
                Verdict::Refused => return Some(Notice::Refused),
                Verdict::Fits(conflicts) => shortcuts.others(id, &conflicts),
            },
            None => shortcuts.others(id, &now.conflicts),
        };
        (!others.is_empty()).then_some(Notice::AlsoUsed(others))
    }

    fn row(
        &self,
        own: Own,
        (is_first, is_last): (bool, bool),
        now: &Now,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let notice = self.notice(own.id, self.store.shortcuts().read(cx), now);
        let notice = notice.map(|notice| {
            let (text, color) = match notice {
                Notice::Refused => (REFUSED.into(), REFUSED_COLOR),
                Notice::AlsoUsed(others) => {
                    let text = format!("Also used by {}", others.join(", "));
                    (text, theme.colors.signals.status_warning)
                }
            };
            let size = theme.font_sizes.sm;
            let is_refused = matches!(color, REFUSED_COLOR);
            div()
                .named(names::shortcut_notice(&own.row))
                .when(is_refused, |notice| notice.role(Role::Alert))
                .mt_1()
                .text_size(size)
                .line_height(line(size, window))
                .text_color(color)
                .child(text)
                .into_any_element()
        });
        let is_choosing = self.recorder_of(own.id).is_some();
        let texts = Texts {
            title: Some(own.label.into()),
            note: notice,
            ..Texts::default()
        };
        let name = names::shortcut(&own.row);
        let control = div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.keys(&own, window, cx))
            .children(self.buttons(own, window, cx));
        let control = (control.into_any_element(), Room::Own);
        let row = row(texts, control, self.sizing, theme, window);
        let row = row.when(is_choosing, |row| row.bg(theme.colors.surface2));
        round(row, (is_first, is_last)).named(name)
    }
}

/// What all rows are drawn with.
struct Now {
    platform: Platform,
    conflicts: Vec<Conflict>,
}

/// A row, apart from the shortcuts, which can change once it is drawn.
#[derive(Clone)]
struct Own {
    id: Id,
    row: String,
    label: &'static str,
    /// For a screen reader, which reads no other part of the row.
    menu_name: String,
    keys: Option<Vec<String>>,
    /// There is something to put back.
    is_changed: bool,
}

/// An action can have several rows. Their numbers and keys tell them apart.
fn owns(section: &Section<'_>, changes: &Changes, is_mac: bool) -> Vec<Own> {
    let rows = section.rows.iter().enumerate();
    let rows = rows.map(|(at, row)| {
        let action = row.shortcut.action;
        let count = |rows: &[Row<'_>]| {
            let same = rows.iter().filter(|other| other.shortcut.action == action);
            same.count()
        };
        let keys = row.shortcut.keys.as_ref().map(|keys| keys.shown(is_mac));
        let (place, all) = (count(&section.rows[..=at]), count(&section.rows));
        let label = row.label;
        let menu_name = match (&keys, all) {
            (_, 1) => label.to_owned(),
            (Some(keys), _) => format!("{label} ({place}/{all}, {})", keys.join(" ")),
            (None, _) => format!("{label} ({place}/{all})"),
        };
        Own {
            id: row.shortcut.id,
            row: row.id().into_owned(),
            label,
            menu_name,
            keys,
            is_changed: changes.has(row.shortcut.id),
        }
    });
    rows.collect()
}

impl Render for ShortcutsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .track_focus(&self.focus)
            .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                this.hear_modifiers(event.modifiers, cx);
            }));
        if !has_keyboard(cx) {
            return page;
        }
        let platform = platform(cx);
        let shortcuts = self.store.shortcuts().read(cx);
        let now = Now {
            platform,
            conflicts: shortcuts.conflicts(platform),
        };
        let changes = shortcuts.changes();
        let mut reset = (!changes.is_empty()).then(|| {
            TextButton::new(names::RESET_SHORTCUTS, "Reset all", Look::Bare)
                .draw(self.sizing, window, cx)
                .on_click(Box::new(cx.listener(|this, _, _, cx| {
                    this.store.put_all_back(cx);
                })))
                .into_any_element()
        });
        let sections = shortcuts.sections(platform, "");
        let sections = sections.iter().map(|section| {
            let owns = owns(section, changes, platform.is_mac);
            let last = owns.len() - 1;
            let all = owns.into_iter().enumerate();
            let all = all.map(|(at, own)| {
                let ends = (at == 0, at == last);
                self.row(own, ends, &now, window, cx)
            });
            let beside = Beside {
                end: reset.take(),
                ..Beside::default()
            };
            let theme = cx.theme();
            section_with(section.title, beside, rows(all, theme), theme, window)
        });
        page.children(sections.collect::<Vec<_>>())
    }
}
