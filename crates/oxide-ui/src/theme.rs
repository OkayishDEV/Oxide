use gpui::{Hsla, Rgba};
use oxide_core::theme::ColorHex;
use oxide_core::{Theme, ThemePalette};
use oxide_editor::HighlightScope;

#[inline]
pub fn hex_to_hsla(c: ColorHex) -> Hsla {
    let (r, g, b, a) = c.to_rgba_f32();
    Rgba { r, g, b, a }.into()
}

#[inline]
pub fn rgb_u32_to_hsla(rgb: u32) -> Hsla {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    Rgba { r, g, b, a: 1.0 }.into()
}

/// Resolved GPUI `Hsla` color palette derived from an `oxide_core::Theme`.
#[derive(Debug, Clone)]
pub struct GpuiTheme {
    pub raw: Theme,
    pub background: Hsla,
    pub surface: Hsla,
    pub elevated_surface: Hsla,
    pub editor_background: Hsla,
    pub editor_gutter: Hsla,
    pub editor_active_line: Hsla,
    pub editor_selection: Hsla,
    pub editor_match_highlight: Hsla,
    pub border: Hsla,
    pub border_focused: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub text_subtle: Hsla,
    pub accent: Hsla,
    pub accent_muted: Hsla,
    pub status_bar_bg: Hsla,
    pub status_bar_fg: Hsla,
    pub tab_active_bg: Hsla,
    pub tab_inactive_bg: Hsla,
    pub hover_bg: Hsla,
    pub error: Hsla,
    pub warning: Hsla,
    pub info: Hsla,
    pub hint: Hsla,
    pub git_added: Hsla,
    pub git_modified: Hsla,
    pub git_deleted: Hsla,
    pub cursor: Hsla,
    pub terminal_bg: Hsla,
    pub terminal_fg: Hsla,
    pub terminal_palette_u32: [u32; 16],
}

impl GpuiTheme {
    pub fn from_theme(theme: Theme) -> Self {
        let c = &theme.colors;
        Self {
            background: hex_to_hsla(c.background),
            surface: hex_to_hsla(c.surface),
            elevated_surface: hex_to_hsla(c.elevated_surface),
            editor_background: hex_to_hsla(c.editor_background),
            editor_gutter: hex_to_hsla(c.editor_gutter),
            editor_active_line: hex_to_hsla(c.editor_active_line),
            editor_selection: hex_to_hsla(c.editor_selection),
            editor_match_highlight: hex_to_hsla(c.editor_match_highlight),
            border: hex_to_hsla(c.border),
            border_focused: hex_to_hsla(c.border_focused),
            text: hex_to_hsla(c.text),
            text_muted: hex_to_hsla(c.text_muted),
            text_subtle: hex_to_hsla(c.text_subtle),
            accent: hex_to_hsla(c.accent),
            accent_muted: hex_to_hsla(c.accent_muted),
            status_bar_bg: hex_to_hsla(c.status_bar_bg),
            status_bar_fg: hex_to_hsla(c.status_bar_fg),
            tab_active_bg: hex_to_hsla(c.tab_active_bg),
            tab_inactive_bg: hex_to_hsla(c.tab_inactive_bg),
            hover_bg: hex_to_hsla(c.hover_bg),
            error: hex_to_hsla(c.error),
            warning: hex_to_hsla(c.warning),
            info: hex_to_hsla(c.info),
            hint: hex_to_hsla(c.hint),
            git_added: hex_to_hsla(c.git_added),
            git_modified: hex_to_hsla(c.git_modified),
            git_deleted: hex_to_hsla(c.git_deleted),
            cursor: hex_to_hsla(c.cursor),
            terminal_bg: hex_to_hsla(c.terminal_bg),
            terminal_fg: hex_to_hsla(c.terminal_fg),
            terminal_palette_u32: c.terminal_palette.map(|p| p.rgb_u32()),
            raw: theme,
        }
    }

    pub fn from_name(name: &str) -> Self {
        Self::from_theme(ThemePalette::by_name(name).build())
    }

    pub fn syntax_color(&self, scope: HighlightScope) -> Hsla {
        let s = &self.raw.syntax;
        hex_to_hsla(match scope {
            HighlightScope::Keyword => s.keyword,
            HighlightScope::Function => s.function,
            HighlightScope::TypeName => s.type_name,
            HighlightScope::String => s.string,
            HighlightScope::Number => s.number,
            HighlightScope::Comment => s.comment,
            HighlightScope::Variable => s.variable,
            HighlightScope::Property => s.property,
            HighlightScope::Operator => s.operator,
            HighlightScope::Punctuation => s.punctuation,
            HighlightScope::Constant => s.constant,
            HighlightScope::Attribute => s.attribute,
            HighlightScope::Tag => s.tag,
            HighlightScope::Heading => s.heading,
        })
    }
}
