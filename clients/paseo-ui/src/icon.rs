//! Icons, drawn in one color. They are from Lucide, except for two of Paseo's own and those of AI
//! providers.

use gpui::prelude::*;
use gpui::{Pixels, Svg, svg};

use crate::layout::Sizing;
use crate::provider_icon::ProviderIcon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Archive,
    ArchiveRestore,
    ArrowRightLeft,
    ArrowUp,
    Bot,
    Brain,
    CalendarClock,
    Chain,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Circle,
    CircleAlert,
    CircleCheck,
    CircleCheckBig,
    CircleDot,
    CircleGauge,
    CircleQuestionMark,
    CircleX,
    ClipboardPaste,
    Copy,
    Ellipsis,
    ExternalLink,
    Eye,
    EyeOff,
    FileSymlink,
    Folder,
    FolderGit2,
    FolderPlus,
    Form,
    FunnelX,
    GitMerge,
    GitPullRequest,
    GitPullRequestClosed,
    Globe,
    HeartPulse,
    Import,
    Info,
    Link,
    ListFilter,
    ListTodo,
    MicVocal,
    Monitor,
    /// Paseo's own: a folder with gaps in its line.
    NoProject,
    PanelLeft,
    Paperclip,
    /// Paseo's own mark, whose lines keep their width.
    Paseo,
    Pause,
    Pencil,
    Plus,
    Provider(ProviderIcon),
    QrCode,
    RotateCcw,
    Scissors,
    Search,
    Server,
    Settings,
    Shield,
    ShieldAlert,
    ShieldCheck,
    ShieldEllipsis,
    ShieldOff,
    ShieldPlus,
    ShieldQuestionMark,
    Sliders,
    Sparkles,
    SquareCheckBig,
    SquareTerminal,
    Summary,
    Terminal,
    TriangleAlert,
    Wrench,
    X,
    Zap,
}

impl Icon {
    /// By the ID of the provider. A robot stands for those that Paseo does not know either.
    pub fn of_provider(id: &str) -> Self {
        ProviderIcon::named(id).map_or(Self::Bot, Self::Provider)
    }

