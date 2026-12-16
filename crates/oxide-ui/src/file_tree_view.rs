use crate::motion::quick_slide_anim;
use crate::theme::GpuiTheme;
use gpui::{
    AnimationExt, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle,
    Hsla, IntoElement, KeyDownEvent, MouseButton, StyledText, UniformListScrollHandle, Window,
    div, prelude::*, px, uniform_list,
};
use oxide_core::{GitRepoStatus, GitStatusKind};
use oxide_editor::{DocumentSymbolEntry, SymbolKind};
use oxide_fs::{
    ContentMatch, FileMatch, FileTree, replace_in_workspace, search_workspace_content,
    search_workspace_files,
};
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarMode {
    Explorer,
    Search,
    Git,
    Outline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TreeInputMode {
    NewFile { parent_dir: PathBuf },
    NewFolder { parent_dir: PathBuf },
    Rename { target: PathBuf },
}

#[derive(Debug, Clone)]
pub enum SidebarEvent {
    OpenFile(PathBuf),
    OpenFileAt {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    JumpToSymbol {
        line: usize,
        col: usize,
    },
    StageFile(PathBuf),
    UnstageFile(PathBuf),
    StageAll,
    UnstageAll,
    DiscardFile(PathBuf),
    InspectDiff {
        path: PathBuf,
        staged: bool,
    },
    Commit(String),
    RefreshGit,
    FilesModifiedOnDisk(Vec<PathBuf>),
    StatusMessage(String),
}

/// Multi-mode sidebar view: Lazy File Tree Explorer (with CRUD + Git badges),
/// Full-Text Workspace Search, Git Source Control, and Live Document Symbol Outline.
pub struct SidebarView {
    pub mode: SidebarMode,
    pub tree: Option<FileTree>,
    pub selected_path: Option<PathBuf>,
    pending_delete: Option<PathBuf>,
    tree_input_mode: Option<TreeInputMode>,
    tree_input_text: String,
    pub git_status: GitRepoStatus,
    git_badge_map: HashMap<PathBuf, GitStatusKind>,
    pub git_diff_preview: Option<String>,
    pub commit_message: String,
    pub search_query: String,
    pub search_replace_query: String,
    pub search_focus_replace: bool,
    pub search_content_mode: bool,
    pub search_case_sensitive: bool,
    pub search_regex: bool,
    pub search_file_results: Vec<FileMatch>,
    pub search_content_results: Vec<ContentMatch>,
    pub outline_symbols: Vec<DocumentSymbolEntry>,
    pub outline_title: String,
    tree_scroll: UniformListScrollHandle,
    search_scroll: UniformListScrollHandle,
    animations_enabled: bool,
    mode_anim_gen: usize,
    focus_handle: FocusHandle,
    theme: GpuiTheme,
}

impl EventEmitter<SidebarEvent> for SidebarView {}

impl Focusable for SidebarView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SidebarView {
    pub fn new(
        root: &Path,
        animations_enabled: bool,
        theme: GpuiTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let tree = FileTree::open(root.to_path_buf()).ok();
        Self {
            mode: SidebarMode::Explorer,
            tree,
            selected_path: None,
            pending_delete: None,
            tree_input_mode: None,
            tree_input_text: String::new(),
            git_status: GitRepoStatus::default(),
            git_badge_map: HashMap::new(),
            git_diff_preview: None,
            commit_message: String::new(),
            search_query: String::new(),
            search_replace_query: String::new(),
            search_focus_replace: false,
            search_content_mode: true,
            search_case_sensitive: false,
            search_regex: false,
            search_file_results: Vec::new(),
            search_content_results: Vec::new(),
            outline_symbols: Vec::new(),
            outline_title: String::new(),
            tree_scroll: UniformListScrollHandle::new(),
            search_scroll: UniformListScrollHandle::new(),
            animations_enabled,
            mode_anim_gen: 0,
            focus_handle: cx.focus_handle(),
            theme,
        }
    }

    pub fn set_animations_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.animations_enabled = enabled;
        cx.notify();
    }

    pub fn set_root(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.tree = FileTree::open(root.to_path_buf()).ok();
        self.selected_path = None;
        self.tree_input_mode = None;
        self.search_file_results.clear();
        self.search_content_results.clear();
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: SidebarMode, cx: &mut Context<Self>) {
        if self.mode != mode {
            self.mode_anim_gen = self.mode_anim_gen.wrapping_add(1);
        }
        self.mode = mode;
        if mode == SidebarMode::Git {
            cx.emit(SidebarEvent::RefreshGit);
        }
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: GpuiTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn set_outline(
        &mut self,
        title: String,
        symbols: Vec<DocumentSymbolEntry>,
        cx: &mut Context<Self>,
    ) {
        self.outline_title = title;
        self.outline_symbols = symbols;
        cx.notify();
    }

    pub fn refresh_dir(&mut self, dir: &Path, cx: &mut Context<Self>) {
        if let Some(tree) = &mut self.tree {
            let _ = tree.refresh_directory(dir);
            cx.notify();
        }
    }

    pub fn set_git_status(&mut self, status: GitRepoStatus, cx: &mut Context<Self>) {
        let mut map = HashMap::new();
        if let Some(tree) = &self.tree {
            let root = tree.root_path();
            for f in &status.files {
                map.insert(root.join(&f.path), f.kind);
            }
        }
        self.git_badge_map = map;
        self.git_status = status;
        cx.notify();
    }

    pub fn set_diff_preview(&mut self, diff: Option<String>, cx: &mut Context<Self>) {
        self.git_diff_preview = diff;
        cx.notify();
    }

    fn run_search(&mut self) {
        let Some(tree) = &self.tree else { return };
        if self.search_content_mode {
            self.search_content_results = search_workspace_content(
                tree.root_path(),
                &self.search_query,
                self.search_case_sensitive,
                self.search_regex,
                200,
            );
        } else {
            self.search_file_results =
                search_workspace_files(tree.root_path(), &self.search_query, 120);
        }
    }

    fn target_parent_dir(&self) -> Option<PathBuf> {
        let root = self.tree.as_ref()?.root_path().to_path_buf();
        if let Some(sel) = &self.selected_path {
            if sel.is_dir() {
                Some(sel.clone())
            } else {
                Some(sel.parent().map(Path::to_path_buf).unwrap_or(root))
            }
        } else {
            Some(root)
        }
    }

    fn begin_new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent_dir) = self.target_parent_dir() {
            self.tree_input_mode = Some(TreeInputMode::NewFile { parent_dir });
            self.tree_input_text.clear();
            window.focus(&self.focus_handle);
            cx.notify();
        }
    }

    fn begin_new_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(parent_dir) = self.target_parent_dir() {
            self.tree_input_mode = Some(TreeInputMode::NewFolder { parent_dir });
            self.tree_input_text.clear();
            window.focus(&self.focus_handle);
            cx.notify();
        }
    }

    fn begin_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.selected_path.clone() {
            let initial = target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            self.tree_input_mode = Some(TreeInputMode::Rename { target });
            self.tree_input_text = initial;
            window.focus(&self.focus_handle);
            cx.notify();
        }
    }

    fn request_delete_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(target) = self.selected_path.clone() {
            self.pending_delete = Some(target);
            self.tree_input_mode = None;
            cx.notify();
        }
    }

    fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.pending_delete.take() else {
            return;
        };
        if let Some(tree) = &mut self.tree {
            match tree.delete_entry(&target) {
                Ok(()) => {
                    let name = target
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("item");
                    if self.selected_path.as_ref() == Some(&target) {
                        self.selected_path = None;
                    }
                    cx.emit(SidebarEvent::StatusMessage(format!("Deleted {name}")));
                }
                Err(err) => {
                    cx.emit(SidebarEvent::StatusMessage(format!("Delete failed: {err}")));
                }
            }
            cx.notify();
        }
    }

    fn confirm_tree_input(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.tree_input_mode.take() else {
            return;
        };
        let raw_name = self.tree_input_text.trim().to_string();
        self.tree_input_text.clear();
        if raw_name.is_empty() {
            cx.notify();
            return;
        }
        let Some(tree) = &mut self.tree else { return };

        match mode {
            TreeInputMode::NewFile { parent_dir } => {
                let target = parent_dir.join(&raw_name);
                match tree.create_file(&target) {
                    Ok(()) => {
                        self.selected_path = Some(target.clone());
                        cx.emit(SidebarEvent::OpenFile(target));
                        cx.emit(SidebarEvent::StatusMessage(format!("Created {raw_name}")));
                    }
                    Err(err) => {
                        cx.emit(SidebarEvent::StatusMessage(format!("Create file failed: {err}")));
                    }
                }
            }
            TreeInputMode::NewFolder { parent_dir } => {
                let target = parent_dir.join(&raw_name);
                match tree.create_dir(&target) {
                    Ok(()) => {
                        self.selected_path = Some(target);
                        cx.emit(SidebarEvent::StatusMessage(format!("Created folder {raw_name}")));
                    }
                    Err(err) => {
                        cx.emit(SidebarEvent::StatusMessage(format!("Create folder failed: {err}")));
                    }
                }
            }
            TreeInputMode::Rename { target } => {
                if let Some(parent) = target.parent() {
                    let new_path = parent.join(&raw_name);
                    match tree.rename_entry(&target, &new_path) {
                        Ok(()) => {
                            self.selected_path = Some(new_path);
                            cx.emit(SidebarEvent::StatusMessage(format!("Renamed to {raw_name}")));
                        }
                        Err(err) => {
                            cx.emit(SidebarEvent::StatusMessage(format!("Rename failed: {err}")));
                        }
                    }
                }
            }
        }
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        if mods.control || mods.platform || mods.alt {
            return;
        }

        // Inline Explorer Create/Rename input takes priority
        if self.mode == SidebarMode::Explorer && self.tree_input_mode.is_some() {
            match key {
                "escape" => {
                    self.tree_input_mode = None;
                    self.tree_input_text.clear();
                    cx.notify();
                }
                "enter" => self.confirm_tree_input(cx),
                "backspace" => {
                    self.tree_input_text.pop();
                    cx.notify();
                }
                _ => {
                    if let Some(ch) = &event.keystroke.key_char {
                        if !ch.chars().all(|c| c.is_control()) {
                            self.tree_input_text.push_str(ch);
                            cx.notify();
                        }
                    }
                }
            }
            return;
        }

        match self.mode {
            SidebarMode::Search => {
                if key == "tab" && self.search_content_mode {
                    self.search_focus_replace = !self.search_focus_replace;
                    cx.notify();
                    return;
                }
                if key == "backspace" {
                    if self.search_content_mode && self.search_focus_replace {
                        self.search_replace_query.pop();
                    } else {
                        self.search_query.pop();
                    }
                } else if let Some(ch) = &event.keystroke.key_char {
                    if !ch.chars().all(|c| c.is_control()) {
                        if self.search_content_mode && self.search_focus_replace {
                            self.search_replace_query.push_str(ch);
                        } else {
                            self.search_query.push_str(ch);
                        }
                    }
                }
                self.run_search();
                cx.notify();
            }
            SidebarMode::Git => {
                if key == "backspace" {
                    self.commit_message.pop();
                    cx.notify();
                } else if key == "enter" {
                    let msg = self.commit_message.trim().to_string();
                    if !msg.is_empty() {
                        self.commit_message.clear();
                        cx.emit(SidebarEvent::Commit(msg));
                        cx.notify();
                    }
                } else if let Some(ch) = &event.keystroke.key_char {
                    if !ch.chars().all(|c| c.is_control()) {
                        self.commit_message.push_str(ch);
                        cx.notify();
                    }
                }
            }
            SidebarMode::Explorer | SidebarMode::Outline => {}
        }
    }

    fn file_badge(&self, name: &str) -> (&'static str, Hsla) {
        let ext = Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("rs") => ("RS", self.theme.warning),
            Some("ts" | "tsx") => ("TS", self.theme.info),
            Some("js" | "jsx" | "mjs" | "cjs") => ("JS", self.theme.warning),
            Some("py") => ("PY", self.theme.git_added),
            Some("go") => ("GO", self.theme.hint),
            Some("json") => ("{}", self.theme.warning),
            Some("md" | "markdown") => ("MD", self.theme.accent),
            Some("toml" | "yaml" | "yml") => ("⚙", self.theme.text_muted),
            Some("html" | "css" | "scss") => ("<>", self.theme.error),
            Some("sh" | "bash" | "zsh") => ("$_", self.theme.git_added),
            _ => ("·", self.theme.text_subtle),
        }
    }

    fn render_explorer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let hover_bg = theme.hover_bg;
        let count = self.tree.as_ref().map(|t| t.entries().len()).unwrap_or(0);
        let root_name = self
            .tree
            .as_ref()
            .map(|t| t.root.name.to_uppercase())
            .unwrap_or_else(|| "NO FOLDER OPEN".into());
        let has_selection = self.selected_path.is_some();

        let input_prompt = self.tree_input_mode.as_ref().map(|m| match m {
            TreeInputMode::NewFile { .. } => "New file name…",
            TreeInputMode::NewFolder { .. } => "New folder name…",
            TreeInputMode::Rename { .. } => "New name…",
        });

        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            // Explorer header + CRUD buttons
            .child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .overflow_hidden()
                            .child(root_name),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(2.0))
                            .text_size(px(11.0))
                            .text_color(theme.text_muted)
                            .child(
                                div()
                                    .id("exp-new-file")
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.begin_new_file(window, cx);
                                        }),
                                    )
                                    .child("+F"),
                            )
                            .child(
                                div()
                                    .id("exp-new-dir")
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.begin_new_folder(window, cx);
                                        }),
                                    )
                                    .child("+D"),
                            )
                            .when(has_selection, |el| {
                                el.child(
                                    div()
                                        .id("exp-rename")
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .rounded(px(3.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.begin_rename(window, cx);
                                            }),
                                        )
                                        .child("✎"),
                                )
                                .child(
                                    div()
                                        .id("exp-delete")
                                        .px(px(5.0))
                                        .py(px(2.0))
                                        .rounded(px(3.0))
                                        .cursor_pointer()
                                        .text_color(theme.error)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.request_delete_selected(cx);
                                            }),
                                        )
                                        .child("✕"),
                                )
                            })
                            .child(
                                div()
                                    .id("exp-refresh")
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            if let Some(root) =
                                                this.tree.as_ref().map(|t| t.root_path().to_path_buf())
                                            {
                                                this.refresh_dir(&root, cx);
                                            }
                                        }),
                                    )
                                    .child("↻"),
                            ),
                    ),
            )
            // Inline Delete Confirmation banner (prevents accidental 1-click file deletion)
            .when_some(self.pending_delete.clone(), |el, target| {
                let name = target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("item")
                    .to_string();
                el.child(
                    div()
                        .mx(px(8.0))
                        .my(px(6.0))
                        .p(px(8.0))
                        .rounded(px(5.0))
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.error)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text)
                                .child(format!("Delete `{name}`?")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(6.0))
                                .text_size(px(11.0))
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .bg(theme.error)
                                        .text_color(theme.background)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.confirm_delete(cx);
                                            }),
                                        )
                                        .child("Delete"),
                                )
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(4.0))
                                        .bg(theme.elevated_surface)
                                        .text_color(theme.text_muted)
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.pending_delete = None;
                                                cx.notify();
                                            }),
                                        )
                                        .child("Cancel"),
                                ),
                        ),
                )
            })
            // Inline New File / Folder / Rename prompt
            .when_some(input_prompt, |el, placeholder| {
                el.child(
                    div()
                        .mx(px(8.0))
                        .my(px(6.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border_focused)
                        .text_size(px(12.0))
                        .text_color(if self.tree_input_text.is_empty() {
                            theme.text_subtle
                        } else {
                            theme.text
                        })
                        .child(if self.tree_input_text.is_empty() {
                            placeholder.to_string()
                        } else {
                            self.tree_input_text.clone()
                        }),
                )
            })
            // Virtualized file tree
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        uniform_list(
                            "oxide-file-tree",
                            count,
                            cx.processor(move |this, range: Range<usize>, _window, cx| {
                                let Some(tree) = &this.tree else {
                                    return Vec::new();
                                };
                                let entries = tree.entries();
                                let start_idx = range.start;
                                range
                                    .filter_map(|idx| entries.get(idx).cloned())
                                    .enumerate()
                                    .map(|(offset, entry)| {
                                        let row_id = start_idx + offset;
                                        let is_selected =
                                            this.selected_path.as_ref() == Some(&entry.path);
                                        let indent = px(8.0 + entry.depth as f32 * 14.0);
                                        let (badge, badge_color) = if entry.is_dir {
                                            (
                                                if entry.expanded { "▾" } else { "▸" },
                                                this.theme.text_muted,
                                            )
                                        } else {
                                            this.file_badge(&entry.name)
                                        };
                                        let git_badge = this.git_badge_map.get(&entry.path).copied();
                                        let git_color = git_badge.map(|k| match k {
                                            GitStatusKind::Added | GitStatusKind::Untracked => {
                                                this.theme.git_added
                                            }
                                            GitStatusKind::Deleted => this.theme.git_deleted,
                                            _ => this.theme.git_modified,
                                        });
                                        let entry_path = entry.path.clone();
                                        let is_dir = entry.is_dir;
                                        let row_hover = this.theme.hover_bg;

                                        div()
                                            .id(("tree-row", row_id))
                                            .h(px(24.0))
                                            .w_full()
                                            .pl(indent)
                                            .pr(px(8.0))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .cursor_pointer()
                                            .text_size(px(12.5))
                                            .bg(if is_selected {
                                                this.theme.accent_muted
                                            } else {
                                                this.theme.surface
                                            })
                                            .hover(move |s| s.bg(row_hover))
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.selected_path = Some(entry_path.clone());
                                                    if is_dir {
                                                        if let Some(tree) = &mut this.tree {
                                                            let _ = tree.toggle_dir(&entry_path);
                                                        }
                                                    } else {
                                                        cx.emit(SidebarEvent::OpenFile(
                                                            entry_path.clone(),
                                                        ));
                                                    }
                                                    cx.notify();
                                                }),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .overflow_hidden()
                                                    .child(
                                                        div()
                                                            .w(px(18.0))
                                                            .text_size(if is_dir {
                                                                px(12.0)
                                                            } else {
                                                                px(9.5)
                                                            })
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(badge_color)
                                                            .child(badge),
                                                    )
                                                    .child(
                                                        div()
                                                            .overflow_hidden()
                                                            .text_color(
                                                                git_color.unwrap_or(if entry.is_dir {
                                                                    this.theme.text
                                                                } else {
                                                                    this.theme.text_muted
                                                                }),
                                                            )
                                                            .child(entry.name),
                                                    ),
                                            )
                                            .when_some(git_badge, |row, k| {
                                                row.child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(git_color.unwrap_or(this.theme.warning))
                                                        .child(k.badge()),
                                                )
                                            })
                                    })
                                    .collect()
                            }),
                        )
                        .size_full()
                        .track_scroll(self.tree_scroll.clone()),
                    ),
            )
    }

    fn render_search(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let hover_bg = theme.hover_bg;
        let content_mode = self.search_content_mode;
        let result_count = if content_mode {
            self.search_content_results.len()
        } else {
            self.search_file_results.len()
        };

        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .p(px(10.0))
            .gap(px(8.0))
            .overflow_hidden()
            // Header + mode switcher (Content vs Files)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child("SEARCH"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .text_size(px(10.5))
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(if content_mode {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_color(if content_mode {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.search_content_mode = true;
                                            this.run_search();
                                            cx.notify();
                                        }),
                                    )
                                    .child("Text"),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(if !content_mode {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_color(if !content_mode {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.search_content_mode = false;
                                            this.run_search();
                                            cx.notify();
                                        }),
                                    )
                                    .child("Files"),
                            ),
                    ),
            )
            // Search input + Aa / .* toggles
            .child(
                div()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(theme.background)
                    .border_1()
                    .border_color(if !self.search_focus_replace {
                        theme.border_focused
                    } else {
                        theme.border
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.search_focus_replace = false;
                            cx.notify();
                        }),
                    )
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(12.5))
                            .text_color(if self.search_query.is_empty() {
                                theme.text_subtle
                            } else {
                                theme.text
                            })
                            .child(if self.search_query.is_empty() {
                                if content_mode {
                                    "Search in files…".to_string()
                                } else {
                                    "Search filenames…".to_string()
                                }
                            } else {
                                self.search_query.clone()
                            }),
                    )
                    .when(content_mode, |box_el| {
                        box_el
                            .child(
                                div()
                                    .px(px(4.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .bg(if self.search_case_sensitive {
                                        theme.accent_muted
                                    } else {
                                        theme.surface
                                    })
                                    .text_color(if self.search_case_sensitive {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.search_case_sensitive = !this.search_case_sensitive;
                                            this.run_search();
                                            cx.notify();
                                        }),
                                    )
                                    .child("Aa"),
                            )
                            .child(
                                div()
                                    .px(px(4.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .bg(if self.search_regex {
                                        theme.accent_muted
                                    } else {
                                        theme.surface
                                    })
                                    .text_color(if self.search_regex {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.search_regex = !this.search_regex;
                                            this.run_search();
                                            cx.notify();
                                        }),
                                    )
                                    .child(".*"),
                            )
                    }),
            )
            // Replace in Files bar (when in Content mode)
            .when(content_mode, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex_1()
                                .px(px(8.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(theme.background)
                                .border_1()
                                .border_color(if self.search_focus_replace {
                                    theme.border_focused
                                } else {
                                    theme.border
                                })
                                .overflow_hidden()
                                .text_size(px(12.0))
                                .text_color(if self.search_replace_query.is_empty() {
                                    theme.text_subtle
                                } else {
                                    theme.text
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.search_focus_replace = true;
                                        cx.notify();
                                    }),
                                )
                                .child(if self.search_replace_query.is_empty() {
                                    "Replace in files…".to_string()
                                } else {
                                    self.search_replace_query.clone()
                                }),
                        )
                        .child(
                            div()
                                .id("search-replace-all")
                                .px(px(7.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(theme.elevated_surface)
                                .border_1()
                                .border_color(theme.border)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .text_size(px(11.0))
                                .text_color(theme.accent)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        if this.search_query.is_empty() {
                                            return;
                                        }
                                        let Some(root) =
                                            this.tree.as_ref().map(|t| t.root_path().to_path_buf())
                                        else {
                                            return;
                                        };
                                        let summary = replace_in_workspace(
                                            &root,
                                            &this.search_query,
                                            &this.search_replace_query,
                                            this.search_case_sensitive,
                                            this.search_regex,
                                        );
                                        let files_count = summary.files_modified.len();
                                        let rep_count = summary.total_replacements;
                                        if !summary.files_modified.is_empty() {
                                            cx.emit(SidebarEvent::FilesModifiedOnDisk(
                                                summary.files_modified,
                                            ));
                                        }
                                        cx.emit(SidebarEvent::StatusMessage(format!(
                                            "Replaced {rep_count} occurrence(s) in {files_count} file(s)"
                                        )));
                                        this.run_search();
                                        cx.notify();
                                    }),
                                )
                                .child("All"),
                        ),
                )
            })
            // Result summary
            .when(!self.search_query.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_subtle)
                        .child(format!(
                            "{result_count} {}",
                            if result_count == 1 { "match" } else { "matches" }
                        )),
                )
            })
            // Virtualized results list
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        uniform_list(
                            "oxide-search-results",
                            result_count,
                            cx.processor(move |this, range: Range<usize>, _window, cx| {
                                if this.search_content_mode {
                                    range
                                        .filter_map(|idx| {
                                            this.search_content_results
                                                .get(idx)
                                                .cloned()
                                                .map(|m| (idx, m))
                                        })
                                        .map(|(idx, m)| {
                                            let path = m.path.clone();
                                            let line = m.line;
                                            let col = m.col;
                                            let mut highlights = Vec::new();
                                            if m.match_end > m.match_start
                                                && m.match_end <= m.line_text.len()
                                                && m.line_text.is_char_boundary(m.match_start)
                                                && m.line_text.is_char_boundary(m.match_end)
                                            {
                                                highlights.push((
                                                    m.match_start..m.match_end,
                                                    HighlightStyle {
                                                        background_color: Some(
                                                            this.theme.editor_match_highlight,
                                                        ),
                                                        color: Some(this.theme.text),
                                                        font_weight: Some(FontWeight::BOLD),
                                                        ..Default::default()
                                                    },
                                                ));
                                            }
                                            div()
                                                .id(("search-content-row", idx))
                                                .h(px(38.0))
                                                .w_full()
                                                .px(px(6.0))
                                                .py(px(3.0))
                                                .rounded(px(4.0))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(hover_bg))
                                                .flex()
                                                .flex_col()
                                                .justify_center()
                                                .overflow_hidden()
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |_, _, _, cx| {
                                                        cx.emit(SidebarEvent::OpenFileAt {
                                                            path: path.clone(),
                                                            line,
                                                            col,
                                                        });
                                                    }),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .justify_between()
                                                        .text_size(px(10.5))
                                                        .child(
                                                            div()
                                                                .text_color(this.theme.accent)
                                                                .overflow_hidden()
                                                                .child(m.relative),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_color(this.theme.text_subtle)
                                                                .child(format!(":{}", line + 1)),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(this.theme.text_muted)
                                                        .overflow_hidden()
                                                        .child(
                                                            StyledText::new(m.line_text)
                                                                .with_highlights(highlights),
                                                        ),
                                                )
                                                .into_any_element()
                                        })
                                        .collect()
                                } else {
                                    range
                                        .filter_map(|idx| {
                                            this.search_file_results
                                                .get(idx)
                                                .cloned()
                                                .map(|m| (idx, m))
                                        })
                                        .map(|(idx, m)| {
                                            let path = m.path.clone();
                                            div()
                                                .id(("search-file-row", idx))
                                                .h(px(24.0))
                                                .w_full()
                                                .px(px(6.0))
                                                .rounded(px(3.0))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(hover_bg))
                                                .flex()
                                                .items_center()
                                                .text_size(px(12.0))
                                                .text_color(this.theme.text_muted)
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |_, _, _, cx| {
                                                        cx.emit(SidebarEvent::OpenFile(path.clone()));
                                                    }),
                                                )
                                                .child(m.relative)
                                                .into_any_element()
                                        })
                                        .collect()
                                }
                            }),
                        )
                        .size_full()
                        .track_scroll(self.search_scroll.clone()),
                    ),
            )
    }

    fn render_outline(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let hover_bg = theme.hover_bg;

        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .p(px(10.0))
            .gap(px(6.0))
            .overflow_hidden()
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child(if self.outline_title.is_empty() {
                        "OUTLINE".to_string()
                    } else {
                        format!("OUTLINE — {}", self.outline_title)
                    }),
            )
            .child(if self.outline_symbols.is_empty() {
                div()
                    .pt(px(8.0))
                    .text_size(px(12.0))
                    .text_color(theme.text_subtle)
                    .child("Open a source file to inspect its symbols.")
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(self.outline_symbols.iter().take(80).enumerate().map(|(idx, sym)| {
                        let color = match sym.kind {
                            SymbolKind::Function | SymbolKind::Method => theme.accent,
                            SymbolKind::Struct | SymbolKind::Class | SymbolKind::Enum => {
                                theme.warning
                            }
                            SymbolKind::Trait | SymbolKind::Interface | SymbolKind::Impl => {
                                theme.hint
                            }
                            SymbolKind::Heading => theme.info,
                            _ => theme.text_muted,
                        };
                        let line = sym.line;
                        let col = sym.col;
                        div()
                            .id(("outline-row", idx))
                            .pl(px(6.0 + sym.depth as f32 * 12.0))
                            .pr(px(6.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.0))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |_, _, _, cx| {
                                    cx.emit(SidebarEvent::JumpToSymbol { line, col });
                                }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.0))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .w(px(14.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(color)
                                            .child(sym.kind.badge()),
                                    )
                                    .child(
                                        div()
                                            .text_color(theme.text)
                                            .overflow_hidden()
                                            .child(sym.name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(theme.text_subtle)
                                    .child(format!("{}", line + 1)),
                            )
                    }))
                    .into_any_element()
            })
    }

    fn render_git(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let branch = self
            .git_status
            .branch
            .clone()
            .unwrap_or_else(|| "Not a Git repo".into());

        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .p(px(10.0))
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.text_muted)
                            .child(format!("SOURCE CONTROL ({branch})")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(11.0))
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(theme.elevated_surface)
                                    .text_color(theme.git_added)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::StageAll)),
                                    )
                                    .child("+All"),
                            )
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(theme.elevated_surface)
                                    .text_color(theme.text_muted)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::UnstageAll)),
                                    )
                                    .child("−All"),
                            )
                            .child(
                                div()
                                    .cursor_pointer()
                                    .text_size(px(11.5))
                                    .text_color(theme.accent)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::RefreshGit)),
                                    )
                                    .child("↻"),
                            ),
                    ),
            )
            .child(
                div()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .bg(theme.background)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.0))
                    .child(if self.commit_message.is_empty() {
                        "Commit message (Enter to commit)…".to_string()
                    } else {
                        self.commit_message.clone()
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .overflow_hidden()
                    .children(self.git_status.files.iter().map(|file| {
                        let color = match file.kind {
                            GitStatusKind::Added | GitStatusKind::Untracked => theme.git_added,
                            GitStatusKind::Deleted => theme.git_deleted,
                            _ => theme.git_modified,
                        };
                        let rel = file.path.clone();
                        let rel_diff = file.path.clone();
                        let staged = file.staged;
                        let name = file.path.to_string_lossy().into_owned();

                        div()
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(3.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.0))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_, _, _, cx| {
                                            cx.emit(SidebarEvent::InspectDiff {
                                                path: rel_diff.clone(),
                                                staged,
                                            });
                                        }),
                                    )
                                    .child(div().text_color(color).child(file.kind.badge()))
                                    .child(div().text_color(theme.text).child(name)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(4.0))
                                    .when(!staged && file.kind != GitStatusKind::Untracked, |el| {
                                        let rel_disc = rel.clone();
                                        el.child(
                                            div()
                                                .px(px(5.0))
                                                .rounded(px(3.0))
                                                .bg(theme.elevated_surface)
                                                .cursor_pointer()
                                                .text_color(theme.error)
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |_, _, _, cx| {
                                                        cx.stop_propagation();
                                                        cx.emit(SidebarEvent::DiscardFile(
                                                            rel_disc.clone(),
                                                        ));
                                                    }),
                                                )
                                                .child("↶"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .px(px(5.0))
                                            .rounded(px(3.0))
                                            .bg(theme.elevated_surface)
                                            .cursor_pointer()
                                            .text_color(theme.text_muted)
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |_, _, _, cx| {
                                                    cx.stop_propagation();
                                                    if staged {
                                                        cx.emit(SidebarEvent::UnstageFile(
                                                            rel.clone(),
                                                        ));
                                                    } else {
                                                        cx.emit(SidebarEvent::StageFile(
                                                            rel.clone(),
                                                        ));
                                                    }
                                                }),
                                            )
                                            .child(if staged { "−" } else { "+" }),
                                    ),
                            )
                    })),
            )
            // Color-coded unified Git diff viewer
            .when_some(self.git_diff_preview.clone(), |el, diff| {
                el.child(
                    div()
                        .max_h(px(200.0))
                        .p(px(6.0))
                        .rounded(px(4.0))
                        .bg(theme.background)
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.5))
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .children(diff.lines().take(16).map(|line| {
                            let color = if line.starts_with('+') && !line.starts_with("+++") {
                                theme.git_added
                            } else if line.starts_with('-') && !line.starts_with("---") {
                                theme.git_deleted
                            } else if line.starts_with("@@") {
                                theme.accent
                            } else {
                                theme.text_muted
                            };
                            div()
                                .text_color(color)
                                .overflow_hidden()
                                .child(line.to_string())
                        })),
                )
            })
    }
}

impl Render for SidebarView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let fh = self.focus_handle.clone();

        let animate = self.animations_enabled;
        let anim_id = self.mode_anim_gen;
        let body = div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .map(|el| match self.mode {
                SidebarMode::Explorer => el.child(self.render_explorer(cx)),
                SidebarMode::Search => el.child(self.render_search(cx)),
                SidebarMode::Git => el.child(self.render_git(cx)),
                SidebarMode::Outline => el.child(self.render_outline(cx)),
            });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.surface)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(MouseButton::Left, move |_, window, _| {
                window.focus(&fh);
            })
            .child(if animate {
                body.with_animation(
                    ("sidebar-mode-slide", anim_id),
                    quick_slide_anim(),
                    |el, delta| el.ml(px(-14.0 * (1.0 - delta))).opacity(delta),
                )
                .into_any_element()
            } else {
                body.into_any_element()
            })
    }
}
