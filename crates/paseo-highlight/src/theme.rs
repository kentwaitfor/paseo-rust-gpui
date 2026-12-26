use std::fmt;

use crate::Style;

/// A color without transparency.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb(pub u32);

/// Writes `#rrggbb`.
impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

impl fmt::Debug for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rgb({self})")
    }
}

/// Whether the app around the code is light or dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Appearance {
    Light,
    Dark,
}

/// A set of colors for code, which people choose apart from the app's own theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    Github,
    Catppuccin,
    Dracula,
    TokyoNight,
    #[default]
    One,
    Nord,
    Gruvbox,
    Solarized,
}

impl Theme {
    pub const ALL: [Self; 8] = [
        Self::Github,
        Self::Catppuccin,
        Self::Dracula,
        Self::TokyoNight,
        Self::One,
        Self::Nord,
        Self::Gruvbox,
        Self::Solarized,
    ];

    /// The name in Paseo's settings.
    pub fn id(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Catppuccin => "catppuccin",
            Self::Dracula => "dracula",
            Self::TokyoNight => "tokyo-night",
            Self::One => "one",
            Self::Nord => "nord",
            Self::Gruvbox => "gruvbox",
            Self::Solarized => "solarized",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|theme| theme.id() == id)
    }

    /// The name that people see.
    pub fn label(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Catppuccin => "Catppuccin",
            Self::Dracula => "Dracula",
            Self::TokyoNight => "Tokyo Night",
            Self::One => "One",
            Self::Nord => "Nord",
            Self::Gruvbox => "Gruvbox",
            Self::Solarized => "Solarized",
        }
    }

    /// The colors to use in a light or dark app. Dracula has only dark ones.
    pub fn colors(self, appearance: Appearance) -> &'static Colors {
        let (light, dark) = match self {
            Self::Github => (&GITHUB_LIGHT, &GITHUB_DARK),
            Self::Catppuccin => (&CATPPUCCIN_LATTE, &CATPPUCCIN_MOCHA),
            Self::Dracula => (&DRACULA, &DRACULA),
            Self::TokyoNight => (&TOKYO_DAY, &TOKYO_NIGHT),
            Self::One => (&ONE_LIGHT, &ONE_DARK),
            Self::Nord => (&NORD_LIGHT, &NORD_DARK),
            Self::Gruvbox => (&GRUVBOX_LIGHT, &GRUVBOX_DARK),
            Self::Solarized => (&SOLARIZED_LIGHT, &SOLARIZED_DARK),
        };
        match appearance {
            Appearance::Light => light,
            Appearance::Dark => dark,
        }
    }
}

/// A color for every style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colors {
    keyword: Rgb,
    comment: Rgb,
    string: Rgb,
    number: Rgb,
    literal: Rgb,
    function: Rgb,
    definition: Rgb,
    class: Rgb,
    types: Rgb,
    tag: Rgb,
    attribute: Rgb,
    property: Rgb,
    variable: Rgb,
    operator: Rgb,
    punctuation: Rgb,
    regexp: Rgb,
    escape: Rgb,
    meta: Rgb,
    heading: Rgb,
    link: Rgb,
    diff_addition: Rgb,
    diff_deletion: Rgb,
}

impl Colors {
    pub fn of(&self, style: Style) -> Rgb {
        match style {
            Style::Keyword => self.keyword,
            Style::Comment => self.comment,
            Style::String => self.string,
            Style::Number => self.number,
            Style::Literal => self.literal,
            Style::Function => self.function,
            Style::Definition => self.definition,
            Style::Class => self.class,
            Style::Type => self.types,
            Style::Tag => self.tag,
            Style::Attribute => self.attribute,
            Style::Property => self.property,
            Style::Variable => self.variable,
            Style::Operator => self.operator,
            Style::Punctuation => self.punctuation,
            Style::Regexp => self.regexp,
            Style::Escape => self.escape,
            Style::Meta => self.meta,
            Style::Heading => self.heading,
            Style::Link => self.link,
            Style::DiffAddition => self.diff_addition,
            Style::DiffDeletion => self.diff_deletion,
        }
    }
}

/// The few colors that all themes but GitHub's are made of.
struct Roles {
    base: u32,
    keyword: u32,
    comment: u32,
    string: u32,
    number: u32,
    function: u32,
    types: u32,
    tag: u32,
    attribute: u32,
    operator: u32,
    diff_addition: u32,
    diff_deletion: u32,
}