    const fn file(self) -> &'static str {
        match self {
            Self::Archive => include_str!("../assets/icons/archive.svg"),
            Self::ArchiveRestore => include_str!("../assets/icons/archive-restore.svg"),
            Self::ArrowRightLeft => include_str!("../assets/icons/arrow-right-left.svg"),
            Self::ArrowUp => include_str!("../assets/icons/arrow-up.svg"),
            Self::Bot => include_str!("../assets/icons/bot.svg"),
            Self::Brain => include_str!("../assets/icons/brain.svg"),
            Self::CalendarClock => include_str!("../assets/icons/calendar-clock.svg"),
            Self::Chain => include_str!("../assets/icons/link.svg"),
            Self::Check => include_str!("../assets/icons/check.svg"),
            Self::ChevronDown => include_str!("../assets/icons/chevron-down.svg"),
            Self::ChevronLeft => include_str!("../assets/icons/chevron-left.svg"),
            Self::ChevronRight => include_str!("../assets/icons/chevron-right.svg"),
            Self::Circle => include_str!("../assets/icons/circle.svg"),
            Self::CircleAlert => include_str!("../assets/icons/circle-alert.svg"),
            Self::CircleCheck => include_str!("../assets/icons/circle-check.svg"),
            Self::CircleCheckBig => include_str!("../assets/icons/circle-check-big.svg"),
            Self::CircleDot => include_str!("../assets/icons/circle-dot.svg"),
            Self::CircleGauge => include_str!("../assets/icons/circle-gauge.svg"),
            Self::CircleQuestionMark => include_str!("../assets/icons/circle-question-mark.svg"),
            Self::CircleX => include_str!("../assets/icons/circle-x.svg"),
            Self::ClipboardPaste => include_str!("../assets/icons/clipboard-paste.svg"),
            Self::Copy => include_str!("../assets/icons/copy.svg"),
            Self::Ellipsis => include_str!("../assets/icons/ellipsis.svg"),
            Self::ExternalLink => include_str!("../assets/icons/external-link.svg"),
            Self::Eye => include_str!("../assets/icons/eye.svg"),
            Self::EyeOff => include_str!("../assets/icons/eye-off.svg"),
            Self::Form => include_str!("../assets/icons/form.svg"),
            Self::FileSymlink => include_str!("../assets/icons/file-symlink.svg"),
            Self::Folder => include_str!("../assets/icons/folder.svg"),
            Self::FolderGit2 => include_str!("../assets/icons/folder-git-2.svg"),
            Self::FolderPlus => include_str!("../assets/icons/folder-plus.svg"),
            Self::FunnelX => include_str!("../assets/icons/funnel-x.svg"),
            Self::GitMerge => include_str!("../assets/icons/git-merge.svg"),
            Self::GitPullRequest => include_str!("../assets/icons/git-pull-request.svg"),
            Self::GitPullRequestClosed => {
                include_str!("../assets/icons/git-pull-request-closed.svg")
            }
            Self::Globe => include_str!("../assets/icons/globe.svg"),
            Self::HeartPulse => include_str!("../assets/icons/heart-pulse.svg"),
            Self::Import => include_str!("../assets/icons/import.svg"),
            Self::Info => include_str!("../assets/icons/info.svg"),
            Self::Link => include_str!("../assets/icons/link-2.svg"),
            Self::ListFilter => include_str!("../assets/icons/list-filter.svg"),
            Self::ListTodo => include_str!("../assets/icons/list-todo.svg"),
            Self::MicVocal => include_str!("../assets/icons/mic-vocal.svg"),
            Self::Monitor => include_str!("../assets/icons/monitor.svg"),
            Self::NoProject => include_str!("../assets/no-project.svg"),
            Self::PanelLeft => include_str!("../assets/icons/panel-left.svg"),
            Self::Paperclip => include_str!("../assets/icons/paperclip.svg"),
            Self::Paseo => include_str!("../assets/paseo.svg"),
            Self::Pause => include_str!("../assets/icons/pause.svg"),
            Self::Pencil => include_str!("../assets/icons/pencil.svg"),
            Self::Plus => include_str!("../assets/icons/plus.svg"),
            Self::Provider(icon) => icon.file(),
            Self::QrCode => include_str!("../assets/icons/qr-code.svg"),
            Self::RotateCcw => include_str!("../assets/icons/rotate-ccw.svg"),
            Self::Scissors => include_str!("../assets/icons/scissors.svg"),
            Self::Search => include_str!("../assets/icons/search.svg"),
            Self::Server => include_str!("../assets/icons/server.svg"),
            Self::Settings => include_str!("../assets/icons/settings.svg"),
            Self::Shield => include_str!("../assets/icons/shield.svg"),
            Self::ShieldAlert => include_str!("../assets/icons/shield-alert.svg"),
            Self::ShieldCheck => include_str!("../assets/icons/shield-check.svg"),
            Self::ShieldEllipsis => include_str!("../assets/icons/shield-ellipsis.svg"),
            Self::ShieldOff => include_str!("../assets/icons/shield-off.svg"),
            Self::ShieldPlus => include_str!("../assets/icons/shield-plus.svg"),
            Self::ShieldQuestionMark => include_str!("../assets/icons/shield-question-mark.svg"),
            Self::Sliders => include_str!("../assets/icons/settings-2.svg"),
            Self::Sparkles => include_str!("../assets/icons/sparkles.svg"),
            Self::SquareCheckBig => include_str!("../assets/icons/square-check-big.svg"),
            Self::SquareTerminal => include_str!("../assets/icons/square-terminal.svg"),
            Self::Summary => include_str!("../assets/icons/summary.svg"),
            Self::Terminal => include_str!("../assets/icons/terminal.svg"),
            Self::TriangleAlert => include_str!("../assets/icons/triangle-alert.svg"),
            Self::Wrench => include_str!("../assets/icons/wrench.svg"),
            Self::X => include_str!("../assets/icons/x.svg"),
            Self::Zap => include_str!("../assets/icons/zap.svg"),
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
