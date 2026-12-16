use serde::{Deserialize, Serialize};
use std::path::Path;

/// Supported programming and markup languages in Oxide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguageId {
    Rust,
    JavaScript,
    TypeScript,
    Tsx,
    Python,
    Go,
    Json,
    Markdown,
    PlainText,
}

impl LanguageId {
    /// Detect a language from a file path's extension or filename.
    pub fn from_path(path: &Path) -> Self {
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            match ext.to_ascii_lowercase().as_str() {
                "rs" => Self::Rust,
                "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
                "ts" | "mts" | "cts" => Self::TypeScript,
                "tsx" => Self::Tsx,
                "py" | "pyi" | "pyw" => Self::Python,
                "go" => Self::Go,
                "json" | "jsonc" => Self::Json,
                "md" | "markdown" | "mdx" => Self::Markdown,
                _ => Self::PlainText,
            }
        } else {
            Self::PlainText
        }
    }

    /// Standard LSP `languageId` string.
    pub fn lsp_id(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::JavaScript => "javascript",
            Self::TypeScript => "typescript",
            Self::Tsx => "typescriptreact",
            Self::Python => "python",
            Self::Go => "go",
            Self::Json => "json",
            Self::Markdown => "markdown",
            Self::PlainText => "plaintext",
        }
    }

    /// Human-readable display name shown in the status bar.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Tsx => "TypeScript JSX",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::Json => "JSON",
            Self::Markdown => "Markdown",
            Self::PlainText => "Plain Text",
        }
    }

    /// Single-line comment token for toggle-comment commands.
    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::Rust | Self::JavaScript | Self::TypeScript | Self::Tsx | Self::Go => Some("//"),
            Self::Python => Some("#"),
            Self::Json | Self::Markdown | Self::PlainText => None,
        }
    }

    /// Default indentation width in spaces for this language.
    pub fn default_tab_size(self) -> usize {
        match self {
            Self::JavaScript | Self::TypeScript | Self::Tsx | Self::Json | Self::Markdown => 2,
            Self::Rust | Self::Python | Self::Go | Self::PlainText => 4,
        }
    }

    /// All languages that have syntax and/or LSP support.
    pub fn all() -> &'static [LanguageId] {
        &[
            Self::Rust,
            Self::JavaScript,
            Self::TypeScript,
            Self::Tsx,
            Self::Python,
            Self::Go,
            Self::Json,
            Self::Markdown,
            Self::PlainText,
        ]
    }
}

impl std::fmt::Display for LanguageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.display_name())
    }
}
