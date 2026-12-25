//! One row of the list.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Div, FontWeight, Pixels, Role, SharedString, Stateful, div, px, relative};
use jiff::Zoned;
use paseo_client::chat::Time;
use paseo_command_center::{Agent, Archived, ArchivedAgent, Entry, Hit, Look, Row, RowId, ShowAll};
use paseo_text_match::{Leniency, Search, mark};
use paseo_ui::file_icon::FileIcon;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::{Name, Named};
use paseo_ui::shortcut::badge;
use paseo_ui::theme::{Theme, icon, radius};
use paseo_ui::tight::{Part, Tight, tight};
use paseo_workspaces_view::ago;

use crate::shape::small_button;
use crate::{Contents, Glyph, Looks, names};

/// Of the panel, inside of its border.
const INNER_RADIUS: Pixels = px(7.);
const UNARCHIVE: &str = "Unarchive";
/// How the rows are found, so the marks say why they are there.
const USUAL: Leniency = Leniency::SCATTERED;
const IN_ARCHIVE: Leniency = Leniency {
    mistakes: true,
    ..USUAL
};

/// What is the same for all rows while they are drawn.
pub(crate) struct Drawing<'a, T: Looks> {
    pub(crate) contents: &'a Contents<T>,
    pub(crate) search: Search,
    pub(crate) marked: Option<&'a RowId<T>>,
    /// The mouse has moved, and the list did not move below it.
    pub(crate) hovers: bool,
    pub(crate) now: Zoned,
    /// Written keys. `None` if there is no keyboard, or none are set.
    pub(crate) keys: &'a dyn Fn(paseo_shortcuts::Action) -> Option<Vec<String>>,
    pub(crate) small_line: Pixels,
    pub(crate) sizing: Sizing,
    pub(crate) theme: &'a Theme,
}

/// What the list has for a row.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    /// Of the whole row.
    pub(crate) height: Pixels,
    /// Without what is below the end of the list.
    pub(crate) seen: Pixels,
    /// Whether it meets the round corners of the panel, where GPUI cuts nothing.
    pub(crate) is_last: bool,
}

/// Lines of text get higher together with it.
struct Lines {
    alone: Pixels,
    title: Pixels,
    subtitle: Pixels,
}

