use crate::language::LanguageId;
use anyhow::Result;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorConfig {
    pub font_family: String,
    pub font_size: f32,
    pub line_height: f32,
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub show_line_numbers: bool,
    pub inline_error_lens: bool,
    pub highlight_active_line: bool,
    pub auto_indent: bool,
    pub format_on_save: bool,
    #[serde(default = "default_true")]
    pub show_minimap: bool,
    #[serde(default = "default_true")]
    pub git_gutter_diff: bool,
    #[serde(default = "default_true")]
    pub git_blame_inline: bool,
    #[serde(default = "default_true")]
    pub auto_close_pairs: bool,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            font_family: "JetBrains Mono".into(),
            font_size: 13.5,
            line_height: 21.0,
            tab_size: 4,
            insert_spaces: true,
            show_line_numbers: true,
            inline_error_lens: true,
            highlight_active_line: true,
            auto_indent: true,
            format_on_save: false,
            show_minimap: true,
            git_gutter_diff: true,
            git_blame_inline: true,
            auto_close_pairs: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerminalConfig {
    pub shell: Option<String>,
    pub font_family: String,
    pub font_size: f32,
    pub scrollback_lines: usize,
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            shell: None,
            font_family: "JetBrains Mono".into(),
            font_size: 13.0,
            scrollback_lines: 2000,
        }
    }
}

/// Configuration for spawning an external Language Server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspServerConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub initialization_options: Option<serde_json::Value>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// Top-level persistent JSON settings (`settings.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub theme: String,
    pub ui_font_family: String,
    pub ui_font_size: f32,
    #[serde(default = "default_true")]
    pub animations_enabled: bool,
    pub editor: EditorConfig,
    pub terminal: TerminalConfig,
    pub language_servers: HashMap<LanguageId, LspServerConfig>,
    #[serde(default)]
    pub recent_workspaces: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut language_servers = HashMap::new();
        language_servers.insert(
            LanguageId::Rust,
            LspServerConfig {
                command: "rust-analyzer".into(),
                args: vec![],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );
        language_servers.insert(
            LanguageId::TypeScript,
            LspServerConfig {
                command: "typescript-language-server".into(),
                args: vec!["--stdio".into()],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );
        language_servers.insert(
            LanguageId::Tsx,
            LspServerConfig {
                command: "typescript-language-server".into(),
                args: vec!["--stdio".into()],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );
        language_servers.insert(
            LanguageId::JavaScript,
            LspServerConfig {
                command: "typescript-language-server".into(),
                args: vec!["--stdio".into()],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );
        language_servers.insert(
            LanguageId::Python,
            LspServerConfig {
                command: "pyright-langserver".into(),
                args: vec!["--stdio".into()],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );
        language_servers.insert(
            LanguageId::Go,
            LspServerConfig {
                command: "gopls".into(),
                args: vec!["serve".into()],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );
        language_servers.insert(
            LanguageId::Json,
            LspServerConfig {
                command: "vscode-json-language-server".into(),
                args: vec!["--stdio".into()],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );
        language_servers.insert(
            LanguageId::Markdown,
            LspServerConfig {
                command: "marksman".into(),
                args: vec!["server".into()],
                env: HashMap::new(),
                initialization_options: None,
                enabled: true,
            },
        );

        Self {
            theme: "Oxide Dark".into(),
            ui_font_family: "Inter".into(),
            ui_font_size: 13.0,
            animations_enabled: true,
            editor: EditorConfig::default(),
            terminal: TerminalConfig::default(),
            language_servers,
            recent_workspaces: Vec::new(),
        }
    }
}

impl Settings {
    /// Platform-native configuration directory (XDG on Linux, Application Support on macOS, AppData on Windows).
    pub fn config_path() -> Option<PathBuf> {
        ProjectDirs::from("dev", "oxide", "Oxide").map(|dirs| dirs.config_dir().join("settings.json"))
    }

    /// Load settings from disk, falling back cleanly to defaults if missing or invalid.
    pub fn load_or_default() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        Self::load_from(&path).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let settings: Self = serde_json::from_str(&raw)?;
        Ok(settings)
    }

    /// Persist settings to the platform config file as pretty-printed JSON.
    pub fn save(&self) -> Result<PathBuf> {
        let path = Self::config_path()
            .ok_or_else(|| anyhow::anyhow!("Could not resolve Oxide config directory"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, json)?;
        Ok(path)
    }

    pub fn record_workspace(&mut self, path: PathBuf) {
        self.recent_workspaces.retain(|p| p != &path);
        self.recent_workspaces.insert(0, path);
        self.recent_workspaces.truncate(12);
    }
}
