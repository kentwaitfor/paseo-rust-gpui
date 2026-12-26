//! What a page looks like that a text describes.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Div, Entity, Pixels, ScrollHandle, SharedString,
    Subscription, Window, div, point, px,
};
use paseo_content::markdown::prepare::{Growth, Options};
use paseo_files::{FrontMatter, Page, front_matter};
use paseo_html_preview::HtmlPreview;
use paseo_ui::content::{
    Choices, Density, Enlarged, Followed, Hovered, KnownPlace, Listing, Markdown, Picture, Place,
    Press, Reached, Rows, Selection, selectable,
};
use paseo_ui::font::line_height;
use paseo_ui::names::Named;
use paseo_ui::scrollbar::Over;
use paseo_ui::theme::{ActiveTheme, radius};

use super::{FileEvent, FileView, Location};
use crate::names;

/// The parts are not wider than this.
const READABLE: gpui::Pixels = px(820.);

/// Within the border of the table.
const INNER: gpui::Pixels = px(7.);

pub struct Preview {
    text: String,
    scroll: ScrollHandle,
    selection: Entity<Selection>,
    kind: Kind,
}

enum Kind {
    Markdown {
        header: Vec<FrontMatter>,
        body: Entity<Markdown>,
        _events: Vec<Subscription>,
    },
    Html(Entity<HtmlPreview>),
    /// A page of the system needs the window, which is only there when it is drawn.
    HtmlUnseen(Choices, String),
    /// Nothing draws HTML on this system, so the source is there, as in Paseo on GPUI.
    HtmlSource(Entity<Listing>, ScrollHandle),
}

fn options(location: &Location) -> Options<'_> {
    Options {
        workspace: location.workspace.as_deref(),
        ..Options::default()
    }
}

fn density(is_narrow: bool) -> Density {
    Density {
        is_narrow,
        ..Density::default()
    }
}

impl Preview {
    pub fn new(
        page: Page,
        text: &str,
        location: &Location,
        (choices, is_narrow): (Choices, bool),
        known: Option<KnownPlace>,
        cx: &mut Context<FileView>,
    ) -> Self {
        let selection = cx.new(Selection::new);
        let scroll = ScrollHandle::new();
        let kind = match page {
            Page::Markdown => {
                let (header, body) = front_matter(text);
                let body = cx.new(|cx| {
                    let text = Markdown::new(body, options(location), choices, density(is_narrow))
                        .selected_in(&selection, Place::default(), cx);
                    match known {
                        Some(known) => text.known_places(known),
                        None => text,
                    }
                });
                let follow = cx.subscribe(&body, |_, _, event: &(Followed, Press), cx| {
                    let (link, press) = event.clone();
                    cx.emit(FileEvent::Followed(link, press));
                });
                let hover = cx.subscribe(&body, |_, _, Hovered(link), cx| {
                    cx.emit(FileEvent::Hovered(link.clone()));
                });
                let enlarge = cx.subscribe(&body, |_, _, picture: &Enlarged, cx| {
                    cx.emit(FileEvent::Enlarged(picture.clone()));
                });
                let handle = scroll.clone();
                let reach = cx.subscribe(&body, move |_, _, Reached(place): &Reached, cx| {
                    show(*place, &handle);
                    cx.notify();
                });
                Kind::Markdown {
                    header,
                    body,
                    _events: vec![follow, hover, enlarge, reach],
                }
            }
            Page::Html => Kind::HtmlUnseen(choices, location.path.clone()),
        };
        Self {
            text: text.to_owned(),
            scroll,
            selection,
            kind,
        }
    }

    /// To be called before it is drawn.
    pub fn start(&mut self, window: &mut Window, cx: &mut App) {
        let Kind::HtmlUnseen(choices, path) = &self.kind else {
            return;
        };
        self.kind = match HtmlPreview::new(&self.text, window, cx) {
            Some(page) => Kind::Html(cx.new(|_| page)),
            None => {
                let rows = Rows::file(&self.text, path, None);
                let listing = cx.new(|cx| {
                    Listing::new(rows, choices.clone()).selected_in(
                        &self.selection,
                        Place::default(),
                        cx,
                    )
                });
                Kind::HtmlSource(listing, ScrollHandle::new())
            }
        };
    }

    pub fn set_text(&mut self, text: &str, location: &Location, cx: &mut App) {
        if self.text == text {
            return;
        }
        text.clone_into(&mut self.text);
        match &mut self.kind {
            Kind::Markdown { header, body, .. } => {
                let (entries, rest) = front_matter(text);
                *header = entries;
                body.update(cx, |body, cx| {
                    body.set_source(rest, Growth::Complete, options(location), cx);
                });
            }
            Kind::Html(page) => page.update(cx, |page, cx| page.show(text, cx)),
            Kind::HtmlUnseen(..) => {}
            Kind::HtmlSource(listing, _) => {
                let rows = Rows::file(text, &location.path, None);
                listing.update(cx, |listing, cx| listing.set_rows(rows, cx));
            }
        }
    }

