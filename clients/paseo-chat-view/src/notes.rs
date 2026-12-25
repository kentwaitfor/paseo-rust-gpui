//! What stands in a chat besides messages and work.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Pixels, Role, SharedString, Window, div, px, relative};
use paseo_client::chat::{Compaction, Level, Notice, ProviderSwitch, Switched};
use paseo_ui::color::Color;
use paseo_ui::content::Lettering;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::badge::Act;
use crate::footer::DETAILS;
use crate::known::Known;
use crate::texts::Shelf;
use crate::{names, text};

/// One line of a notice.
const LINE: Pixels = px(20.);
/// The text about a switch.
const SMALL: Pixels = px(12.);
/// The same in every theme.
const COMPACTION: Color = Color::hex(0xa1a1aa);

pub(crate) fn notice(id: &str, notice: &Notice, shelf: &Shelf, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let (background, icon, color) = match notice.level {
        Level::Info => (Color::hex(0x93c5fd), Icon::Info, Color::hex(0x93c5fd)),
        Level::Warning => (
            Color::hex(0xf59e0b),
            Icon::TriangleAlert,
            Color::hex(0xf59e0b),
        ),
        Level::Error => (
            Color::hex(0xef4444),
            Icon::CircleX,
            theme.colors.destructive,
        ),
    };
    let icon = icon.draw(icon::MD, Sizing::Pointer).text_color(color);
    let lettering = Lettering {
        size: theme.font_sizes.base,
        line_height: LINE,
        color: theme.colors.foreground,
    };
    let message = shelf.letters(0, &notice.message, lettering);
    div()
        .w_full()
        .rounded(radius::MD)
        .bg(background.alpha(0.1))
        .px_3()
        .py(px(10.))
        .flex()
        .items_start()
        .gap_2()
        .child(div().flex_none().h(LINE).flex().items_center().child(icon))
        .child(div().flex_1().min_w_0().child(message))
        .named(names::notice(id))
        .into_any_element()
}

/// What an agent said aloud.
pub(crate) fn spoken(id: &str, said: &str, shelf: &Shelf, window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let muted = theme.colors.foreground_muted;
    let icon = Icon::MicVocal.draw(icon::XS, Sizing::Pointer);
    div()
        .w_full()
        .py_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .mb_2()
                .text_size(theme.font_sizes.base)
                .line_height(font::line_height(theme.font_sizes.base, window))
                .text_color(muted)
                .child(icon.text_color(muted))
                .child("Spoke"),
        )
        .child(shelf.letters(0, said, text::of_message(cx)))
        .named(names::spoken(id))
        .into_any_element()
}

fn line(cx: &App) -> Div {
    div().flex_1().h_px().bg(cx.theme().colors.border)
}

pub(crate) fn compaction(
    id: &str,
    compaction: &Compaction,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let sign = if compaction.is_done {
        let icon = Icon::Scissors.draw(icon::XS, Sizing::Pointer);
        icon.text_color(COMPACTION).into_any_element()
    } else {
        spinner(names::COMPACTING, SpinnerSize::Small, COMPACTION).into_any_element()
    };
    let label = div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(DETAILS)
        .line_height(font::line_height(DETAILS, window))
        .text_color(cx.theme().colors.foreground_muted)
        .child(sign)
        .child(compacted(compaction));
    div()
        .w_full()
        .flex()
        .items_center()
        .gap_2()
        .py_3()
        .px_4()
        .child(line(cx))
        .child(label)
        .child(line(cx))
        .named(names::compaction(id))
        .into_any_element()
}

fn compacted(compaction: &Compaction) -> String {
    let tokens = compaction.tokens_before.map(|tokens| tokens.0);
    match (compaction.is_done, compaction.is_automatic) {
        (false, _) => "Compacting...".into(),
        (true, Some(true)) => "Context automatically compacted".into(),
        (true, Some(false)) => "Context manually compacted".into(),
        (true, None) => match tokens.filter(|tokens| *tokens != 0.) {
            // As JavaScript rounds.
            Some(tokens) => format!(
                "Context compacted ({}K tokens)",
                (tokens / 1000. + 0.5).floor()
            ),
            None => "Context compacted".into(),
        },
    }
}

