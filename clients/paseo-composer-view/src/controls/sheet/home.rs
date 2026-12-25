//! The first page, and those with a list of choices.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Stateful, Window, div, px};
use paseo_client::directory::Choice;
use paseo_composer::controls::{
    Block, HomeRow, Mode, Page, Pick, Selection, Shape, Subject, ToggleOption,
};
use paseo_composer::models::Pane;
use paseo_ui::card::{self, Beside, Density, Detail};
use paseo_ui::control::{Control, Press};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::picker;
use paseo_ui::segments::{Segment, close_segments};
use paseo_ui::slider::{Slider, Stop, Take};
use paseo_ui::theme::{ActiveTheme, icon};

use super::super::button::{highlighted, mode_icon, option_icon};
use super::super::models::{ROW, sign};
use super::super::profiles::{draw_heading, draw_pencil};
use super::super::rows::Rows;
use super::stack::{OPEN, draw_header, folding};
use super::{Drawn, Sheet, choice};
use crate::names;

fn name(subject: &Subject) -> Name {
    match subject {
        Subject::Thinking => names::SHEET_THINKING,
        Subject::Option(key) => names::option(key),
    }
}

fn pick_name(subject: &Subject, id: &str) -> Name {
    Name::of(name(subject).as_str(), id)
}

/// The icon of something that can be chosen, in its color if it has one.
fn draw_icon(selection: &Selection, size: gpui::Pixels, cx: &gpui::App) -> AnyElement {
    let icon = match selection.subject {
        Subject::Thinking => Icon::Brain,
        Subject::Option(_) => option_icon(selection.icon.as_deref()),
    };
    let muted = cx.theme().colors.foreground_muted;
    let color = selection.highlight.map_or(muted, highlighted);
    let icon = icon.draw(size, Sizing::Pointer);
    icon.text_color(color).into_any_element()
}

impl Sheet {
    pub(super) fn draw_home(
        &self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let model = self.draw_model(window, cx);
        let model = card::buttons(vec![model], cx.theme()).mb_4();
        let profiles = self.draw_profiles(window, cx);
        let mut blocks: Drawn = profiles.into_iter().collect();
        blocks.push(model.into_any_element());
        for block in self.controls.home() {
            blocks.push(match block {
                Block::Slider(selection) => self.draw_slider(&selection, window, cx),
                Block::Pills(selection) => {
                    let pills = self.draw_pills(&selection, sizing, window, cx);
                    draw_section(&selection, pills, window, cx)
                }
                Block::List(selection) => {
                    let rows = self.draw_choices(&selection, "", window, cx);
                    let rows = card::buttons(rows, cx.theme()).named(name(&selection.subject));
                    draw_section(&selection, rows, window, cx)
                }
                Block::Rows(rows) => {
                    let mut drawn = Vec::new();
                    let last = rows.len() - 1;
                    for (at, row) in rows.into_iter().enumerate() {
                        let ends = (at == 0, at == last);
                        drawn.push(self.draw_row(row, ends, sizing, window, cx));
                    }
                    let rows = card::rows(drawn, cx.theme()).mb_4();
                    rows.into_any_element()
                }
                Block::Modes { in_place: true } => {
                    let rows = self.draw_modes("", window, cx);
                    let theme = cx.theme();
                    let rows = card::buttons(rows, theme).named(names::MODE_CARD);
                    let section = card::section("Mode", rows, theme, window).mb_4();
                    section.into_any_element()
                }
                Block::Modes { in_place: false } => {
                    let row = self.draw_mode(window, cx);
                    let row = card::buttons(vec![row], cx.theme()).mb_4();
                    row.into_any_element()
                }
            });
        }
        let content = div().px_4().pt_2().pb_6().children(blocks);
        self.scrolling(names::SHEET_HOME, content)
    }

    /// The profiles in a card that opens and closes.
    fn draw_profiles(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let models = &self.controls.models;
        let profiles = models.profiles.as_ref()?;
        if profiles.is_empty() && !models.can_edit_profiles {
            return None;
        }
        let theme = cx.theme();
        let is_open = self.shows_profiles;
        let act = Self::acts(cx);
        let mark = sign(Icon::Layers, icon::SM, theme);
        let header = draw_header(div().child("Profiles"), mark, window, cx)
            .named(names::PROFILES_HEADER)
            .aria_label("Profiles")
            .children((is_open && models.can_edit_profiles).then(|| draw_pencil(&act, window, cx)));
        let toggle = cx.listener(|own, _, _, cx| {
            own.shows_profiles = !own.shows_profiles;
            own.profiles = Rows::default();
            cx.notify();
        });
        let header = folding(names::PROFILES_HEADER, header, is_open, theme);
        let list = is_open.then(|| {
            let end = px(4.);
            let height = ROW * profiles.len().max(1) as f32 + end;
            let pane = Pane::Profiles(models.profile_items());
            let row = |at| self.draw_item(&pane, at, &act, window, cx);
            let list = self.profiles.draw(
                names::PROFILES_LIST,
                &pane,
                row,
                |heading| draw_heading(heading, None, None, window, cx),
                div().pb(end),
                window,
            );
            let line = div().border_t_1().border_color(theme.colors.border);
            line.child(self.apart(list, height.min(OPEN)))
        });
        let card = card::card(theme).named(names::PROFILES_CARD).mb_3();
        let card = card.child(header.on_click(Box::new(toggle)));
        Some(card.children(list).into_any_element())
    }