    pub fn set_look(&mut self, choices: Choices, is_narrow: bool, cx: &mut App) {
        match &mut self.kind {
            Kind::Markdown { body, .. } => {
                body.update(cx, |body, cx| {
                    body.set_look(choices, density(is_narrow), cx)
                });
            }
            Kind::Html(_) => {}
            Kind::HtmlUnseen(own, _) => *own = choices,
            Kind::HtmlSource(listing, _) => {
                listing.update(cx, |listing, cx| listing.set_look(choices, cx));
            }
        }
    }

    pub fn missing_pictures(&self, cx: &App) -> Vec<String> {
        match &self.kind {
            Kind::Markdown { body, .. } => body.read(cx).missing_pictures(),
            Kind::Html(_) | Kind::HtmlUnseen(..) | Kind::HtmlSource(..) => Vec::new(),
        }
    }

    pub fn set_picture(&self, source: &str, picture: Picture, cx: &mut App) {
        if let Kind::Markdown { body, .. } = &self.kind {
            body.update(cx, |body, cx| body.set_picture(source, picture, cx));
        }
    }

    /// `family` is for the names at the start of a page.
    pub fn draw(
        &self,
        family: &SharedString,
        is_narrow: bool,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let (name, page) = match &self.kind {
            Kind::Markdown { header, body, .. } => {
                let table = (!header.is_empty()).then(|| table(header, family, cx));
                let frame = div()
                    .named(names::MARKDOWN)
                    .w_full()
                    .max_w(READABLE)
                    .px_2()
                    .children(table)
                    .child(body.clone());
                let gutter = div()
                    .w_full()
                    .py_4()
                    .map(|gutter| match is_narrow {
                        true => gutter.px_3(),
                        false => gutter.px_4(),
                    })
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(frame);
                (names::MARKDOWN_SCROLL, gutter)
            }
            Kind::Html(page) => return page.clone().into_any_element(),
            Kind::HtmlUnseen(..) => return gpui::Empty.into_any_element(),
            Kind::HtmlSource(listing, sideways) => {
                (names::HTML, html(listing, sideways, window, cx))
            }
        };
        let area = div()
            .named(name)
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(page);
        let bar = Over::new("file-preview-bar", self.scroll.clone());
        let page = div().relative().size_full().child(area).child(bar);
        selectable(&self.selection, page, cx).into_any_element()
    }
}

/// Scrolls just as far as needed.
fn show(place: Bounds<Pixels>, scroll: &ScrollHandle) {
    let (seen, now) = (scroll.bounds(), scroll.offset());
    let above = (seen.top() - place.top()).max(px(0.));
    let below = (place.bottom() - seen.bottom()).max(px(0.));
    let by = if above > px(0.) { above } else { -below };
    scroll.set_offset(point(now.x, now.y + by));
}

fn html(listing: &Entity<Listing>, sideways: &ScrollHandle, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let notice = div()
        .mb_2()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
        .child("HTML rendering is not available in GPUI. Showing source.");
    let source = div()
        .id("file-html-source")
        .w_full()
        .flex()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(sideways)
        .p_3()
        .rounded(radius::LG)
        .bg(theme.colors.surface2)
        .child(div().flex_none().min_w_full().child(listing.clone()));
    div().w_full().child(notice).child(source)
}

fn table(entries: &[FrontMatter], family: &SharedString, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let colors = &theme.colors;
    let rows = entries.iter().enumerate().map(|(at, entry)| {
        let cell = || div().px_3().py_2();
        let key = cell()
            .flex_none()
            .w(gpui::relative(0.3))
            .max_w(px(180.))
            .bg(colors.surface2)
            // It would cover the corners, which don't cut off anything in GPUI.
            .when(at == 0, |key| key.rounded_tl(INNER))
            .when(at + 1 == entries.len(), |key| key.rounded_bl(INNER))
            .text_color(colors.foreground_muted)
            .font_family(family.clone())
            .child(entry.key.clone());
        let value = cell().flex_1().min_w_0().child(entry.value.clone());
        div()
            .flex()
            .when(at > 0, |row| row.border_t_1().border_color(colors.border))
            .child(key)
            .child(value)
    });
    div()
        .named(names::FRONT_MATTER)
        .mb_6()
        .overflow_hidden()
        .border_1()
        .border_color(colors.border)
        .rounded(radius::LG)
        .text_size(theme.font_sizes.base)
        .line_height(px(20.))
        .text_color(colors.foreground)
        .children(rows)
}
