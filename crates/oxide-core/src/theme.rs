use serde::{Deserialize, Serialize};

/// Hex-encoded color (0xRRGGBBAA) for serialization and theme presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorHex(pub u32);

impl ColorHex {
    pub const fn rgb(hex: u32) -> Self {
        Self((hex << 8) | 0xFF)
    }

    pub const fn rgba(hex: u32) -> Self {
        Self(hex)
    }

    pub fn to_rgba_f32(self) -> (f32, f32, f32, f32) {
        let r = ((self.0 >> 24) & 0xFF) as f32 / 255.0;
        let g = ((self.0 >> 16) & 0xFF) as f32 / 255.0;
        let b = ((self.0 >> 8) & 0xFF) as f32 / 255.0;
        let a = (self.0 & 0xFF) as f32 / 255.0;
        (r, g, b, a)
    }

    pub fn rgb_u32(self) -> u32 {
        self.0 >> 8
    }

    pub fn alpha_f32(self) -> f32 {
        (self.0 & 0xFF) as f32 / 255.0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeColors {
    pub background: ColorHex,
    pub surface: ColorHex,
    pub elevated_surface: ColorHex,
    pub editor_background: ColorHex,
    pub editor_gutter: ColorHex,
    pub editor_active_line: ColorHex,
    pub editor_selection: ColorHex,
    pub editor_match_highlight: ColorHex,
    pub border: ColorHex,
    pub border_focused: ColorHex,
    pub text: ColorHex,
    pub text_muted: ColorHex,
    pub text_subtle: ColorHex,
    pub accent: ColorHex,
    pub accent_muted: ColorHex,
    pub status_bar_bg: ColorHex,
    pub status_bar_fg: ColorHex,
    pub tab_active_bg: ColorHex,
    pub tab_inactive_bg: ColorHex,
    pub hover_bg: ColorHex,
    pub error: ColorHex,
    pub warning: ColorHex,
    pub info: ColorHex,
    pub hint: ColorHex,
    pub git_added: ColorHex,
    pub git_modified: ColorHex,
    pub git_deleted: ColorHex,
    pub cursor: ColorHex,
    pub terminal_bg: ColorHex,
    pub terminal_fg: ColorHex,
    #[serde(default = "default_dark_ansi_palette")]
    pub terminal_palette: [ColorHex; 16],
}

fn default_dark_ansi_palette() -> [ColorHex; 16] {
    [
        ColorHex::rgb(0x1E222A),
        ColorHex::rgb(0xE06C75),
        ColorHex::rgb(0x98C379),
        ColorHex::rgb(0xE5C07B),
        ColorHex::rgb(0x61AFEF),
        ColorHex::rgb(0xC678DD),
        ColorHex::rgb(0x56B6C2),
        ColorHex::rgb(0xABB2BF),
        ColorHex::rgb(0x5C6370),
        ColorHex::rgb(0xF7768E),
        ColorHex::rgb(0xA6E3A1),
        ColorHex::rgb(0xF9E2AF),
        ColorHex::rgb(0x89B4FA),
        ColorHex::rgb(0xCBA6F7),
        ColorHex::rgb(0x94E2D5),
        ColorHex::rgb(0xFFFFFF),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyntaxTheme {
    pub keyword: ColorHex,
    pub function: ColorHex,
    pub type_name: ColorHex,
    pub string: ColorHex,
    pub number: ColorHex,
    pub comment: ColorHex,
    pub variable: ColorHex,
    pub property: ColorHex,
    pub operator: ColorHex,
    pub punctuation: ColorHex,
    pub constant: ColorHex,
    pub attribute: ColorHex,
    pub tag: ColorHex,
    pub heading: ColorHex,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub is_dark: bool,
    pub colors: ThemeColors,
    pub syntax: SyntaxTheme,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePalette {
    OxideDark,
    TokyoNight,
    CatppuccinMocha,
    GruvboxDark,
    Nord,
    OxideLight,
}

impl ThemePalette {
    pub const ALL: &'static [ThemePalette] = &[
        Self::OxideDark,
        Self::TokyoNight,
        Self::CatppuccinMocha,
        Self::GruvboxDark,
        Self::Nord,
        Self::OxideLight,
    ];

    pub fn by_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "tokyo night" | "tokyonight" | "tokyo-night" => Self::TokyoNight,
            "catppuccin mocha" | "catppuccin" | "catppuccin-mocha" => Self::CatppuccinMocha,
            "gruvbox dark" | "gruvbox" | "gruvbox-dark" => Self::GruvboxDark,
            "nord" => Self::Nord,
            "oxide light" | "light" | "oxide-light" => Self::OxideLight,
            _ => Self::OxideDark,
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn build(self) -> Theme {
        match self {
            Self::OxideDark => Theme::oxide_dark(),
            Self::TokyoNight => Theme::tokyo_night(),
            Self::CatppuccinMocha => Theme::catppuccin_mocha(),
            Self::GruvboxDark => Theme::gruvbox_dark(),
            Self::Nord => Theme::nord(),
            Self::OxideLight => Theme::oxide_light(),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::oxide_dark()
    }
}

impl Theme {
    /// Default dark theme inspired by Zed One Dark & Catppuccin Mocha.
    pub fn oxide_dark() -> Self {
        Self {
            name: "Oxide Dark".into(),
            is_dark: true,
            colors: ThemeColors {
                background: ColorHex::rgb(0x14171D),
                surface: ColorHex::rgb(0x1A1E26),
                elevated_surface: ColorHex::rgb(0x222733),
                editor_background: ColorHex::rgb(0x161920),
                editor_gutter: ColorHex::rgb(0x161920),
                editor_active_line: ColorHex::rgba(0x252B37AA),
                editor_selection: ColorHex::rgba(0x3B5B8C66),
                editor_match_highlight: ColorHex::rgba(0xE5C07B44),
                border: ColorHex::rgb(0x282E3A),
                border_focused: ColorHex::rgb(0x528BFF),
                text: ColorHex::rgb(0xDCE3EC),
                text_muted: ColorHex::rgb(0x8B95A7),
                text_subtle: ColorHex::rgb(0x5A6374),
                accent: ColorHex::rgb(0x61AFEF),
                accent_muted: ColorHex::rgba(0x61AFEF33),
                status_bar_bg: ColorHex::rgb(0x12151B),
                status_bar_fg: ColorHex::rgb(0xAEB8C9),
                tab_active_bg: ColorHex::rgb(0x161920),
                tab_inactive_bg: ColorHex::rgb(0x1B1F27),
                hover_bg: ColorHex::rgba(0x2C3342AA),
                error: ColorHex::rgb(0xE06C75),
                warning: ColorHex::rgb(0xE5C07B),
                info: ColorHex::rgb(0x61AFEF),
                hint: ColorHex::rgb(0x56B6C2),
                git_added: ColorHex::rgb(0x98C379),
                git_modified: ColorHex::rgb(0xE5C07B),
                git_deleted: ColorHex::rgb(0xE06C75),
                cursor: ColorHex::rgb(0x61AFEF),
                terminal_bg: ColorHex::rgb(0x12151A),
                terminal_fg: ColorHex::rgb(0xD8DEE9),
                terminal_palette: default_dark_ansi_palette(),
            },
            syntax: SyntaxTheme {
                keyword: ColorHex::rgb(0xC678DD),
                function: ColorHex::rgb(0x61AFEF),
                type_name: ColorHex::rgb(0xE5C07B),
                string: ColorHex::rgb(0x98C379),
                number: ColorHex::rgb(0xD19A66),
                comment: ColorHex::rgb(0x636D83),
                variable: ColorHex::rgb(0xDCE3EC),
                property: ColorHex::rgb(0xE06C75),
                operator: ColorHex::rgb(0x56B6C2),
                punctuation: ColorHex::rgb(0x8B95A7),
                constant: ColorHex::rgb(0xD19A66),
                attribute: ColorHex::rgb(0xE5C07B),
                tag: ColorHex::rgb(0xE06C75),
                heading: ColorHex::rgb(0x61AFEF),
            },
        }
    }

    pub fn tokyo_night() -> Self {
        Self {
            name: "Tokyo Night".into(),
            is_dark: true,
            colors: ThemeColors {
                background: ColorHex::rgb(0x16161E),
                surface: ColorHex::rgb(0x1A1B26),
                elevated_surface: ColorHex::rgb(0x24283B),
                editor_background: ColorHex::rgb(0x1A1B26),
                editor_gutter: ColorHex::rgb(0x1A1B26),
                editor_active_line: ColorHex::rgba(0x292E42AA),
                editor_selection: ColorHex::rgba(0x33467C88),
                editor_match_highlight: ColorHex::rgba(0xE0AF6844),
                border: ColorHex::rgb(0x292E42),
                border_focused: ColorHex::rgb(0x7AA2F7),
                text: ColorHex::rgb(0xC0CAF5),
                text_muted: ColorHex::rgb(0x787C99),
                text_subtle: ColorHex::rgb(0x565F89),
                accent: ColorHex::rgb(0x7AA2F7),
                accent_muted: ColorHex::rgba(0x7AA2F733),
                status_bar_bg: ColorHex::rgb(0x16161E),
                status_bar_fg: ColorHex::rgb(0xA9B1D6),
                tab_active_bg: ColorHex::rgb(0x1A1B26),
                tab_inactive_bg: ColorHex::rgb(0x16161E),
                hover_bg: ColorHex::rgba(0x292E42AA),
                error: ColorHex::rgb(0xF7768E),
                warning: ColorHex::rgb(0xE0AF68),
                info: ColorHex::rgb(0x7AA2F7),
                hint: ColorHex::rgb(0x1ABC9C),
                git_added: ColorHex::rgb(0x9ECE6A),
                git_modified: ColorHex::rgb(0xE0AF68),
                git_deleted: ColorHex::rgb(0xF7768E),
                cursor: ColorHex::rgb(0xC0CAF5),
                terminal_bg: ColorHex::rgb(0x15161E),
                terminal_fg: ColorHex::rgb(0xC0CAF5),
                terminal_palette: [
                    ColorHex::rgb(0x15161E),
                    ColorHex::rgb(0xF7768E),
                    ColorHex::rgb(0x9ECE6A),
                    ColorHex::rgb(0xE0AF68),
                    ColorHex::rgb(0x7AA2F7),
                    ColorHex::rgb(0xBB9AF7),
                    ColorHex::rgb(0x7DCFFF),
                    ColorHex::rgb(0xA9B1D6),
                    ColorHex::rgb(0x414868),
                    ColorHex::rgb(0xF7768E),
                    ColorHex::rgb(0x9ECE6A),
                    ColorHex::rgb(0xE0AF68),
                    ColorHex::rgb(0x7AA2F7),
                    ColorHex::rgb(0xBB9AF7),
                    ColorHex::rgb(0x7DCFFF),
                    ColorHex::rgb(0xC0CAF5),
                ],
            },
            syntax: SyntaxTheme {
                keyword: ColorHex::rgb(0xBB9AF7),
                function: ColorHex::rgb(0x7AA2F7),
                type_name: ColorHex::rgb(0x2AC3DE),
                string: ColorHex::rgb(0x9ECE6A),
                number: ColorHex::rgb(0xFF9E64),
                comment: ColorHex::rgb(0x565F89),
                variable: ColorHex::rgb(0xC0CAF5),
                property: ColorHex::rgb(0x73DACA),
                operator: ColorHex::rgb(0x89DDFF),
                punctuation: ColorHex::rgb(0x89DDFF),
                constant: ColorHex::rgb(0xFF9E64),
                attribute: ColorHex::rgb(0xE0AF68),
                tag: ColorHex::rgb(0xF7768E),
                heading: ColorHex::rgb(0x7AA2F7),
            },
        }
    }

    pub fn oxide_light() -> Self {
        Self {
            name: "Oxide Light".into(),
            is_dark: false,
            colors: ThemeColors {
                background: ColorHex::rgb(0xF3F4F6),
                surface: ColorHex::rgb(0xF9FAFB),
                elevated_surface: ColorHex::rgb(0xFFFFFF),
                editor_background: ColorHex::rgb(0xFFFFFF),
                editor_gutter: ColorHex::rgb(0xF8F9FA),
                editor_active_line: ColorHex::rgba(0xEBF1FA99),
                editor_selection: ColorHex::rgba(0xB4D5FE99),
                editor_match_highlight: ColorHex::rgba(0xFDE68A88),
                border: ColorHex::rgb(0xE2E6EC),
                border_focused: ColorHex::rgb(0x2563EB),
                text: ColorHex::rgb(0x1F2937),
                text_muted: ColorHex::rgb(0x6B7280),
                text_subtle: ColorHex::rgb(0x9CA3AF),
                accent: ColorHex::rgb(0x2563EB),
                accent_muted: ColorHex::rgba(0x2563EB22),
                status_bar_bg: ColorHex::rgb(0xE5E7EB),
                status_bar_fg: ColorHex::rgb(0x374151),
                tab_active_bg: ColorHex::rgb(0xFFFFFF),
                tab_inactive_bg: ColorHex::rgb(0xF3F4F6),
                hover_bg: ColorHex::rgba(0xE5E7EB88),
                error: ColorHex::rgb(0xDC2626),
                warning: ColorHex::rgb(0xD97706),
                info: ColorHex::rgb(0x2563EB),
                hint: ColorHex::rgb(0x0D9488),
                git_added: ColorHex::rgb(0x16A34A),
                git_modified: ColorHex::rgb(0xD97706),
                git_deleted: ColorHex::rgb(0xDC2626),
                cursor: ColorHex::rgb(0x2563EB),
                terminal_bg: ColorHex::rgb(0xF8FAFC),
                terminal_fg: ColorHex::rgb(0x1E293B),
                terminal_palette: [
                    ColorHex::rgb(0x1E293B),
                    ColorHex::rgb(0xDC2626),
                    ColorHex::rgb(0x15803D),
                    ColorHex::rgb(0xB45309),
                    ColorHex::rgb(0x2563EB),
                    ColorHex::rgb(0x7C3AED),
                    ColorHex::rgb(0x0E7490),
                    ColorHex::rgb(0x475569),
                    ColorHex::rgb(0x64748B),
                    ColorHex::rgb(0xEF4444),
                    ColorHex::rgb(0x16A34A),
                    ColorHex::rgb(0xD97706),
                    ColorHex::rgb(0x3B82F6),
                    ColorHex::rgb(0x9333EA),
                    ColorHex::rgb(0x0891B2),
                    ColorHex::rgb(0x0F172A),
                ],
            },
            syntax: SyntaxTheme {
                keyword: ColorHex::rgb(0x9333EA),
                function: ColorHex::rgb(0x2563EB),
                type_name: ColorHex::rgb(0xB45309),
                string: ColorHex::rgb(0x15803D),
                number: ColorHex::rgb(0xC2410C),
                comment: ColorHex::rgb(0x9CA3AF),
                variable: ColorHex::rgb(0x1F2937),
                property: ColorHex::rgb(0xBE123C),
                operator: ColorHex::rgb(0x0E7490),
                punctuation: ColorHex::rgb(0x6B7280),
                constant: ColorHex::rgb(0xC2410C),
                attribute: ColorHex::rgb(0xB45309),
                tag: ColorHex::rgb(0xDC2626),
                heading: ColorHex::rgb(0x2563EB),
            },
        }
    }

    pub fn catppuccin_mocha() -> Self {
        Self {
            name: "Catppuccin Mocha".into(),
            is_dark: true,
            colors: ThemeColors {
                background: ColorHex::rgb(0x11111B),
                surface: ColorHex::rgb(0x181825),
                elevated_surface: ColorHex::rgb(0x242436),
                editor_background: ColorHex::rgb(0x1E1E2E),
                editor_gutter: ColorHex::rgb(0x1E1E2E),
                editor_active_line: ColorHex::rgba(0x31324499),
                editor_selection: ColorHex::rgba(0x585B7088),
                editor_match_highlight: ColorHex::rgba(0xF9E2AF44),
                border: ColorHex::rgb(0x313244),
                border_focused: ColorHex::rgb(0xCBA6F7),
                text: ColorHex::rgb(0xCDD6F4),
                text_muted: ColorHex::rgb(0xA6ADC8),
                text_subtle: ColorHex::rgb(0x6C7086),
                accent: ColorHex::rgb(0xCBA6F7),
                accent_muted: ColorHex::rgba(0xCBA6F733),
                status_bar_bg: ColorHex::rgb(0x11111B),
                status_bar_fg: ColorHex::rgb(0xBAC2DE),
                tab_active_bg: ColorHex::rgb(0x1E1E2E),
                tab_inactive_bg: ColorHex::rgb(0x181825),
                hover_bg: ColorHex::rgba(0x313244AA),
                error: ColorHex::rgb(0xF38BA8),
                warning: ColorHex::rgb(0xF9E2AF),
                info: ColorHex::rgb(0x89B4FA),
                hint: ColorHex::rgb(0x94E2D5),
                git_added: ColorHex::rgb(0xA6E3A1),
                git_modified: ColorHex::rgb(0xF9E2AF),
                git_deleted: ColorHex::rgb(0xF38BA8),
                cursor: ColorHex::rgb(0xF5E0DC),
                terminal_bg: ColorHex::rgb(0x11111B),
                terminal_fg: ColorHex::rgb(0xCDD6F4),
                terminal_palette: [
                    ColorHex::rgb(0x45475A),
                    ColorHex::rgb(0xF38BA8),
                    ColorHex::rgb(0xA6E3A1),
                    ColorHex::rgb(0xF9E2AF),
                    ColorHex::rgb(0x89B4FA),
                    ColorHex::rgb(0xF5C2E7),
                    ColorHex::rgb(0x94E2D5),
                    ColorHex::rgb(0xBAC2DE),
                    ColorHex::rgb(0x585B70),
                    ColorHex::rgb(0xF38BA8),
                    ColorHex::rgb(0xA6E3A1),
                    ColorHex::rgb(0xF9E2AF),
                    ColorHex::rgb(0x89B4FA),
                    ColorHex::rgb(0xF5C2E7),
                    ColorHex::rgb(0x94E2D5),
                    ColorHex::rgb(0xA6ADC8),
                ],
            },
            syntax: SyntaxTheme {
                keyword: ColorHex::rgb(0xCBA6F7),
                function: ColorHex::rgb(0x89B4FA),
                type_name: ColorHex::rgb(0xF9E2AF),
                string: ColorHex::rgb(0xA6E3A1),
                number: ColorHex::rgb(0xFAB387),
                comment: ColorHex::rgb(0x6C7086),
                variable: ColorHex::rgb(0xCDD6F4),
                property: ColorHex::rgb(0x89DCEB),
                operator: ColorHex::rgb(0x94E2D5),
                punctuation: ColorHex::rgb(0x9399B2),
                constant: ColorHex::rgb(0xFAB387),
                attribute: ColorHex::rgb(0xF9E2AF),
                tag: ColorHex::rgb(0xF38BA8),
                heading: ColorHex::rgb(0x89B4FA),
            },
        }
    }

    pub fn gruvbox_dark() -> Self {
        Self {
            name: "Gruvbox Dark".into(),
            is_dark: true,
            colors: ThemeColors {
                background: ColorHex::rgb(0x1D2021),
                surface: ColorHex::rgb(0x282828),
                elevated_surface: ColorHex::rgb(0x32302F),
                editor_background: ColorHex::rgb(0x282828),
                editor_gutter: ColorHex::rgb(0x282828),
                editor_active_line: ColorHex::rgba(0x3C3836AA),
                editor_selection: ColorHex::rgba(0x504945AA),
                editor_match_highlight: ColorHex::rgba(0xFABD2F44),
                border: ColorHex::rgb(0x3C3836),
                border_focused: ColorHex::rgb(0xFE8019),
                text: ColorHex::rgb(0xEBDBB2),
                text_muted: ColorHex::rgb(0xBDAE93),
                text_subtle: ColorHex::rgb(0x928374),
                accent: ColorHex::rgb(0xFE8019),
                accent_muted: ColorHex::rgba(0xFE801933),
                status_bar_bg: ColorHex::rgb(0x1D2021),
                status_bar_fg: ColorHex::rgb(0xD5C4A1),
                tab_active_bg: ColorHex::rgb(0x282828),
                tab_inactive_bg: ColorHex::rgb(0x1D2021),
                hover_bg: ColorHex::rgba(0x3C3836AA),
                error: ColorHex::rgb(0xFB4934),
                warning: ColorHex::rgb(0xFABD2F),
                info: ColorHex::rgb(0x83A598),
                hint: ColorHex::rgb(0x8EC07C),
                git_added: ColorHex::rgb(0xB8BB26),
                git_modified: ColorHex::rgb(0xFABD2F),
                git_deleted: ColorHex::rgb(0xFB4934),
                cursor: ColorHex::rgb(0xFE8019),
                terminal_bg: ColorHex::rgb(0x1D2021),
                terminal_fg: ColorHex::rgb(0xEBDBB2),
                terminal_palette: [
                    ColorHex::rgb(0x282828),
                    ColorHex::rgb(0xCC241D),
                    ColorHex::rgb(0x98971A),
                    ColorHex::rgb(0xD79921),
                    ColorHex::rgb(0x458588),
                    ColorHex::rgb(0xB16286),
                    ColorHex::rgb(0x689D6A),
                    ColorHex::rgb(0xA89984),
                    ColorHex::rgb(0x928374),
                    ColorHex::rgb(0xFB4934),
                    ColorHex::rgb(0xB8BB26),
                    ColorHex::rgb(0xFABD2F),
                    ColorHex::rgb(0x83A598),
                    ColorHex::rgb(0xD3869B),
                    ColorHex::rgb(0x8EC07C),
                    ColorHex::rgb(0xEBDBB2),
                ],
            },
            syntax: SyntaxTheme {
                keyword: ColorHex::rgb(0xFB4934),
                function: ColorHex::rgb(0xB8BB26),
                type_name: ColorHex::rgb(0xFABD2F),
                string: ColorHex::rgb(0xB8BB26),
                number: ColorHex::rgb(0xD3869B),
                comment: ColorHex::rgb(0x928374),
                variable: ColorHex::rgb(0xEBDBB2),
                property: ColorHex::rgb(0x83A598),
                operator: ColorHex::rgb(0xFE8019),
                punctuation: ColorHex::rgb(0xA89984),
                constant: ColorHex::rgb(0xD3869B),
                attribute: ColorHex::rgb(0x8EC07C),
                tag: ColorHex::rgb(0xFB4934),
                heading: ColorHex::rgb(0xFE8019),
            },
        }
    }

    pub fn nord() -> Self {
        Self {
            name: "Nord".into(),
            is_dark: true,
            colors: ThemeColors {
                background: ColorHex::rgb(0x242933),
                surface: ColorHex::rgb(0x2E3440),
                elevated_surface: ColorHex::rgb(0x3B4252),
                editor_background: ColorHex::rgb(0x2E3440),
                editor_gutter: ColorHex::rgb(0x2E3440),
                editor_active_line: ColorHex::rgba(0x3B4252AA),
                editor_selection: ColorHex::rgba(0x4C566AAA),
                editor_match_highlight: ColorHex::rgba(0xEBCB8B44),
                border: ColorHex::rgb(0x3B4252),
                border_focused: ColorHex::rgb(0x88C0D0),
                text: ColorHex::rgb(0xECEFF4),
                text_muted: ColorHex::rgb(0xD8DEE9),
                text_subtle: ColorHex::rgb(0x7B88A1),
                accent: ColorHex::rgb(0x88C0D0),
                accent_muted: ColorHex::rgba(0x88C0D033),
                status_bar_bg: ColorHex::rgb(0x242933),
                status_bar_fg: ColorHex::rgb(0xD8DEE9),
                tab_active_bg: ColorHex::rgb(0x2E3440),
                tab_inactive_bg: ColorHex::rgb(0x242933),
                hover_bg: ColorHex::rgba(0x434C5EAA),
                error: ColorHex::rgb(0xBF616A),
                warning: ColorHex::rgb(0xEBCB8B),
                info: ColorHex::rgb(0x81A1C1),
                hint: ColorHex::rgb(0x8FBCBB),
                git_added: ColorHex::rgb(0xA3BE8C),
                git_modified: ColorHex::rgb(0xEBCB8B),
                git_deleted: ColorHex::rgb(0xBF616A),
                cursor: ColorHex::rgb(0x88C0D0),
                terminal_bg: ColorHex::rgb(0x242933),
                terminal_fg: ColorHex::rgb(0xECEFF4),
                terminal_palette: [
                    ColorHex::rgb(0x3B4252),
                    ColorHex::rgb(0xBF616A),
                    ColorHex::rgb(0xA3BE8C),
                    ColorHex::rgb(0xEBCB8B),
                    ColorHex::rgb(0x81A1C1),
                    ColorHex::rgb(0xB48EAD),
                    ColorHex::rgb(0x88C0D0),
                    ColorHex::rgb(0xE5E9F0),
                    ColorHex::rgb(0x4C566A),
                    ColorHex::rgb(0xBF616A),
                    ColorHex::rgb(0xA3BE8C),
                    ColorHex::rgb(0xEBCB8B),
                    ColorHex::rgb(0x81A1C1),
                    ColorHex::rgb(0xB48EAD),
                    ColorHex::rgb(0x8FBCBB),
                    ColorHex::rgb(0xECEFF4),
                ],
            },
            syntax: SyntaxTheme {
                keyword: ColorHex::rgb(0x81A1C1),
                function: ColorHex::rgb(0x88C0D0),
                type_name: ColorHex::rgb(0x8FBCBB),
                string: ColorHex::rgb(0xA3BE8C),
                number: ColorHex::rgb(0xB48EAD),
                comment: ColorHex::rgb(0x616E88),
                variable: ColorHex::rgb(0xD8DEE9),
                property: ColorHex::rgb(0x88C0D0),
                operator: ColorHex::rgb(0x81A1C1),
                punctuation: ColorHex::rgb(0xECEFF4),
                constant: ColorHex::rgb(0xB48EAD),
                attribute: ColorHex::rgb(0xD08770),
                tag: ColorHex::rgb(0x81A1C1),
                heading: ColorHex::rgb(0x88C0D0),
            },
        }
    }

    pub fn all_presets() -> Vec<Theme> {
        ThemePalette::ALL.iter().map(|p| p.build()).collect()
    }
}
