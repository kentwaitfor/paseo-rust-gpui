//! Where the sidebar, the main area and the explorer go, and how wide they are. It decides this
//! from the window and from what the user wants, before anything is drawn. All lengths are points.

use std::ops::Range;

use crate::footer::Footer;

/// A narrower window has no room for sidebars, so they cover the main area.
pub const COMPACT_BELOW: f32 = 600.;
/// How wide the sidebar can be.
pub const SIDEBAR_WIDTHS: Range<f32> = 200. ..600.;
pub const SIDEBAR_WIDTH: f32 = 320.;
pub const EXPLORER_WIDTH: f32 = 320.;
const MIN_EXPLORER_WIDTH: f32 = 240.;
/// What dragging the sidebar wider leaves for the rest.
const MIN_BESIDE_SIDEBAR: f32 = 400.;
/// What the explorer leaves for the workspace.
const MIN_WORKSPACE_WIDTH: f32 = 360.;
/// A narrower main area gets the header of a phone, and its message box the controls of one.
pub const COMPACT_CONTENT_WIDTH: f32 = 500.;
const HEADER_TOP_PADDING: f32 = 8.;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The window, and what the system covers of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
    pub safe_area: Insets,
    /// The system uses only the end of the band at the top, this wide, and a bar can use the rest.
    pub top_band: Option<TopBand>,
    /// Hinges of a phone that folds.
    pub divisions: Vec<Rect>,
    /// The system's own bar at the end of the window.
    pub has_bar_at_end: bool,
    pub occlusions: Vec<Rect>,
    /// How much larger than usual the user wants text.
    pub font_scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopBand {
    pub covered_at_end: f32,
}

impl Viewport {
    /// A plain window.
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            safe_area: Insets::default(),
            top_band: None,
            divisions: Vec::new(),
            has_bar_at_end: false,
            occlusions: Vec::new(),
            font_scale: 1.,
        }
    }

    /// Whether sidebars cover the main area, as on a phone.
    pub fn is_compact(&self) -> bool {
        self.width < COMPACT_BELOW
    }

    /// Without the parts at the sides that the system covers.
    pub fn usable_width(&self) -> f32 {
        (self.width - self.safe_area.left - self.safe_area.right).max(0.)
    }

    /// Where a header of its usual height ends.
    pub(crate) fn below_header(&self) -> f32 {
        let header = if self.is_compact() {
            HEADER_TOP_PADDING + compact_header(self.font_scale)
        } else {
            Sizing::Pointer.bar()
        };
        self.safe_area.top + header
    }

    /// How much of the top is covered at its two ends.
    fn covered_corners(&self) -> (f32, f32) {
        let mut left = 0_f32;
        let mut right = self.top_band.map_or(0., |band| band.covered_at_end);
        for rect in &self.occlusions {
            if rect.y > 1. || rect.width <= 0. || rect.height <= 0. {
                continue;
            }
            if rect.x <= 1. {
                left = left.max(rect.width);
            } else if rect.x + rect.width >= self.width - 1. {
                right = right.max(rect.width);
            }
        }
        (left, right)
    }

    /// One hinge from top to bottom, like the spine of a book, puts the sidebar on its own page.
    fn spine(&self) -> Option<Spine> {
        let mut upright = self.divisions.iter().filter(|hinge| {
            hinge.width > 0.
                && hinge.height > hinge.width
                && hinge.y < self.height
                && hinge.y + hinge.height > 0.
        });
        let (Some(hinge), None) = (upright.next(), upright.next()) else {
            return None;
        };
        let sidebar = hinge.x - self.safe_area.left;
        let content = self.width - self.safe_area.right - hinge.x - hinge.width;
        (sidebar > 0. && content > 0.).then_some(Spine {
            sidebar,
            gap: hinge.width,
            content,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spine {
    pub sidebar: f32,
    pub gap: f32,
    pub content: f32,
}

/// Which sidebar covers the main area when they are not beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Overlay {
    #[default]
    None,
    Sidebar,
    Explorer,
}

/// What a finger or a mouse needs controls to be like.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sizing {
    Touch,
    Pointer,
}

impl Sizing {
    /// The height of a header, and of a row of tabs.
    pub const fn bar(self) -> f32 {
        match self {
            Self::Touch => 44.,
            Self::Pointer => 36.,
        }
    }

    pub const fn toolbar_control(self) -> f32 {
        match self {
            Self::Touch => 44.,
            Self::Pointer => 28.,
        }
    }
}

/// What the user and the current screen want.
#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    /// Whether this screen has sidebars at all. The welcome screen does not.
    pub has_sidebars: bool,
    /// Only the main area.
    pub focus: bool,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub explorer_open: bool,
    pub explorer_width: f32,
    /// What the explorer's current panel needs.
    pub explorer_min_width: f32,
    /// What the current screen needs beside the sidebar.
    pub center_min_width: f32,
    pub overlay: Overlay,
    pub floats_header: bool,
    /// macOS puts the window's buttons there.
    pub window_buttons_at_left: bool,
    /// The first screen with sidebars has not been shown yet.
    pub sidebar_not_yet_shown: bool,
    pub touch: bool,
    /// The window itself keeps clear of the top while sidebars are beside the main area.
    pub window_keeps_clear_of_top: bool,
}

