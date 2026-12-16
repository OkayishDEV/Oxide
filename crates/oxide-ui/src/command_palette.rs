use crate::motion::{modal_exit_anim, modal_spring_anim, spring_overshoot, stagger_progress};
use crate::theme::GpuiTheme;
use gpui::{
    Animation, AnimationExt, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight,
    IntoElement, KeyDownEvent, MouseButton, Window, div, prelude::*, px,
};
use oxide_core::LanguageId;
use oxide_editor::DocumentSymbolEntry;
use oxide_fs::{FileMatch, search_workspace_files};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Commands,
    QuickOpen,
    OpenFolder,
    SaveAs,
    SelectLanguage,
    Symbols,
    GotoLine,
}

#[derive(Debug, Clone)]
pub enum PaletteCommand {
    NewFile,
    SaveFile,
    SaveFileAs,
    SplitRight,
    SplitDown,
    ToggleSidebar,
    ToggleBottomPanel,
    ToggleZenMode,
    ToggleMinimap,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    SelectLanguage,
    FocusSearch,
    FocusTerminal,
    NewTerminal,
    FocusProblems,
    GotoSymbol,
    GotoLine,
    FormatDocument,
    GotoDefinition,
    FindReferences,
    CodeAction,
    ToggleFind,
    FoldAll,
    UnfoldAll,
    CycleTheme,
    ToggleAnimations,
    OpenSettings,
    SaveSettings,
    OpenFolderPrompt,
    RunTask(usize),
}

#[derive(Debug, Clone)]
pub struct CommandEntry {
    pub title: String,
    pub shortcut: String,
    pub command: PaletteCommand,
}

#[derive(Debug, Clone)]
pub enum PaletteEvent {
    RunCommand(PaletteCommand),
    OpenFile(PathBuf),
    OpenFolder(PathBuf),
    SaveAs(PathBuf),
    SelectLanguage(LanguageId),
    JumpToLine { line: usize, col: usize },
    Close,
}

/// Modal Command Palette (`Ctrl/Cmd+Shift+P`), Quick Open (`Ctrl/Cmd+P`), Go to Symbol (`Ctrl/Cmd+Shift+O`),
/// Go to Line (`Ctrl/Cmd+G`), and Open Folder prompt.
pub struct CommandPaletteView {
    pub visible: bool,
    closing: bool,
    pub mode: PaletteMode,
    pub query: String,
    pub selected: usize,
    workspace_root: PathBuf,
    commands: Vec<CommandEntry>,
    filtered_commands: Vec<CommandEntry>,
    filtered_files: Vec<FileMatch>,
    symbols: Vec<DocumentSymbolEntry>,
    filtered_symbols: Vec<DocumentSymbolEntry>,
    filtered_languages: Vec<LanguageId>,
    animations_enabled: bool,
    open_anim_gen: usize,
    focus_handle: FocusHandle,
    theme: GpuiTheme,
}

impl EventEmitter<PaletteEvent> for CommandPaletteView {}