impl Roles {
    const fn colors(self) -> Colors {
        Colors {
            keyword: Rgb(self.keyword),
            comment: Rgb(self.comment),
            string: Rgb(self.string),
            number: Rgb(self.number),
            literal: Rgb(self.number),
            function: Rgb(self.function),
            definition: Rgb(self.function),
            class: Rgb(self.types),
            types: Rgb(self.types),
            tag: Rgb(self.tag),
            attribute: Rgb(self.attribute),
            property: Rgb(self.attribute),
            variable: Rgb(self.base),
            operator: Rgb(self.operator),
            punctuation: Rgb(self.base),
            regexp: Rgb(self.string),
            escape: Rgb(self.number),
            meta: Rgb(self.comment),
            heading: Rgb(self.function),
            link: Rgb(self.string),
            diff_addition: Rgb(self.diff_addition),
            diff_deletion: Rgb(self.diff_deletion),
        }
    }
}

static GITHUB_LIGHT: Colors = Colors {
    keyword: Rgb(0xcf222e),
    comment: Rgb(0x6e7781),
    string: Rgb(0x0a3069),
    number: Rgb(0x0550ae),
    literal: Rgb(0x0550ae),
    function: Rgb(0x8250df),
    definition: Rgb(0x8250df),
    class: Rgb(0x953800),
    types: Rgb(0xcf222e),
    tag: Rgb(0x116329),
    attribute: Rgb(0x0550ae),
    property: Rgb(0x0550ae),
    variable: Rgb(0x24292f),
    operator: Rgb(0x0550ae),
    punctuation: Rgb(0x24292f),
    regexp: Rgb(0x0a3069),
    escape: Rgb(0x0550ae),
    meta: Rgb(0x6e7781),
    heading: Rgb(0x0550ae),
    link: Rgb(0x0a3069),
    diff_addition: Rgb(0x1a7f37),
    diff_deletion: Rgb(0xcf222e),
};

static GITHUB_DARK: Colors = Colors {
    keyword: Rgb(0xff7b72),
    comment: Rgb(0x8b949e),
    string: Rgb(0xa5d6ff),
    number: Rgb(0x79c0ff),
    literal: Rgb(0x79c0ff),
    function: Rgb(0xd2a8ff),
    definition: Rgb(0xd2a8ff),
    class: Rgb(0xffa657),
    types: Rgb(0xff7b72),
    tag: Rgb(0x7ee787),
    attribute: Rgb(0x79c0ff),
    property: Rgb(0x79c0ff),
    variable: Rgb(0xc9d1d9),
    operator: Rgb(0x79c0ff),
    punctuation: Rgb(0xc9d1d9),
    regexp: Rgb(0xa5d6ff),
    escape: Rgb(0x79c0ff),
    meta: Rgb(0x8b949e),
    heading: Rgb(0x79c0ff),
    link: Rgb(0xa5d6ff),
    diff_addition: Rgb(0x3fb950),
    diff_deletion: Rgb(0xf85149),
};

static CATPPUCCIN_LATTE: Colors = Roles {
    base: 0x4c4f69,
    keyword: 0x8839ef,
    comment: 0x8c8fa1,
    string: 0x40a02b,
    number: 0xfe640b,
    function: 0x1e66f5,
    types: 0xdf8e1d,
    tag: 0x8839ef,
    attribute: 0xdf8e1d,
    operator: 0x04a5e5,
    diff_addition: 0x348921,
    diff_deletion: 0xd20f39,
}
.colors();

static CATPPUCCIN_MOCHA: Colors = Roles {
    base: 0xcdd6f4,
    keyword: 0xcba6f7,
    comment: 0x9399b2,
    string: 0xa6e3a1,
    number: 0xfab387,
    function: 0x89b4fa,
    types: 0xf9e2af,
    tag: 0xcba6f7,
    attribute: 0xf9e2af,
    operator: 0x89dceb,
    diff_addition: 0xa6e3a1,
    diff_deletion: 0xe78284,
}
.colors();

static DRACULA: Colors = Roles {
    base: 0xf8f8f2,
    keyword: 0xff79c6,
    comment: 0x6272a4,
    string: 0xf1fa8c,
    number: 0xbd93f9,
    function: 0x50fa7b,
    types: 0x8be9fd,
    tag: 0xff79c6,
    attribute: 0x50fa7b,
    operator: 0xff79c6,
    diff_addition: 0x50fa7b,
    diff_deletion: 0xff5555,
}
.colors();

