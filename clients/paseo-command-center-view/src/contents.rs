use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Pixels, SharedString, div, px, rgb};
use paseo_command_center::{App, Archived, Entry, RowId, Workspace};
use paseo_shortcuts::Action;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::theme::{Theme, icon, radius};
use paseo_workspaces::{LabelColor, WorkspaceKey};
use paseo_workspaces_view::{Picture, label_ink};

/// An app whose command center can be drawn.
pub trait Looks: App<Key = WorkspaceKey, Icon = Glyph> + 'static {
    /// The shortcut that does the same. Its keys are written beside the action.
    fn shortcut(action: &Self::Action) -> Option<Action>;
}

/// What stands before an entry. The original draws some icons with thicker lines than usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Usual(Icon),
    Bold(Icon),
    Bolder(Icon),
    /// In this color instead of the usual one, such as `0xfc6d26`.
    Colored(Icon, u32),
    /// A dot in this color, such as `0xffffff`.
    Swatch(u32),
    /// The dot of a label.
    Label(LabelColor),
}

/// Everything that the command center knows of the app, for what is typed and open at the moment.
#[derive(Debug, Clone)]
pub struct Contents<T: Looks> {
    pub workspaces: Vec<Rc<Workspace<T>>>,
    /// Also of those in the archive.
    pub pictures: BTreeMap<WorkspaceKey, Picture>,
    /// The workspaces that were open, with the last one first.
    pub visits: Vec<WorkspaceKey>,
    pub open: Option<WorkspaceKey>,
    pub shows_background: bool,
    /// What the archive has for it.
    pub archived: Vec<Archived<T>>,
    pub latest_archived: Vec<Rc<Workspace<T>>>,
    /// Those that are on their way back from the archive.
    pub unarchiving: Vec<RowId<T>>,
    /// In order.
    pub entries: Vec<Rc<Entry<T>>>,
    pub files: Vec<Rc<str>>,
    pub waits: Waits,
    /// Why something is missing.
    pub error: Option<SharedString>,
}

/// What is still on its way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Waits {
    pub workspaces: bool,
    /// Only while it is asked for something.
    pub archive: bool,
    /// Nothing of the archive has come yet since its tab was opened.
    pub archive_is_new: bool,
    pub files: bool,
}

impl<T: Looks> Default for Contents<T> {
    fn default() -> Self {
        Self {
            workspaces: vec![],
            pictures: BTreeMap::new(),
            visits: vec![],
            open: None,
            shows_background: false,
            archived: vec![],
            latest_archived: vec![],
            unarchiving: vec![],
            entries: vec![],
            files: vec![],
            waits: Waits::default(),
            error: None,
        }
    }
}

impl Glyph {
    pub(crate) fn draw(self, size: Pixels, sizing: Sizing, theme: &Theme) -> AnyElement {
        let drawing = match self {
            Self::Usual(icon) => icon.draw(size, sizing),
            Self::Colored(icon, color) => {
                let drawing = icon.draw(size, sizing).text_color(rgb(color));
                return drawing.into_any_element();
            }
            Self::Bold(icon) => icon.draw_with(2.2, size),
            Self::Bolder(icon) => icon.draw_with(2.4, size),
            Self::Label(color) => {
                return div()
                    .size(px(10.))
                    .rounded(radius::FULL)
                    .bg(label_ink(color, theme))
                    .into_any_element();
            }
            Self::Swatch(color) => {
                let dot = div().size_full().rounded(radius::FULL).bg(rgb(color));
                // The color would show around a border.
                return div()
                    .size(icon::SM)
                    .p_px()
                    .rounded(radius::FULL)
                    .bg(theme.colors.surface3)
                    .child(dot)
                    .into_any_element();
            }
        };
        drawing
            .text_color(theme.colors.foreground_muted)
            .into_any_element()
    }
}