    /// A row that leads to another page.
    fn draw_opening(
        &self,
        name: Name,
        detail: Detail,
        page: Page,
        window: &Window,
        cx: &Context<Self>,
    ) -> Control {
        let open = cx.listener(move |own, _, window, cx| {
            if own.is_connected {
                own.go_to(page.clone(), window, cx);
            }
        });
        let open: Option<Press> = Some(Box::new(open));
        let row = card::detail_row(name, detail, open, Density::Sheet, cx.theme(), window);
        row.when(!self.is_connected, |row| row.opacity(0.5))
    }

    fn draw_model(&self, window: &Window, cx: &Context<Self>) -> Control {
        let provider = &self.controls.models.provider;
        let mark = sign(Icon::of_provider(provider), icon::SM, cx.theme());
        let detail = Detail {
            label: "Model".into(),
            summary: Some(self.controls.model.clone().into()),
            summary_icon: Some(mark.into_any_element()),
            spoken: Some(format!("Select model ({})", self.controls.model).into()),
            ..Detail::default()
        };
        self.draw_opening(names::SHEET_MODEL, detail, Page::Models, window, cx)
    }

    fn draw_mode(&self, window: &Window, cx: &Context<Self>) -> Control {
        let mode = self.controls.mode();
        let icon = mode.map(|mode| sign(mode_icon(mode.sign), icon::MD, cx.theme()));
        let detail = Detail {
            label: "Mode".into(),
            icon: icon.map(IntoElement::into_any_element),
            summary: mode.map(|mode| mode.label.clone().into()),
            ..Detail::default()
        };
        self.draw_opening(names::MODE_CARD, detail, Page::Modes, window, cx)
    }