impl Default for Intent {
    fn default() -> Self {
        Self {
            has_sidebars: true,
            focus: false,
            sidebar_open: true,
            sidebar_width: SIDEBAR_WIDTH,
            explorer_open: false,
            explorer_width: EXPLORER_WIDTH,
            explorer_min_width: 0.,
            center_min_width: 0.,
            overlay: Overlay::None,
            floats_header: false,
            window_buttons_at_left: false,
            sidebar_not_yet_shown: false,
            touch: false,
            window_keeps_clear_of_top: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Beside the main area.
    Docked,
    /// Over the main area, or waiting outside to come over it.
    Over,
    Hidden,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub placement: Placement,
    pub width: f32,
    pub height: f32,
    /// What it has to keep clear itself.
    pub insets: Insets,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sidebar {
    pub region: Region,
    pub resizable: bool,
    /// The room for the row of buttons at the bottom, and the size of one.
    pub footer_width: f32,
    pub footer_control: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Center {
    pub region: Region,
    pub header: Header,
    /// With the part that the system covers.
    pub header_height: f32,
    pub header_floats: bool,
    pub tabs_width: f32,
    /// The actions of a workspace go into the system's bar instead of the header.
    pub actions_in_bar: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Header {
    /// A phone's: no row of tabs.
    Compact,
    Full,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Explorer {
    pub region: Region,
    pub visible: bool,
    pub min_width: f32,
    /// Itself and the main area together.
    pub row_width: f32,
    pub tabs_width: f32,
}

/// The top corners of the window that a region has, where the system may draw its buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Corners {
    pub left: bool,
    pub right: bool,
}

/// Who draws the button that opens and closes the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleOwner {
    Nobody,
    /// It stays next to the window's own buttons.
    Window,
    Content,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub compact: bool,
    pub sizing: Sizing,
    pub spine: Option<Spine>,
    pub overlay: Overlay,
    pub sidebar: Sidebar,
    pub center: Center,
    pub explorer: Explorer,
    pub sidebar_corners: Corners,
    pub center_corners: Corners,
    pub explorer_corners: Corners,
    pub toggle_owner: ToggleOwner,
}

impl Layout {
    pub(crate) fn footer(&self, has_usage_row: bool) -> Footer {
        let sidebar = &self.sidebar;
        Footer::new(sidebar.footer_width, sidebar.footer_control, has_usage_row)
    }
}

/// How wide the sidebar gets when somebody asks for this width.
pub fn sidebar_width(asked: f32, usable_width: f32) -> f32 {
    let most = SIDEBAR_WIDTHS.end.min(usable_width - MIN_BESIDE_SIDEBAR);
    asked.min(most).max(SIDEBAR_WIDTHS.start)
}

/// How wide the explorer gets when somebody asks for this width.
pub fn explorer_width(asked: f32, row_width: f32, min_width: f32) -> f32 {
    let least = min_width.max(MIN_EXPLORER_WIDTH);
    let most = if row_width > 0. {
        (row_width - MIN_WORKSPACE_WIDTH).max(MIN_EXPLORER_WIDTH)
    } else {
        asked.max(least)
    };
    asked.min(most).max(least.min(most))
}

/// Divides the window.
pub fn arrange(viewport: &Viewport, intent: &Intent) -> Layout {
    let compact = viewport.is_compact();
    let wide = !compact;
    let safe_area = viewport.safe_area;
    // The window keeps clear of its sides itself then.
    let clear_sides = wide || viewport.has_bar_at_end;
    let clear_top = wide && intent.window_keeps_clear_of_top;
    let usable_width = if clear_sides {
        viewport.usable_width()
    } else {
        viewport.width
    };
    let top = if clear_top { 0. } else { safe_area.top };
    let row_height = if clear_top {
        (viewport.height - safe_area.top).max(0.)
    } else {
        viewport.height
    };
    let sizing = if compact || intent.touch {
        Sizing::Touch
    } else {
        Sizing::Pointer
    };

    let spine = if wide { viewport.spine() } else { None };
    let explorer_docked = wide && intent.has_sidebars && !intent.focus && intent.explorer_open;
    let explorer_min_width = intent.explorer_min_width.max(MIN_EXPLORER_WIDTH);

    let docked_width = spine.map_or_else(
        || sidebar_width(intent.sidebar_width, usable_width),
        |spine| spine.sidebar,
    );
    let needed_beside = if explorer_docked {
        (MIN_WORKSPACE_WIDTH + explorer_min_width).max(intent.center_min_width)
    } else {
        intent.center_min_width
    };
    let fits = usable_width - docked_width >= needed_beside;
    let sidebar_docked = wide
        && intent.has_sidebars
        && !intent.focus
        && !intent.sidebar_not_yet_shown
        && (spine.is_some() || (intent.sidebar_open && fits));

    let sidebar_placement = match () {
        () if !intent.has_sidebars => Placement::Hidden,
        () if compact => Placement::Over,
        () if intent.focus => Placement::Hidden,
        () if sidebar_docked => Placement::Docked,
        () => Placement::Over,
    };
    let explorer_placement = match () {
        () if !intent.has_sidebars => Placement::Hidden,
        () if explorer_docked => Placement::Docked,
        () if compact => Placement::Over,
        () => Placement::Hidden,
    };

    let sidebar_width = if wide { docked_width } else { viewport.width };
    let row_width = spine.map_or_else(
        || (usable_width - if sidebar_docked { sidebar_width } else { 0. }).max(0.),
        |spine| spine.content,
    );
    let explorer_width = if explorer_docked {
        explorer_width(intent.explorer_width, row_width, explorer_min_width)
    } else if compact {
        viewport.width
    } else {
        0.
    };
    let center_width = (row_width - if explorer_docked { explorer_width } else { 0. }).max(0.);

    let overlay = match (intent.overlay, sidebar_placement, explorer_placement) {
        (Overlay::Sidebar, Placement::Over, _) => Overlay::Sidebar,
        (Overlay::Explorer, _, Placement::Over) => Overlay::Explorer,
        _ => Overlay::None,
    };

    let docked_insets = Insets {
        top,
        bottom: safe_area.bottom,
        ..Insets::default()
    };
    let sidebar_insets = match sidebar_placement {
        Placement::Hidden => Insets::default(),
        Placement::Docked => docked_insets,
        Placement::Over => Insets {
            right: if wide { 0. } else { safe_area.right },
            ..safe_area
        },
    };
    let sides = |insets: Insets| Insets {
        left: if clear_sides { 0. } else { insets.left },
        right: if clear_sides { 0. } else { insets.right },
        ..insets
    };
    let explorer_insets = match explorer_placement {
        Placement::Hidden => Insets::default(),
        Placement::Docked => docked_insets,
        Placement::Over => sides(safe_area),
    };
    let height = |placement| match placement {
        Placement::Docked => row_height,
        Placement::Over | Placement::Hidden => viewport.height,
    };

    let sidebar_corners = Corners {
        left: sidebar_docked && intent.window_buttons_at_left,
        right: false,
    };
    let explorer_corners = Corners {
        left: false,
        right: explorer_docked,
    };
    let (covered_left, covered_right) = viewport.covered_corners();

    let header = if compact || center_width < COMPACT_CONTENT_WIDTH {
        Header::Compact
    } else {
        Header::Full
    };
    let header_as_titlebar =
        viewport.top_band.is_some() || (wide && intent.window_buttons_at_left && !intent.focus);
    let header_height = top
        + if header == Header::Compact && !header_as_titlebar {
            HEADER_TOP_PADDING + compact_header(viewport.font_scale)
        } else if intent.touch {
            Sizing::Touch.bar()
        } else {
            Sizing::Pointer.bar()
        };
    let covered_tabs = if intent.focus && wide {
        covered_left + covered_right
    } else {
        0.
    };

    let border = if wide && spine.is_none() { 1. } else { 0. };
    Layout {
        compact,
        sizing,
        spine,
        overlay,
        sidebar: Sidebar {
            resizable: sidebar_docked && spine.is_none(),
            footer_width: (sidebar_width - sidebar_insets.left - sidebar_insets.right - border)
                .max(0.),
            footer_control: sizing.toolbar_control(),
            region: Region {
                placement: sidebar_placement,
                width: sidebar_width,
                height: height(sidebar_placement),
                insets: sidebar_insets,
            },
        },
        center: Center {
            region: Region {
                placement: Placement::Docked,
                width: center_width,
                height: row_height,
                insets: sides(Insets { top, ..safe_area }),
            },
            header,
            header_height,
            header_floats: compact && intent.floats_header,
            tabs_width: (center_width - covered_tabs).max(0.),
            actions_in_bar: viewport.has_bar_at_end,
        },
        explorer: Explorer {
            visible: explorer_docked || overlay == Overlay::Explorer,
            min_width: explorer_min_width,
            row_width,
            tabs_width: (explorer_width - if explorer_docked { covered_right } else { 0. }).max(0.),
            region: Region {
                placement: explorer_placement,
                width: explorer_width,
                height: height(explorer_placement),
                insets: explorer_insets,
            },
        },
        sidebar_corners,
        center_corners: Corners {
            left: !sidebar_corners.left,
            right: !explorer_docked,
        },
        explorer_corners,
        toggle_owner: match () {
            () if !intent.has_sidebars => ToggleOwner::Nobody,
            () if compact => ToggleOwner::Content,
            () if intent.focus => ToggleOwner::Nobody,
            () if intent.window_buttons_at_left => ToggleOwner::Window,
            () => ToggleOwner::Content,
        },
    }
}

/// A phone's header grows with the user's text, but never shrinks.
fn compact_header(font_scale: f32) -> f32 {
    const TITLE: f32 = 28.;
    const REST: f32 = 28.;
    (REST + TITLE * font_scale.max(1.)).ceil()
}
