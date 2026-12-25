//! Icons from Lucide, drawn in one color.

use gpui::prelude::*;
use gpui::{Pixels, Svg, svg};

use crate::layout::Sizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Archive,
    ArchiveRestore,
    CalendarClock,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    CircleCheckBig,
    CircleGauge,
    CircleQuestionMark,
    ClipboardPaste,
    Copy,
    Ellipsis,
    ExternalLink,
    FolderPlus,
    Import,
    Link,
    ListFilter,
    PanelLeft,
    Plus,
    QrCode,
    RotateCcw,
    Search,
    Server,
    Settings,
    Sliders,
    Terminal,
    X,
}

impl Icon {
    const fn file(self) -> &'static str {
        match self {
            Self::Archive => include_str!("../assets/icons/archive.svg"),
            Self::ArchiveRestore => include_str!("../assets/icons/archive-restore.svg"),
            Self::CalendarClock => include_str!("../assets/icons/calendar-clock.svg"),
            Self::Check => include_str!("../assets/icons/check.svg"),
            Self::ChevronDown => include_str!("../assets/icons/chevron-down.svg"),
            Self::ChevronLeft => include_str!("../assets/icons/chevron-left.svg"),
            Self::ChevronRight => include_str!("../assets/icons/chevron-right.svg"),
            Self::CircleCheckBig => include_str!("../assets/icons/circle-check-big.svg"),
            Self::CircleGauge => include_str!("../assets/icons/circle-gauge.svg"),
            Self::CircleQuestionMark => include_str!("../assets/icons/circle-question-mark.svg"),
            Self::ClipboardPaste => include_str!("../assets/icons/clipboard-paste.svg"),
            Self::Copy => include_str!("../assets/icons/copy.svg"),
            Self::Ellipsis => include_str!("../assets/icons/ellipsis.svg"),
            Self::ExternalLink => include_str!("../assets/icons/external-link.svg"),
            Self::FolderPlus => include_str!("../assets/icons/folder-plus.svg"),
            Self::Import => include_str!("../assets/icons/import.svg"),
            Self::Link => include_str!("../assets/icons/link-2.svg"),
            Self::ListFilter => include_str!("../assets/icons/list-filter.svg"),
            Self::PanelLeft => include_str!("../assets/icons/panel-left.svg"),
            Self::Plus => include_str!("../assets/icons/plus.svg"),
            Self::QrCode => include_str!("../assets/icons/qr-code.svg"),
            Self::RotateCcw => include_str!("../assets/icons/rotate-ccw.svg"),
            Self::Search => include_str!("../assets/icons/search.svg"),
            Self::Server => include_str!("../assets/icons/server.svg"),
            Self::Settings => include_str!("../assets/icons/settings.svg"),
            Self::Sliders => include_str!("../assets/icons/settings-2.svg"),
            Self::Terminal => include_str!("../assets/icons/terminal.svg"),
            Self::X => include_str!("../assets/icons/x.svg"),
        }
    }

    /// Paseo's lines are thinner than Lucide's own, and a little less so for a finger.
    pub fn draw(self, size: Pixels, sizing: Sizing) -> Svg {
        let stroke = match sizing {
            Sizing::Touch => r#"stroke-width="1.75""#,
            Sizing::Pointer => r#"stroke-width="1.5""#,
        };
        let file = self.file().replace(r#"stroke-width="2""#, stroke);
        svg().data(file.as_bytes()).size(size).flex_none()
    }
}