impl Focusable for CommandPaletteView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl CommandPaletteView {
    pub fn new(
        workspace_root: PathBuf,
        animations_enabled: bool,
        theme: GpuiTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            visible: false,
            closing: false,
            mode: PaletteMode::Commands,
            query: String::new(),
            selected: 0,
            workspace_root,
            commands: default_commands(),
            filtered_commands: Vec::new(),
            filtered_files: Vec::new(),
            symbols: Vec::new(),
            filtered_symbols: Vec::new(),
            filtered_languages: Vec::new(),
            animations_enabled,
            open_anim_gen: 0,
            focus_handle: cx.focus_handle(),
            theme,
        };
        view.refresh_items();
        view
    }

    pub fn set_animations_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.animations_enabled = enabled;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: GpuiTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn set_workspace(&mut self, root: PathBuf, task_labels: &[String]) {
        self.workspace_root = root;
        self.commands = default_commands();
        for (idx, label) in task_labels.iter().enumerate() {
            self.commands.push(CommandEntry {
                title: format!("Tasks: Run {label}"),
                shortcut: String::new(),
                command: PaletteCommand::RunTask(idx),
            });
        }
        self.refresh_items();
    }

    pub fn open_symbols(
        &mut self,
        symbols: Vec<DocumentSymbolEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.symbols = symbols;
        self.open(PaletteMode::Symbols, window, cx);
    }

    pub fn open(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        self.visible = true;
        self.closing = false;
        self.mode = mode;
        self.open_anim_gen = self.open_anim_gen.wrapping_add(1);
        self.query = if mode == PaletteMode::OpenFolder {
            self.workspace_root.display().to_string()
        } else if mode == PaletteMode::SaveAs {
            format!("{}/", self.workspace_root.display())
        } else {
            String::new()
        };
        self.selected = 0;
        self.refresh_items();
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if !self.visible || self.closing {
            return;
        }
        if !self.animations_enabled {
            self.visible = false;
            self.closing = false;
            cx.notify();
            return;
        }
        self.closing = true;
        self.open_anim_gen = self.open_anim_gen.wrapping_add(1);
        let expected_gen = self.open_anim_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(165))
                .await;
            let _ = this.update(cx, |palette, cx| {
                if palette.closing && palette.open_anim_gen == expected_gen {
                    palette.visible = false;
                    palette.closing = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn refresh_items(&mut self) {
        let q = self.query.to_ascii_lowercase();
        match self.mode {
            PaletteMode::Commands => {
                self.filtered_commands = self
                    .commands
                    .iter()
                    .filter(|c| q.is_empty() || c.title.to_ascii_lowercase().contains(&q))
                    .cloned()
                    .collect();
            }
            PaletteMode::QuickOpen => {
                self.filtered_files = search_workspace_files(&self.workspace_root, &self.query, 40);
            }
            PaletteMode::Symbols => {
                self.filtered_symbols = self
                    .symbols
                    .iter()
                    .filter(|s| q.is_empty() || s.name.to_ascii_lowercase().contains(&q))
                    .cloned()
                    .collect();
            }
            PaletteMode::SelectLanguage => {
                let all = [
                    LanguageId::Rust,
                    LanguageId::TypeScript,
                    LanguageId::Tsx,
                    LanguageId::JavaScript,
                    LanguageId::Python,
                    LanguageId::Go,
                    LanguageId::Json,
                    LanguageId::Markdown,
                    LanguageId::PlainText,
                ];
                self.filtered_languages = all
                    .into_iter()
                    .filter(|l| q.is_empty() || l.display_name().to_ascii_lowercase().contains(&q))
                    .collect();
            }
            PaletteMode::OpenFolder | PaletteMode::SaveAs | PaletteMode::GotoLine => {}
        }
        self.selected = 0;
    }

    fn item_count(&self) -> usize {
        match self.mode {
            PaletteMode::Commands => self.filtered_commands.len(),
            PaletteMode::QuickOpen => self.filtered_files.len(),
            PaletteMode::Symbols => self.filtered_symbols.len(),
            PaletteMode::SelectLanguage => self.filtered_languages.len(),
            PaletteMode::OpenFolder | PaletteMode::SaveAs | PaletteMode::GotoLine => 0,
        }
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        match self.mode {
            PaletteMode::Commands => {
                if let Some(entry) = self.filtered_commands.get(self.selected).cloned() {
                    self.visible = false;
                    self.closing = false;
                    cx.emit(PaletteEvent::RunCommand(entry.command));
                }
            }
            PaletteMode::QuickOpen => {
                if let Some(file) = self.filtered_files.get(self.selected).cloned() {
                    self.visible = false;
                    self.closing = false;
                    cx.emit(PaletteEvent::OpenFile(file.path));
                }
            }
            PaletteMode::Symbols => {
                if let Some(sym) = self.filtered_symbols.get(self.selected).cloned() {
                    self.visible = false;
                    self.closing = false;
                    cx.emit(PaletteEvent::JumpToLine {
                        line: sym.line,
                        col: sym.col,
                    });
                }
            }
            PaletteMode::SelectLanguage => {
                if let Some(&lang) = self.filtered_languages.get(self.selected) {
                    self.visible = false;
                    self.closing = false;
                    cx.emit(PaletteEvent::SelectLanguage(lang));
                }
            }
            PaletteMode::GotoLine => {
                let raw = self.query.trim().trim_start_matches(':');
                let mut parts = raw.split(':');
                if let Some(line_num) = parts.next().and_then(|s| s.parse::<usize>().ok()) {
                    let col_num = parts
                        .next()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(1);
                    self.visible = false;
                    self.closing = false;
                    cx.emit(PaletteEvent::JumpToLine {
                        line: line_num.saturating_sub(1),
                        col: col_num.saturating_sub(1),
                    });
                }
            }
            PaletteMode::SaveAs => {
                let raw = self.query.trim();
                if !raw.is_empty() && !raw.ends_with('/') {
                    let p = PathBuf::from(raw);
                    let target = if p.is_absolute() {
                        p
                    } else {
                        self.workspace_root.join(p)
                    };
                    self.visible = false;
                    self.closing = false;
                    cx.emit(PaletteEvent::SaveAs(target));
                }
            }
            PaletteMode::OpenFolder => {
                let candidate = PathBuf::from(self.query.trim());
                if candidate.is_dir() {
                    self.visible = false;
                    self.closing = false;
                    cx.emit(PaletteEvent::OpenFolder(candidate));
                }
            }
        }
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        match key {
            "escape" => {
                self.close(cx);
                cx.emit(PaletteEvent::Close);
            }
            "enter" => self.confirm(cx),
            "down" => {
                let n = self.item_count();
                if n > 0 {
                    self.selected = (self.selected + 1) % n;
                    cx.notify();
                }
            }
            "up" => {
                let n = self.item_count();
                if n > 0 {
                    self.selected = self.selected.checked_sub(1).unwrap_or(n - 1);
                    cx.notify();
                }
            }
            "backspace" => {
                self.query.pop();
                self.refresh_items();
                cx.notify();
            }
            _ => {
                if !mods.control && !mods.platform && !mods.alt {
                    if let Some(ch) = &event.keystroke.key_char {
                        if !ch.chars().all(|c| c.is_control()) {
                            self.query.push_str(ch);
                            self.refresh_items();
                            cx.notify();
                        }
                    }
                }
            }
        }
    }
}

fn default_commands() -> Vec<CommandEntry> {
    vec![
        CommandEntry {
            title: "File: New Untitled File".into(),
            shortcut: "Ctrl/Cmd+N".into(),
            command: PaletteCommand::NewFile,
        },
        CommandEntry {
            title: "File: Save Active File".into(),
            shortcut: "Ctrl/Cmd+S".into(),
            command: PaletteCommand::SaveFile,
        },
        CommandEntry {
            title: "File: Save As…".into(),
            shortcut: "Ctrl/Cmd+Shift+S".into(),
            command: PaletteCommand::SaveFileAs,
        },
        CommandEntry {
            title: "Workspace: Open Folder…".into(),
            shortcut: "".into(),
            command: PaletteCommand::OpenFolderPrompt,
        },
        CommandEntry {
            title: "View: Toggle Zen Mode (Distraction-Free)".into(),
            shortcut: "F11".into(),
            command: PaletteCommand::ToggleZenMode,
        },
        CommandEntry {
            title: "View: Toggle Code Minimap".into(),
            shortcut: "".into(),
            command: PaletteCommand::ToggleMinimap,
        },
        CommandEntry {
            title: "View: Zoom In Editor Font".into(),
            shortcut: "Ctrl/Cmd+=".into(),
            command: PaletteCommand::ZoomIn,
        },
        CommandEntry {
            title: "View: Zoom Out Editor Font".into(),
            shortcut: "Ctrl/Cmd+-".into(),
            command: PaletteCommand::ZoomOut,
        },
        CommandEntry {
            title: "View: Reset Editor Zoom".into(),
            shortcut: "Ctrl/Cmd+0".into(),
            command: PaletteCommand::ResetZoom,
        },
        CommandEntry {
            title: "Editor: Change Language Mode…".into(),
            shortcut: "".into(),
            command: PaletteCommand::SelectLanguage,
        },
        CommandEntry {
            title: "View: Split Editor Right".into(),
            shortcut: "Ctrl/Cmd+\\".into(),
            command: PaletteCommand::SplitRight,
        },
        CommandEntry {
            title: "View: Split Editor Down".into(),
            shortcut: "Ctrl/Cmd+Shift+\\".into(),
            command: PaletteCommand::SplitDown,
        },
        CommandEntry {
            title: "View: Toggle Sidebar".into(),
            shortcut: "Ctrl/Cmd+B".into(),
            command: PaletteCommand::ToggleSidebar,
        },
        CommandEntry {
            title: "View: Toggle Bottom Panel".into(),
            shortcut: "Ctrl/Cmd+J".into(),
            command: PaletteCommand::ToggleBottomPanel,
        },
        CommandEntry {
            title: "Search: Find in Workspace Files".into(),
            shortcut: "Ctrl/Cmd+Shift+F".into(),
            command: PaletteCommand::FocusSearch,
        },
        CommandEntry {
            title: "Terminal: Focus Integrated Terminal".into(),
            shortcut: "Ctrl+`".into(),
            command: PaletteCommand::FocusTerminal,
        },
        CommandEntry {
            title: "Terminal: Create New Terminal".into(),
            shortcut: "".into(),
            command: PaletteCommand::NewTerminal,
        },
        CommandEntry {
            title: "Problems: Focus Diagnostics Panel".into(),
            shortcut: "Ctrl/Cmd+Shift+M".into(),
            command: PaletteCommand::FocusProblems,
        },
        CommandEntry {
            title: "Go: Go to Symbol in Editor…".into(),
            shortcut: "Ctrl/Cmd+Shift+O".into(),
            command: PaletteCommand::GotoSymbol,
        },
        CommandEntry {
            title: "Go: Go to Line…".into(),
            shortcut: "Ctrl/Cmd+G".into(),
            command: PaletteCommand::GotoLine,
        },
        CommandEntry {
            title: "Editor: Find & Replace".into(),
            shortcut: "Ctrl/Cmd+F".into(),
            command: PaletteCommand::ToggleFind,
        },
        CommandEntry {
            title: "Editor: Fold All Code Blocks".into(),
            shortcut: "".into(),
            command: PaletteCommand::FoldAll,
        },
        CommandEntry {
            title: "Editor: Unfold All Code Blocks".into(),
            shortcut: "Ctrl/Cmd+Shift+]".into(),
            command: PaletteCommand::UnfoldAll,
        },
        CommandEntry {
            title: "LSP: Format Document".into(),
            shortcut: "Alt+Shift+F".into(),
            command: PaletteCommand::FormatDocument,
        },
        CommandEntry {
            title: "LSP: Go to Definition".into(),
            shortcut: "F12".into(),
            command: PaletteCommand::GotoDefinition,
        },
        CommandEntry {
            title: "LSP: Find All References".into(),
            shortcut: "Shift+F12".into(),
            command: PaletteCommand::FindReferences,
        },
        CommandEntry {
            title: "LSP: Quick Fix / Code Action".into(),
            shortcut: "Ctrl/Cmd+.".into(),
            command: PaletteCommand::CodeAction,
        },
        CommandEntry {
            title: "Preferences: Cycle Color Theme (6 Built-in Themes)".into(),
            shortcut: "".into(),
            command: PaletteCommand::CycleTheme,
        },
        CommandEntry {
            title: "Preferences: Toggle UI Animations".into(),
            shortcut: "Ctrl/Cmd+Shift+A".into(),
            command: PaletteCommand::ToggleAnimations,
        },
        CommandEntry {
            title: "Preferences: Open Settings".into(),
            shortcut: "Ctrl/Cmd+,".into(),
            command: PaletteCommand::OpenSettings,
        },
        CommandEntry {
            title: "Preferences: Save Settings (settings.json)".into(),
            shortcut: "".into(),
            command: PaletteCommand::SaveSettings,
        },
    ]
}

impl Render for CommandPaletteView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }
        let theme = self.theme.clone();
        let placeholder = match self.mode {
            PaletteMode::Commands => "> Type a command…",
            PaletteMode::QuickOpen => "Search files in workspace…",
            PaletteMode::OpenFolder => "Enter folder path and press Enter…",
            PaletteMode::SaveAs => "Enter file path to save and press Enter…",
            PaletteMode::SelectLanguage => "Select language mode for active editor…",
            PaletteMode::Symbols => "@ Go to symbol in active file…",
            PaletteMode::GotoLine => ": Enter line number (or line:col) and press Enter…",
        };
        let animate = self.animations_enabled;
        let closing = self.closing;
        let anim_id = self.open_anim_gen;

        let card = div()
            .w(px(588.0))
            .max_h(px(440.0))
            .rounded(px(10.0))
            .bg(theme.elevated_surface)
            .border_1()
            .border_color(theme.border_focused)
            .flex()
            .flex_col()
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .px(px(16.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .text_size(px(14.0))
                    .text_color(if self.query.is_empty() {
                        theme.text_muted
                    } else {
                        theme.text
                    })
                    .child(if self.query.is_empty() {
                        placeholder.to_string()
                    } else {
                        self.query.clone()
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .p(px(6.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .overflow_hidden()
                    .map(|list| match self.mode {
                        PaletteMode::Commands => list.children(
                            self.filtered_commands
                                .iter()
                                .take(12)
                                .enumerate()
                                .map(|(idx, item)| {
                                    let selected = idx == self.selected;
                                    let row = div()
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .border_l_2()
                                        .border_color(if selected {
                                            theme.accent
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .bg(if selected {
                                            theme.accent_muted
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .text_size(px(12.5))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.selected = idx;
                                                this.confirm(cx);
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_color(theme.text)
                                                .child(item.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(theme.text_subtle)
                                                .child(item.shortcut.clone()),
                                        );
                                    if animate && !closing {
                                        row.with_animation(
                                            ("pal-cmd-row", anim_id.wrapping_mul(31).wrapping_add(idx)),
                                            Animation::new(Duration::from_millis(320)),
                                            move |el, delta| {
                                                let p = stagger_progress(delta, idx, 0.045);
                                                el.ml(px(-14.0 * (1.0 - p))).opacity(p)
                                            },
                                        )
                                        .into_any_element()
                                    } else {
                                        row.into_any_element()
                                    }
                                }),
                        ),
                        PaletteMode::QuickOpen => list.children(
                            self.filtered_files
                                .iter()
                                .take(12)
                                .enumerate()
                                .map(|(idx, file)| {
                                    let selected = idx == self.selected;
                                    let row = div()
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .border_l_2()
                                        .border_color(if selected {
                                            theme.accent
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .bg(if selected {
                                            theme.accent_muted
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .text_size(px(12.5))
                                        .text_color(theme.text)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.selected = idx;
                                                this.confirm(cx);
                                            }),
                                        )
                                        .child(file.relative.clone());
                                    if animate && !closing {
                                        row.with_animation(
                                            ("pal-file-row", anim_id.wrapping_mul(31).wrapping_add(idx)),
                                            Animation::new(Duration::from_millis(300)),
                                            move |el, delta| {
                                                let p = stagger_progress(delta, idx, 0.04);
                                                el.ml(px(-14.0 * (1.0 - p))).opacity(p)
                                            },
                                        )
                                        .into_any_element()
                                    } else {
                                        row.into_any_element()
                                    }
                                }),
                        ),
                        PaletteMode::Symbols => list.children(
                            self.filtered_symbols
                                .iter()
                                .take(14)
                                .enumerate()
                                .map(|(idx, sym)| {
                                    let selected = idx == self.selected;
                                    let badge = sym.kind.badge();
                                    let kind_label = sym.kind.label();
                                    let line_display = format!("Ln {}", sym.line + 1);
                                    let row = div()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .border_l_2()
                                        .border_color(if selected {
                                            theme.accent
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .bg(if selected {
                                            theme.accent_muted
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(12.5))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.selected = idx;
                                                this.confirm(cx);
                                            }),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .w(px(16.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(theme.accent)
                                                        .child(badge),
                                                )
                                                .child(
                                                    div()
                                                        .text_color(theme.text)
                                                        .child(sym.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_subtle)
                                                        .child(kind_label),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_muted)
                                                .child(line_display),
                                        );
                                    if animate && !closing {
                                        row.with_animation(
                                            ("pal-sym-row", anim_id.wrapping_mul(31).wrapping_add(idx)),
                                            Animation::new(Duration::from_millis(280)),
                                            move |el, delta| {
                                                let p = stagger_progress(delta, idx, 0.04);
                                                el.ml(px(-14.0 * (1.0 - p))).opacity(p)
                                            },
                                        )
                                        .into_any_element()
                                    } else {
                                        row.into_any_element()
                                    }
                                }),
                        ),
                        PaletteMode::SelectLanguage => list.children(
                            self.filtered_languages
                                .iter()
                                .enumerate()
                                .map(|(idx, &lang)| {
                                    let selected = idx == self.selected;
                                    div()
                                        .px(px(10.0))
                                        .py(px(6.0))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .border_l_2()
                                        .border_color(if selected {
                                            theme.accent
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .bg(if selected {
                                            theme.accent_muted
                                        } else {
                                            theme.elevated_surface
                                        })
                                        .flex()
                                        .flex_row()
                                        .justify_between()
                                        .text_size(px(12.5))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.selected = idx;
                                                this.confirm(cx);
                                            }),
                                        )
                                        .child(
                                            div()
                                                .text_color(theme.text)
                                                .child(lang.display_name()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(theme.text_subtle)
                                                .child(lang.lsp_id()),
                                        )
                                }),
                        ),
                        PaletteMode::SaveAs => list.child(
                            div()
                                .px(px(10.0))
                                .py(px(8.0))
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child("Enter a file path (relative to workspace or absolute) and press Enter to save"),
                        ),
                        PaletteMode::GotoLine => list.child(
                            div()
                                .px(px(10.0))
                                .py(px(8.0))
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child("Type a 1-based line number (e.g. 120 or 120:15) and press Enter"),
                        ),
                        PaletteMode::OpenFolder => list.child(
                            div()
                                .px(px(10.0))
                                .py(px(8.0))
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child(format!(
                                    "Valid directory: {}",
                                    Path::new(self.query.trim()).is_dir()
                                )),
                        ),
                    }),
            );

        let animated_card = if animate {
            if closing {
                card.with_animation(
                    ("palette-card-close", anim_id),
                    modal_exit_anim(),
                    |el, delta| {
                        let inv = 1.0 - delta;
                        el.mt(px(-18.0 * delta))
                            .w(px(556.0 + 32.0 * inv))
                            .opacity(inv)
                    },
                )
                .into_any_element()
            } else {
                card.with_animation(
                    ("palette-card-open", anim_id),
                    modal_spring_anim(),
                    |el, delta| {
                        let s = spring_overshoot(delta);
                        el.mt(px(-28.0 * (1.0 - s)))
                            .w(px(536.0 + 52.0 * s))
                            .opacity(delta.clamp(0.0, 1.0))
                    },
                )
                .into_any_element()
            }
        } else {
            card.into_any_element()
        };

        let backdrop = div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(px(58.0))
            .bg(gpui::rgba(0x00000077))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close(cx);
                    cx.emit(PaletteEvent::Close);
                }),
            )
            .child(animated_card);

        if animate {
            if closing {
                backdrop
                    .with_animation(
                        ("palette-bg-close", anim_id),
                        modal_exit_anim(),
                        |el, delta| el.opacity(1.0 - delta),
                    )
                    .into_any_element()
            } else {
                backdrop
                    .with_animation(
                        ("palette-bg-open", anim_id),
                        modal_spring_anim(),
                        |el, delta| el.opacity(delta.clamp(0.0, 1.0)),
                    )
                    .into_any_element()
            }
        } else {
            backdrop.into_any_element()
        }
    }
}