static TOKYO_DAY: Colors = Roles {
    base: 0x3760bf,
    keyword: 0x9854f1,
    comment: 0x848cb5,
    string: 0x587539,
    number: 0xb15c00,
    function: 0x2e7de9,
    types: 0x007197,
    tag: 0xf52a65,
    attribute: 0x8c6c3e,
    operator: 0x006a83,
    diff_addition: 0x4a6b2b,
    diff_deletion: 0xd91c54,
}
.colors();

static TOKYO_NIGHT: Colors = Roles {
    base: 0xc0caf5,
    keyword: 0xbb9af7,
    comment: 0x565f89,
    string: 0x9ece6a,
    number: 0xff9e64,
    function: 0x7aa2f7,
    types: 0x2ac3de,
    tag: 0xf7768e,
    attribute: 0xe0af68,
    operator: 0x89ddff,
    diff_addition: 0x9ece6a,
    diff_deletion: 0xf7768e,
}
.colors();

static ONE_LIGHT: Colors = Roles {
    base: 0x383a42,
    keyword: 0xa626a4,
    comment: 0xa0a1a7,
    string: 0x50a14f,
    number: 0x986801,
    function: 0x4078f2,
    types: 0xc18401,
    tag: 0xe45649,
    attribute: 0x986801,
    operator: 0x0184bc,
    diff_addition: 0x348233,
    diff_deletion: 0xd63b2f,
}
.colors();

static ONE_DARK: Colors = Roles {
    base: 0xabb2bf,
    keyword: 0xc678dd,
    comment: 0x5c6370,
    string: 0x98c379,
    number: 0xd19a66,
    function: 0x61afef,
    types: 0xe5c07b,
    tag: 0xe06c75,
    attribute: 0xd19a66,
    operator: 0x56b6c2,
    diff_addition: 0x98c379,
    diff_deletion: 0xe06c75,
}
.colors();

static NORD_LIGHT: Colors = Roles {
    base: 0x2e3440,
    keyword: 0x5e81ac,
    comment: 0x6b7280,
    string: 0x4f6f3a,
    number: 0x8f5e91,
    function: 0x2e6f8e,
    types: 0x3b7f87,
    tag: 0x5e81ac,
    attribute: 0x8f5e91,
    operator: 0x5e81ac,
    diff_addition: 0x4f6f3a,
    diff_deletion: 0xb54953,
}
.colors();

static NORD_DARK: Colors = Roles {
    base: 0xd8dee9,
    keyword: 0x81a1c1,
    comment: 0x616e88,
    string: 0xa3be8c,
    number: 0xb48ead,
    function: 0x88c0d0,
    types: 0x8fbcbb,
    tag: 0x81a1c1,
    attribute: 0x8fbcbb,
    operator: 0x81a1c1,
    diff_addition: 0xa3be8c,
    diff_deletion: 0xbf616a,
}
.colors();

static GRUVBOX_LIGHT: Colors = Roles {
    base: 0x3c3836,
    keyword: 0x9d0006,
    comment: 0x928374,
    string: 0x79740e,
    number: 0x8f3f71,
    function: 0x427b58,
    types: 0xb57614,
    tag: 0x076678,
    attribute: 0xb57614,
    operator: 0xaf3a03,
    diff_addition: 0x79740e,
    diff_deletion: 0x9d0006,
}
.colors();

static GRUVBOX_DARK: Colors = Roles {
    base: 0xebdbb2,
    keyword: 0xfb4934,
    comment: 0x928374,
    string: 0xb8bb26,
    number: 0xd3869b,
    function: 0x8ec07c,
    types: 0xfabd2f,
    tag: 0x83a598,
    attribute: 0xfabd2f,
    operator: 0xfe8019,
    diff_addition: 0xb8bb26,
    diff_deletion: 0xfb4934,
}
.colors();

static SOLARIZED_LIGHT: Colors = Roles {
    base: 0x657b83,
    keyword: 0x859900,
    comment: 0x93a1a1,
    string: 0x2aa198,
    number: 0xd33682,
    function: 0x268bd2,
    types: 0xb58900,
    tag: 0x268bd2,
    attribute: 0xb58900,
    operator: 0x859900,
    diff_addition: 0x6c7c00,
    diff_deletion: 0xdc322f,
}
.colors();

static SOLARIZED_DARK: Colors = Roles {
    base: 0x839496,
    keyword: 0x859900,
    comment: 0x586e75,
    string: 0x2aa198,
    number: 0xd33682,
    function: 0x268bd2,
    types: 0xb58900,
    tag: 0x268bd2,
    attribute: 0xb58900,
    operator: 0x859900,
    diff_addition: 0x859900,
    diff_deletion: 0xdc322f,
}
.colors();