impl<T: Looks> Drawing<'_, T> {
    /// `end` stands behind all of it.
    pub(crate) fn row(
        &self,
        row: &Row<T>,
        room: Room,
        end: Option<Stateful<Div>>,
    ) -> Stateful<Div> {
        let colors = &self.theme.colors;
        let name = names::row(row);
        let group = SharedString::from(name.as_str().to_owned());
        let is_marked = self.marked == Some(&row.id());
        let (hovered, selected) = (colors.surface_hover, colors.surface_selected);
        let content = self.content(row, is_marked, self.hovers.then(|| group.clone()));
        let content = content
            .children(end)
            .h(room.height)
            .px_4()
            .flex()
            .items_center()
            .gap_3();
        div()
            .group(group)
            .named(name)
            .role(Role::Button)
            .aria_label(heard(row))
            .aria_selected(is_marked)
            .cursor_pointer()
            .h(room.seen)
            .when(room.is_last, |row| row.rounded_b(INNER_RADIUS))
            .map(|row| match is_marked {
                true => row.bg(selected),
                false => row
                    .when(self.hovers, |row| row.hover(move |row| row.bg(hovered)))
                    .active(move |row| row.bg(selected)),
            })
            .child(content)
    }

    fn content(&self, row: &Row<T>, is_marked: bool, group: Option<SharedString>) -> Div {
        match row {
            Row::Workspace(hit) => div().child(self.workspace(hit, is_marked, group, USUAL)),
            Row::Archived(Archived::Workspace(hit)) => {
                div().child(self.workspace(hit, is_marked, None, IN_ARCHIVE))
            }
            Row::Archived(Archived::Agent(agent)) => div().child(self.archived_agent(agent)),
            Row::File(path) => div().child(self.file(path)),
            Row::Entry(entry) => self.entry(entry),
            Row::ShowAll(what) => {
                let (title, icon, keys) = match what {
                    ShowAll::Workspaces => (
                        "Show all archived",
                        Icon::Archive,
                        (self.keys)(paseo_shortcuts::Action::ShowArchived),
                    ),
                    ShowAll::Agents => ("Show all archived agents", Icon::ChevronDown, None),
                };
                let glyph = Some(Glyph::Usual(icon));
                self.action(glyph, (title, None), false, (None, keys))
            }
        }
    }

    fn lines(&self) -> Lines {
        let scale = (f32::from(self.theme.font_sizes.base) / 14.).max(1.);
        let scaled = |height: f32| px((height * scale).round());
        Lines {
            alone: scaled(20.),
            title: scaled(18.),
            subtitle: scaled(16.),
        }
    }

    /// Shows what somebody finds it by.
    fn found(&self, text: &str, leniency: Leniency) -> Tight {
        let marks = mark(text, &self.search, leniency).into_iter();
        let marks = marks.map(|range| self.found_part(range));
        tight(text.to_owned()).shortens().parts(marks.collect())
    }

    fn found_part(&self, range: std::ops::Range<usize>) -> Part {
        Part {
            range,
            color: self.theme.colors.foreground,
            background: Some(self.theme.colors.surface3),
        }
    }

    fn title(&self, text: &str, leniency: Leniency, line: Pixels) -> Div {
        div()
            .min_w_0()
            .flex()
            .text_size(self.theme.font_sizes.base)
            .line_height(line)
            .text_color(self.theme.colors.foreground)
            .child(self.found(text, leniency))
    }

    fn small(&self, line: Pixels) -> Div {
        div()
            .min_w_0()
            .flex()
            .text_size(self.theme.font_sizes.sm)
            .line_height(line)
            .text_color(self.theme.colors.foreground_muted)
    }

    /// The time stays when there is no room for the rest.
    fn subtitle(&self, text: &str, time: Option<i64>, leniency: Leniency) -> Div {
        let time = time.map(|time| long_ago(Time(time), &self.now));
        let time = time.map(|time| match text {
            "" => time,
            _ => format!("\u{a0}· {time}"),
        });
        self.small(self.lines().subtitle)
            .when(!text.is_empty(), |line| {
                line.child(self.found(text, leniency))
            })
            .children(time.map(tight))
    }

    /// An icon and more than one line.
    fn lines_beside(&self, picture: impl IntoElement, lines: impl IntoElement) -> Div {
        let picture = place(self.lines().title).child(picture);
        main().items_start().child(picture).child(lines)
    }

    fn workspace(
        &self,
        hit: &Hit<T>,
        is_marked: bool,
        group: Option<SharedString>,
        leniency: Leniency,
    ) -> Div {
        let own = &hit.workspace;
        let picture = self.contents.pictures.get(&own.key);
        let picture = picture.map(|picture| picture.draw(group, is_marked, self.theme));
        let words = words()
            .child(self.title(&own.title, leniency, self.lines().title))
            .child(self.subtitle(&own.subtitle, own.active_at, leniency));
        let agent = hit.through.as_deref();
        let agent = agent.map(|agent| self.agent(agent, leniency));
        self.lines_beside(div().children(picture), words.children(agent))
    }

    /// The one that the workspace was found by.
    fn agent(&self, agent: &Agent, leniency: Leniency) -> Div {
        self.small(self.lines().subtitle)
            .items_center()
            .gap(px(6.))
            .child(
                Icon::of_provider(&agent.provider)
                    .draw(icon::XS, self.sizing)
                    .text_color(self.theme.colors.foreground_muted),
            )
            .child(self.found(&agent.title, leniency))
    }

    fn archived_agent(&self, agent: &ArchivedAgent<T>) -> Div {
        let picture = Icon::of_provider(&agent.provider)
            .draw(icon::MD, self.sizing)
            .text_color(self.theme.colors.foreground_muted);
        let words = words()
            .child(self.title(&agent.title, IN_ARCHIVE, self.lines().title))
            .child(self.subtitle("", Some(agent.archived_at), IN_ARCHIVE));
        self.lines_beside(picture, words)
    }

    /// Its name, and then its folder in the same line.
    fn file(&self, path: &Rc<str>) -> Div {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let text = match folder {
            "" => name.to_owned(),
            _ => format!("{name} {folder}"),
        };
        let marks = |text: &str| mark(text, &self.search, USUAL);
        let mut parts: Vec<_> = marks(name)
            .into_iter()
            .map(|range| self.found_part(range))
            .collect();
        let muted = |range| Part {
            range,
            color: self.theme.colors.foreground_muted,
            background: None,
        };
        let start = name.len() + 1;
        let mut end = name.len();
        for range in marks(folder) {
            let range = start + range.start..start + range.end;
            parts.push(muted(end..range.start));
            end = range.end;
            parts.push(self.found_part(range));
        }
        if end < text.len() {
            parts.push(muted(end..text.len()));
        }
        let line = self.lines().alone;
        let line_of_text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .text_size(self.theme.font_sizes.base)
            .line_height(line)
            .text_color(self.theme.colors.foreground)
            .child(tight(text).shortens().parts(parts));
        main()
            .items_center()
            .child(place(line).child(FileIcon::new(name, icon::MD)))
            .child(line_of_text)
    }

    fn entry(&self, entry: &Entry<T>) -> Div {
        use paseo_command_center::{SublistName, Task};
        match &entry.look {
            Look::Action {
                title,
                subtitle,
                value,
                ..
            } => {
                let action = match &entry.task {
                    Task::Run(action) => T::shortcut(action),
                    Task::Open(list) => (list.name == SublistName::Files)
                        .then_some(paseo_shortcuts::Action::SearchFiles),
                };
                let subtitle = subtitle.as_deref().filter(|text| !text.is_empty());
                self.action(
                    entry.icon,
                    (title, subtitle),
                    entry.opens().is_some(),
                    (value.as_deref(), action.and_then(self.keys)),
                )
            }
            Look::Choice { path, chosen } => self.choice(entry.icon, path, *chosen),
        }
    }

    fn action(
        &self,
        glyph: Option<Glyph>,
        (title, subtitle): (&str, Option<&str>),
        opens: bool,
        (value, keys): (Option<&str>, Option<Vec<String>>),
    ) -> Div {
        let lines = self.lines();
        let line = match subtitle {
            Some(_) => lines.title,
            None => lines.alone,
        };
        let picture =
            glyph.map(|glyph| place(line).child(glyph.draw(icon::MD, self.sizing, self.theme)));
        let chevron = opens.then(|| {
            Icon::ChevronRight
                .draw_with(2., icon::SM)
                // So it is beside the middle of the small letters.
                .mt(px(1.))
                .text_color(self.theme.colors.foreground_muted)
        });
        let title = self
            .title(title, USUAL, line)
            .items_center()
            .gap_1()
            .children(chevron);
        let subtitle = subtitle.map(|text| self.subtitle(text, None, USUAL));
        let main = main()
            .map(|main| match subtitle {
                Some(_) => main.items_start(),
                None => main.items_center(),
            })
            .children(picture)
            .child(words().child(title).children(subtitle));
        let value = value.map(|value| {
            self.small(lines.alone)
                .flex_shrink(1.)
                .child(tight(value.to_owned()).shortens())
        });
        let keys = keys.map(|keys| {
            let keys = keys.into_iter();
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .children(keys.map(|keys| badge(keys, self.small_line, self.theme)))
        });
        let has_end = value.is_some() || keys.is_some();
        div().child(main).when(has_end, |row| {
            row.child(
                div()
                    .flex_none()
                    .max_w(relative(0.45))
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(value)
                    .children(keys),
            )
        })
    }

    fn choice(&self, glyph: Option<Glyph>, path: &[String], is_chosen: bool) -> Div {
        let line = self.lines().alone;
        let muted = self.theme.colors.foreground_muted;
        let last = path.len().saturating_sub(1);
        let parts = path.iter().enumerate().map(|(index, part)| {
            let text = self.title(part, USUAL, line);
            let chevron = Icon::ChevronRight.draw_with(2., px(13.)).text_color(muted);
            div()
                .min_w_0()
                .flex()
                .items_center()
                .gap_1()
                .when(index > 0, |part| part.child(chevron))
                .child(match index == last {
                    true => text,
                    false => text.flex_none().text_color(muted),
                })
        });
        let picture =
            glyph.map(|glyph| place(line).child(glyph.draw(icon::MD, self.sizing, self.theme)));
        let path = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .children(parts);
        let check = Icon::Check
            .draw_with(2.2, icon::MD)
            .text_color(self.theme.colors.foreground);
        div()
            .child(main().items_center().children(picture).child(path))
            .when(is_chosen, |row| row.child(place(line).child(check)))
    }

    /// The button that brings something back from the archive.
    pub(crate) fn unarchive(&self, archived: &Archived<T>, id: &RowId<T>) -> Stateful<Div> {
        let colors = &self.theme.colors;
        let name = names::unarchive(archived);
        let is_running = self.contents.unarchiving.contains(id);
        let front = colors.foreground;
        let picture: AnyElement = match is_running {
            true => spinner_of(spinner_name(&name), icon::XS, front).into_any_element(),
            false => Icon::ArchiveRestore
                .draw(icon::XS, self.sizing)
                .text_color(front)
                .into_any_element(),
        };
        let title = match archived {
            Archived::Workspace(hit) => &hit.workspace.title,
            Archived::Agent(agent) => &agent.title,
        };
        div()
            .named(name)
            .role(Role::Button)
            .aria_label(format!("{UNARCHIVE} {title}"))
            .h(small_button(self.sizing))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::FULL)
            .border_1()
            .border_color(colors.border_accent)
            .text_size(self.theme.font_sizes.sm)
            .line_height(self.small_line)
            .font_weight(FontWeight::MEDIUM)
            .text_color(front)
            .map(|button| match is_running {
                true => button.opacity(0.5),
                false => button
                    .cursor_pointer()
                    .active(|button| button.opacity(0.85)),
            })
            .child(picture)
            .child(tight(UNARCHIVE))
    }
}