    fn draw_row(
        &self,
        row: HomeRow,
        ends: (bool, bool),
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            HomeRow::Switch(option) => self.draw_switch(option, sizing, window, cx),
            HomeRow::Opens(selection) => {
                let detail = Detail {
                    label: selection.title.clone().into(),
                    icon: Some(draw_icon(&selection, icon::MD, cx)),
                    summary: Some(selection.name().to_owned().into()),
                    ..Detail::default()
                };
                let page = Page::Picks(selection.subject.clone());
                let row = self.draw_opening(name(&selection.subject), detail, page, window, cx);
                card::round(row, ends).into_any_element()
            }
        }
    }

    fn draw_switch(
        &self,
        option: ToggleOption,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let turned = Choice::Option(option.key.clone(), (!option.is_on).into());
        let turn = cx.listener(move |own, _, window, cx| own.choose(turned.clone(), window, cx));
        let turn: Option<Press> = self.is_connected.then(|| Box::new(turn) as Press);
        let muted = cx.theme().colors.foreground_muted;
        let highlight = Shape::Toggle(option.clone()).highlight();
        let color = highlight.map_or(muted, highlighted);
        let icon = option_icon(option.icon.as_deref());
        let icon = icon.draw(icon::MD, Sizing::Pointer).text_color(color);
        card::switch_row(
            names::option(&option.key),
            option.label.into(),
            icon.into_any_element(),
            (option.is_on, turn),
            sizing,
            window,
            cx,
        )
        .into_any_element()
    }

    fn draw_slider(
        &self,
        selection: &Selection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stops = selection.picks.iter().map(|pick| Stop {
            name: pick_name(&selection.subject, &pick.id),
            label: pick.label.clone().into(),
        });
        let (own, subject) = (cx.weak_entity(), selection.subject.clone());
        let ids: Vec<_> = selection.picks.iter().map(|pick| pick.id.clone()).collect();
        let take: Take = std::rc::Rc::new(move |at, window, cx| {
            let choice = choice(&subject, ids[at].clone());
            // It is there for as long as somebody can touch it.
            let _ = own.update(cx, |own, cx| own.choose(choice, window, cx));
        });
        let take = self.is_connected.then_some(take);
        let own_name = name(&selection.subject);
        let slider = Slider::new(own_name, stops.collect(), selection.chosen(), window, cx);
        let dragged = slider.dragged_to(cx).map(|at| &*selection.picks[at].label);
        let value = dragged.unwrap_or(selection.name()).to_owned();
        let slider = slider.draw(selection.title.clone(), take, window, cx);
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let text = |text: String| {
            let line = card::line(size, window);
            div()
                .truncate()
                .text_size(size)
                .line_height(line)
                .child(text)
        };
        let title = text(selection.title.clone()).flex_1().min_w_0();
        let value = text(value).named(Name::of(names::SHEET_THINKING.as_str(), "value"));
        let header = div()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_none()
                    .mr_3()
                    .child(draw_icon(selection, icon::MD, cx)),
            )
            .child(title.text_color(theme.colors.foreground))
            .child(value.ml_3().text_color(theme.colors.foreground_muted));
        let content = div().px_4().py_3().flex().flex_col().gap_2();
        let card = card::card(theme).mb_4();
        card.child(content.child(header).child(slider))
            .into_any_element()
    }

    fn draw_pills(
        &self,
        selection: &Selection,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let pills = selection.picks.iter().enumerate().map(|(at, pick)| {
            let choice = choice(&selection.subject, pick.id.clone());
            Segment {
                name: pick_name(&selection.subject, &pick.id),
                label: pick.label.clone().into(),
                icon: None,
                is_selected: selection.chosen() == Some(at),
                why_not: None,
                tooltip: None,
                is_disabled: !self.is_connected,
                on_choose: Box::new(cx.listener(move |own, _, window, cx| {
                    own.choose(choice.clone(), window, cx);
                })),
            }
        });
        let own = name(&selection.subject);
        let scroller = Name::of(own.as_str(), "scroller");
        let pills = close_segments(own, pills, sizing, window, cx).flex_none();
        let scroller = div().named(scroller).flex().overflow_x_scroll();
        let scroller = scroller.child(pills);
        card::card(cx.theme()).child(div().p_2().child(scroller))
    }

    /// The choices with `search` in their names.
    fn draw_choices(
        &self,
        selection: &Selection,
        search: &str,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<Control> {
        let picks = selection.picks.iter();
        let found = picks.filter(|pick| pick.label.to_lowercase().contains(search));
        let rows = found.map(|pick: &Pick| {
            let choice = choice(&selection.subject, pick.id.clone());
            let choose = cx.listener(move |own, _, window, cx| {
                own.choose(choice.clone(), window, cx);
            });
            let name = pick_name(&selection.subject, &pick.id);
            let is_chosen = selection.chosen.as_ref() == Some(&pick.id);
            if selection.subject == Subject::Thinking {
                // As in the original, these look like the ones in the list of a wide window.
                let level = picker::Choice::new((), pick.label.clone()).icon(Icon::Brain);
                let row = picker::choice_button(name, &level, is_chosen, window, cx);
                return row.on_click(Box::new(choose));
            }
            let row = card::Choice {
                label: pick.label.clone().into(),
                hint: pick.description.clone().map(Into::into),
                icon: None,
                is_chosen,
                is_risky: false,
            };
            let choose: Option<Press> = self.is_connected.then(|| Box::new(choose) as Press);
            card::choice_row(name, row, choose, cx.theme(), window)
        });
        rows.collect()
    }

    fn draw_modes(&self, search: &str, window: &Window, cx: &Context<Self>) -> Vec<Control> {
        let theme = cx.theme();
        let chosen = self.controls.mode().map(|mode| &mode.id);
        let modes = self.controls.modes.iter();
        let found = modes.filter(|mode| mode.label.to_lowercase().contains(search));
        let rows = found.map(|mode: &Mode| {
            let id = mode.id.clone();
            let choose = cx.listener(move |own, _, window, cx| {
                own.choose(Choice::Mode(id.clone()), window, cx);
            });
            let color = match mode.is_unattended {
                true => theme.colors.signals.status_warning,
                false => theme.colors.foreground_muted,
            };
            let icon = mode_icon(mode.sign).draw(icon::MD, Sizing::Pointer);
            let row = card::Choice {
                label: mode.label.clone().into(),
                hint: None,
                icon: Some(icon.text_color(color).into_any_element()),
                is_chosen: chosen == Some(&mode.id),
                is_risky: mode.is_unattended,
            };
            let choose: Option<Press> = self.is_connected.then(|| Box::new(choose) as Press);
            card::choice_row(names::mode(&mode.id), row, choose, theme, window)
        });
        rows.collect()
    }

    pub(super) fn draw_picks(
        &self,
        subject: &Subject,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let selection = self.selection(subject);
        let rows = selection.map(|selection| self.draw_choices(&selection, "", window, cx));
        self.draw_page(rows.unwrap_or_default(), cx)
    }

    pub(super) fn draw_modes_page(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let search = self.searched(cx).trim().to_lowercase();
        self.draw_page(self.draw_modes(&search, window, cx), cx)
    }

    fn draw_page(&self, rows: Vec<Control>, cx: &Context<Self>) -> Stateful<Div> {
        let content = div().px_4().pt_2().pb_6();
        let content = match rows.is_empty() {
            true => content,
            false => content.child(card::buttons(rows, cx.theme())),
        };
        self.scrolling(names::PICKS, content)
    }
}

fn draw_section(
    selection: &Selection,
    content: impl IntoElement,
    window: &Window,
    cx: &Context<Sheet>,
) -> AnyElement {
    let beside = Beside {
        icon: Some(draw_icon(selection, px(14.), cx)),
        ..Beside::default()
    };
    let title = selection.title.clone();
    let section = card::section_with(title, beside, content, cx.theme(), window);
    let name = Name::of(name(&selection.subject).as_str(), "section");
    section.mb_4().named(name).into_any_element()
}