/// The parts of a switch that both of its kinds have, and its details if they are known.
struct Told {
    title: String,
    details: Option<Vec<String>>,
}

fn switched(switched: &Switched, known: &Known) -> Told {
    let title = |from: &str, to: &str| {
        let (from, to) = (known.provider(from), known.provider(to));
        format!("Switched from {from} to {to}")
    };
    let done = match switched {
        Switched::Asked {
            from_provider,
            to_provider,
            ..
        } => {
            return Told {
                title: title(from_provider, to_provider),
                details: None,
            };
        }
        Switched::Done(done) => done,
    };
    let context = &done.context;
    let model = |model: &Option<Option<String>>| model.clone().flatten();
    let from = known.with_model(&done.from_provider, model(&done.from_model).as_deref());
    let to = known.with_model(&done.to_provider, model(&done.to_model).as_deref());
    let mut details = vec![
        format!("{from} → {to}"),
        format!(
            "{} items transferred ({} / {} chars)",
            context.included_items,
            in_groups(context.char_count),
            in_groups(context.budget_chars)
        ),
    ];
    let reasons = context.omitted_reasons.as_deref().unwrap_or_default();
    if context.truncated && !reasons.is_empty() {
        let reasons = reasons.iter().map(|reason| match &**reason {
            "tail_window_limit" => "older history beyond window",
            "char_budget" => "character budget",
            other => other,
        });
        let reasons: Vec<_> = reasons.collect();
        details.push(format!("Trimmed: {}", reasons.join(", ")));
    }
    Told {
        title: title(&done.from_provider, &done.to_provider),
        details: Some(details),
    }
}

/// Such as 12,345.
fn in_groups(number: i64) -> String {
    let digits = number.unsigned_abs().to_string();
    let mut text = String::from(if number < 0 { "-" } else { "" });
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

pub(crate) fn switch(
    id: &str,
    switch: &ProviderSwitch,
    is_open: bool,
    toggle: Act,
    known: &Known,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let muted = theme.colors.foreground_muted;
    let Told { title, details } = switched(&switch.switched, known);
    let small = |icon: Icon| icon.draw(icon::XS, Sizing::Pointer).text_color(muted);
    let chevron = details.is_some().then(|| {
        small(if is_open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        })
    });
    let content = div()
        .flex()
        .items_center()
        .min_w_0()
        .max_w_full()
        .gap(px(6.))
        .text_size(DETAILS)
        .line_height(font::line_height(DETAILS, window))
        .text_color(muted)
        .child(small(Icon::ArrowRightLeft))
        .child(div().min_w_0().truncate().child(SharedString::from(&title)))
        .child(div().size_3().flex_none().children(chevron));
    let name = names::switch_toggle(id);
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(title)
        .cursor_pointer()
        .min_w_0()
        .max_w(relative(0.85))
        .h_8()
        .px_3()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::FULL)
        .active(|style| style.opacity(0.85))
        .child(content);
    let button = Control::new(name, button, Ring::Around(radius::FULL));
    let button = if details.is_some() {
        button.on_click(Box::new(move |_, window, cx| toggle(window, cx)))
    } else {
        button
    };
    let card = details.filter(|_| is_open).map(|details| {
        let card = div()
            .w_full()
            .max_w(px(480.))
            .py_2()
            .px_3()
            .rounded(radius::MD)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface0)
            .flex()
            .flex_col()
            .gap_1()
            .text_size(SMALL)
            .line_height(font::line_height(SMALL, window))
            .text_color(muted)
            .children(details.into_iter().map(|line| div().child(line)))
            .named(names::switch_details(id));
        div().w_full().flex().justify_center().child(card)
    });
    div()
        .w_full()
        .py_2()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .child(line(cx).min_w_3())
                .child(button)
                .child(line(cx).min_w_3()),
        )
        .children(card)
        .named(names::switch(id))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_numbers_have_commas() {
        for (number, text) in [
            (0, "0"),
            (999, "999"),
            (1000, "1,000"),
            (-1_234_567, "-1,234,567"),
        ] {
            assert_eq!(in_groups(number), text);
        }
    }
}