fn spinner_name(button: &Name) -> Name {
    Name::of(button.as_str(), "spinner")
}

/// All of a row but what is at its end.
fn main() -> Div {
    div().flex_1().min_w_0().flex().gap_3()
}

fn words() -> Div {
    div().flex_1().min_w_0()
}

/// Of an icon, in the middle of the first line.
fn place(line: Pixels) -> Div {
    div()
        .w_4()
        .h(line)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
}

/// Such as "just now" and "5m ago". A date stays a date.
fn long_ago(time: Time, now: &Zoned) -> String {
    match ago(time, now) {
        (short, None) => short,
        (short, _) if short == "now" => "just now".into(),
        (short, _) => format!("{short} ago"),
    }
}

/// What a screen reader says for it.
fn heard<T: Looks>(row: &Row<T>) -> SharedString {
    let texts = match row {
        Row::Workspace(hit) | Row::Archived(Archived::Workspace(hit)) => {
            let agent = hit.through.as_ref().map(|agent| &*agent.title);
            let own = &hit.workspace;
            vec![&*own.title, &*own.subtitle, agent.unwrap_or_default()]
        }
        Row::Archived(Archived::Agent(agent)) => vec![&*agent.title],
        Row::File(path) => {
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            vec![name, folder]
        }
        Row::Entry(entry) => match &entry.look {
            Look::Action {
                title,
                subtitle,
                value,
                ..
            } => vec![
                &**title,
                subtitle.as_deref().unwrap_or_default(),
                value.as_deref().unwrap_or_default(),
            ],
            Look::Choice { path, .. } => return path.join(" › ").into(),
        },
        Row::ShowAll(ShowAll::Workspaces) => vec!["Show all archived"],
        Row::ShowAll(ShowAll::Agents) => vec!["Show all archived agents"],
    };
    let texts: Vec<_> = texts.into_iter().filter(|text| !text.is_empty()).collect();
    texts.join(" ").into()
}
