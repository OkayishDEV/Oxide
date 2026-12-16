use crate::actions::{
    CloseActiveTab, CycleTheme, DismissOverlay, FocusProblems, FocusSearch, FocusTerminal,
    GotoLine, NewFile, NextTab, OpenCommandPalette, OpenQuickOpen, OpenSettings,
    OpenSymbolOutline, PrevTab, Quit, ResetZoom, SaveFile, SaveFileAs, SaveSettings, SplitDown,
    SplitRight, ToggleAnimations, ToggleBottomPanel, ToggleMinimap, ToggleSidebar, ToggleZenMode,
    ZoomIn, ZoomOut,
};
use crate::bottom_panel_view::{BottomPanelEvent, BottomPanelView, BottomTab};
use crate::command_palette::{CommandPaletteView, PaletteCommand, PaletteEvent, PaletteMode};
use crate::editor_view::{EditorEvent, EditorView};
use crate::file_tree_view::{SidebarEvent, SidebarMode, SidebarView};
use crate::motion::{micro_spring_anim, panel_close_anim, panel_slide_anim};
use crate::pane_view::{PaneEvent, PaneView, SplitDirection};
use crate::settings_view::{SettingsEvent, SettingsView};
use crate::status_bar::{StatusBarActions, StatusBarData, render_status_bar};
use crate::theme::GpuiTheme;
use crate::title_bar::{
    MenuAction, TitleBarActions, TitleBarProps, TopMenu, render_title_bar,
    render_top_menu_dropdown,
};
use gpui::{
    AnimationExt, App, Context, Entity, FocusHandle, Focusable, IntoElement, MouseButton,
    MouseMoveEvent, SharedString, Subscription, Window, div, prelude::*, px,
};
use lsp_types::WorkspaceEdit;
use oxide_core::{GitRepoStatus, LanguageId, Settings, ThemePalette, git};
use oxide_editor::CursorPos;
use oxide_fs::{FsChangeEvent, WorkspaceWatcher};
use oxide_lsp::{LspEvent, LspManager, LspServerState, uri_to_path};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizeTarget {
    None,
    Sidebar,
    BottomPanel,
}

/// Root IDE shell entity coordinating Activity Bar, Resizable Sidebar, Split Editor Panes,
/// Resizable Bottom Panel (Multi-Terminal / Problems / References / Output), Command Palette,
/// Status Bar, LSP, Git, and FS Watcher.
pub struct WorkspaceView {
    workspace_root: PathBuf,
    settings: Settings,
    theme: GpuiTheme,
    tokio_handle: tokio::runtime::Handle,
    lsp: Arc<LspManager>,
    sidebar: Entity<SidebarView>,
    panes: Vec<Entity<PaneView>>,
    active_pane: usize,
    split_direction: SplitDirection,
    bottom_panel: Entity<BottomPanelView>,
    palette: Entity<CommandPaletteView>,
    settings_view: Entity<SettingsView>,
    show_sidebar: bool,
    sidebar_closing: bool,
    sidebar_width: f32,
    show_bottom_panel: bool,
    bottom_closing: bool,
    bottom_panel_height: f32,
    zen_mode: bool,
    pre_zen_sidebar: bool,
    pre_zen_bottom: bool,
    resizing: ResizeTarget,
    resize_start_coord: f32,
    resize_start_size: f32,
    sidebar_anim_gen: usize,
    bottom_anim_gen: usize,
    activity_anim_gen: usize,
    status_toast_gen: usize,
    motion_pill_gen: usize,
    active_menu: Option<TopMenu>,
    menu_anim_gen: usize,
    git_status: GitRepoStatus,
    status_message: Option<String>,
    _watcher: Option<WorkspaceWatcher>,
    _subscriptions: Vec<Subscription>,
    focus_handle: FocusHandle,
}

impl Focusable for WorkspaceView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl WorkspaceView {
    pub fn new(
        workspace_root: PathBuf,
        mut settings: Settings,
        tokio_handle: tokio::runtime::Handle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        settings.record_workspace(workspace_root.clone());
        let theme = GpuiTheme::from_name(&settings.theme);

        let (lsp_mgr, lsp_rx) =
            LspManager::new(workspace_root.clone(), settings.language_servers.clone());
        let lsp = Arc::new(lsp_mgr);

        let animations_enabled = settings.animations_enabled;
        let sidebar = cx.new(|cx| {
            SidebarView::new(&workspace_root, animations_enabled, theme.clone(), cx)
        });
        let initial_pane = cx.new(|cx| {
            PaneView::new(
                settings.editor.clone(),
                settings.recent_workspaces.clone(),
                animations_enabled,
                theme.clone(),
                cx,
            )
        });
        let bottom_panel = cx.new(|cx| {
            BottomPanelView::new(
                workspace_root.clone(),
                tokio_handle.clone(),
                settings.terminal.clone(),
                animations_enabled,
                theme.clone(),
                cx,
            )
        });
        let palette = cx.new(|cx| {
            CommandPaletteView::new(workspace_root.clone(), animations_enabled, theme.clone(), cx)
        });
        let settings_view = cx.new(|cx| SettingsView::new(settings.clone(), theme.clone(), cx));

        let task_labels: Vec<String> = bottom_panel
            .read(cx)
            .available_tasks()
            .iter()
            .map(|t| t.label.clone())
            .collect();
        palette.update(cx, |p, _| p.set_workspace(workspace_root.clone(), &task_labels));

        let mut subscriptions = Vec::new();

        // Sidebar events (deferred so SidebarView is released before WorkspaceView mutates siblings)
        subscriptions.push(cx.subscribe_in(
            &sidebar,
            window,
            |_this, _sidebar, event: &SidebarEvent, window, cx| {
                let event = event.clone();
                cx.defer_in(window, move |this, window, cx| match event {
                    SidebarEvent::OpenFile(path) => {
                        this.open_file_in_active_pane(&path, None, window, cx);
                    }
                    SidebarEvent::OpenFileAt { path, line, col } => {
                        this.open_file_in_active_pane(&path, Some((line, col)), window, cx);
                    }
                    SidebarEvent::JumpToSymbol { line, col } => {
                        if let Some(ed) = this.active_editor(cx) {
                            let fh = ed.read(cx).focus_handle(cx);
                            window.focus(&fh);
                            ed.update(cx, |e, cx| e.goto_position(line, col, cx));
                        }
                    }
                    SidebarEvent::StatusMessage(msg) => {
                        this.set_status_message(msg);
                        cx.notify();
                    }
                    SidebarEvent::StageFile(rel) => {
                        let root = this.workspace_root.clone();
                        let rt = this.tokio_handle.clone();
                        cx.spawn(async move |this, cx| {
                            let _ = rt
                                .spawn(async move { git::stage_file(&root, &rel).await })
                                .await;
                            let _ = this.update(cx, |ws, cx| ws.refresh_git(cx));
                        })
                        .detach();
                    }
                    SidebarEvent::UnstageFile(rel) => {
                        let root = this.workspace_root.clone();
                        let rt = this.tokio_handle.clone();
                        cx.spawn(async move |this, cx| {
                            let _ = rt
                                .spawn(async move { git::unstage_file(&root, &rel).await })
                                .await;
                            let _ = this.update(cx, |ws, cx| ws.refresh_git(cx));
                        })
                        .detach();
                    }
                    SidebarEvent::StageAll => {
                        let root = this.workspace_root.clone();
                        let rt = this.tokio_handle.clone();
                        cx.spawn(async move |this, cx| {
                            let _ = rt
                                .spawn(async move { git::stage_all(&root).await })
                                .await;
                            let _ = this.update(cx, |ws, cx| {
                                ws.set_status_message("Staged all changes");
                                ws.refresh_git(cx);
                            });
                        })
                        .detach();
                    }
                    SidebarEvent::UnstageAll => {
                        let root = this.workspace_root.clone();
                        let rt = this.tokio_handle.clone();
                        cx.spawn(async move |this, cx| {
                            let _ = rt
                                .spawn(async move { git::unstage_all(&root).await })
                                .await;
                            let _ = this.update(cx, |ws, cx| {
                                ws.set_status_message("Unstaged all changes");
                                ws.refresh_git(cx);
                            });
                        })
                        .detach();
                    }
                    SidebarEvent::DiscardFile(rel) => {
                        let root = this.workspace_root.clone();
                        let abs = root.join(&rel);
                        let rt = this.tokio_handle.clone();
                        cx.spawn(async move |this, cx| {
                            let _ = rt
                                .spawn(async move { git::discard_file(&root, &rel).await })
                                .await;
                            let _ = this.update(cx, |ws, cx| {
                                ws.reload_open_files(&[abs], cx);
                                ws.set_status_message("Discarded working tree changes");
                                ws.refresh_git(cx);
                            });
                        })
                        .detach();
                    }
                    SidebarEvent::FilesModifiedOnDisk(paths) => {
                        this.reload_open_files(&paths, cx);
                        this.refresh_git(cx);
                    }
                    SidebarEvent::InspectDiff { path, staged } => {
                        let root = this.workspace_root.clone();
                        let rt = this.tokio_handle.clone();
                        cx.spawn(async move |this, cx| {
                            let diff = rt
                                .spawn(async move { git::file_diff(&root, &path, staged).await })
                                .await
                                .ok()
                                .and_then(|r| r.ok());
                            let _ = this.update(cx, |ws, cx| {
                                ws.sidebar
                                    .update(cx, |sb, cx| sb.set_diff_preview(diff, cx));
                            });
                        })
                        .detach();
                    }
                    SidebarEvent::Commit(msg) => {
                        let root = this.workspace_root.clone();
                        let rt = this.tokio_handle.clone();
                        cx.spawn(async move |this, cx| {
                            let res = rt
                                .spawn(async move { git::commit(&root, &msg).await })
                                .await
                                .ok();
                            let _ = this.update(cx, |ws, cx| {
                                match res {
                                    Some(Ok(_)) => ws.set_status_message("Committed changes"),
                                    Some(Err(e)) => {
                                        ws.set_status_message(format!("Commit failed: {e}"))
                                    }
                                    None => {}
                                }
                                ws.refresh_git(cx);
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                    SidebarEvent::RefreshGit => this.refresh_git(cx),
                });
            },
        ));

        // Bottom panel events
        subscriptions.push(cx.subscribe_in(
            &bottom_panel,
            window,
            |_this, _panel, event: &BottomPanelEvent, window, cx| {
                let event = event.clone();
                cx.defer_in(window, move |this, window, cx| match event {
                    BottomPanelEvent::JumpToLocation { path, line, col } => {
                        this.open_file_in_active_pane(&path, Some((line, col)), window, cx);
                    }
                });
            },
        ));

        // Command palette events (deferred so CommandPaletteView is released before re-updating it)
        subscriptions.push(cx.subscribe_in(
            &palette,
            window,
            |_this, _palette, event: &PaletteEvent, window, cx| {
                let event = event.clone();
                cx.defer_in(window, move |this, window, cx| match event {
                    PaletteEvent::OpenFile(path) => {
                        this.open_file_in_active_pane(&path, None, window, cx);
                    }
                    PaletteEvent::OpenFolder(dir) => {
                        this.switch_workspace(dir, window, cx);
                    }
                    PaletteEvent::SaveAs(target_path) => {
                        if let Some(ed) = this.active_editor(cx) {
                            let path_for_refresh = target_path.clone();
                            ed.update(cx, |e, cx| e.save_as(target_path, cx));
                            let parent = path_for_refresh
                                .parent()
                                .unwrap_or(&this.workspace_root)
                                .to_path_buf();
                            this.sidebar.update(cx, |sb, cx| sb.refresh_dir(&parent, cx));
                            this.sync_outline(cx);
                        }
                    }
                    PaletteEvent::SelectLanguage(lang) => {
                        if let Some(ed) = this.active_editor(cx) {
                            ed.update(cx, |e, cx| e.set_language(lang, cx));
                            this.sync_outline(cx);
                            this.set_status_message(format!("Language: {}", lang.display_name()));
                            cx.notify();
                        }
                    }
                    PaletteEvent::JumpToLine { line, col } => {
                        if let Some(ed) = this.active_editor(cx) {
                            let fh = ed.read(cx).focus_handle(cx);
                            window.focus(&fh);
                            ed.update(cx, |e, cx| e.goto_position(line, col, cx));
                        }
                    }
                    PaletteEvent::RunCommand(cmd) => {
                        this.execute_palette_command(cmd, window, cx);
                    }
                    PaletteEvent::Close => {
                        if let Some(ed) = this.active_editor(cx) {
                            let fh = ed.read(cx).focus_handle(cx);
                            window.focus(&fh);
                        }
                    }
                });
            },
        ));

        // Settings menu events (deferred so SettingsView is released before re-syncing siblings)
        subscriptions.push(cx.subscribe_in(
            &settings_view,
            window,
            |_this, _sv, event: &SettingsEvent, window, cx| {
                let event = event.clone();
                cx.defer_in(window, move |this, window, cx| match event {
                    SettingsEvent::Changed(new_settings) => {
                        this.apply_settings(new_settings, cx);
                    }
                    SettingsEvent::Save(new_settings) => {
                        this.apply_settings(new_settings, cx);
                        this.save_settings(cx);
                    }
                    SettingsEvent::Close => {
                        if let Some(ed) = this.active_editor(cx) {
                            let fh = ed.read(cx).focus_handle(cx);
                            window.focus(&fh);
                        }
                    }
                });
            },
        ));

        let mut ws = Self {
            workspace_root,
            settings,
            theme,
            tokio_handle,
            lsp,
            sidebar,
            panes: vec![initial_pane.clone()],
            active_pane: 0,
            split_direction: SplitDirection::None,
            bottom_panel,
            palette,
            settings_view,
            show_sidebar: true,
            sidebar_closing: false,
            sidebar_width: 268.0,
            show_bottom_panel: true,
            bottom_closing: false,
            bottom_panel_height: 230.0,
            zen_mode: false,
            pre_zen_sidebar: true,
            pre_zen_bottom: true,
            resizing: ResizeTarget::None,
            resize_start_coord: 0.0,
            resize_start_size: 0.0,
            sidebar_anim_gen: 0,
            bottom_anim_gen: 0,
            activity_anim_gen: 0,
            status_toast_gen: 0,
            motion_pill_gen: 0,
            active_menu: None,
            menu_anim_gen: 0,
            git_status: GitRepoStatus::default(),
            status_message: None,
            _watcher: None,
            _subscriptions: subscriptions,
            focus_handle: cx.focus_handle(),
        };

        ws.subscribe_pane(0, &initial_pane, window, cx);
        ws.start_lsp_listener(lsp_rx, cx);
        ws.start_fs_watcher(cx);
        ws.refresh_git(cx);
        ws
    }

    fn subscribe_pane(
        &mut self,
        pane_idx: usize,
        pane: &Entity<PaneView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sub = cx.subscribe_in(
            pane,
            window,
            move |_this, _pane, event: &PaneEvent, window, cx| {
                let event = event.clone();
                // Defer so the emitting PaneView/EditorView lease is released before updating panes.
                cx.defer_in(window, move |this, window, cx| match event {
                    PaneEvent::Activated => {
                        this.set_active_pane(pane_idx, cx);
                        this.sync_outline(cx);
                    }
                    PaneEvent::RequestSplit(dir) => {
                        this.split_pane(dir, window, cx);
                    }
                    PaneEvent::RequestNewFile => {
                        this.execute_palette_command(PaletteCommand::NewFile, window, cx);
                    }
                    PaneEvent::RequestOpenFolder => {
                        this.execute_palette_command(PaletteCommand::OpenFolderPrompt, window, cx);
                    }
                    PaneEvent::RequestQuickOpen => {
                        this.palette
                            .update(cx, |p, cx| p.open(PaletteMode::QuickOpen, window, cx));
                    }
                    PaneEvent::RequestOpenSettings => {
                        this.open_settings(window, cx);
                    }
                    PaneEvent::OpenRecentWorkspace(dir) => {
                        if dir.is_dir() {
                            this.switch_workspace(dir, window, cx);
                        }
                    }
                    PaneEvent::Editor(ed_event) => {
                        this.handle_editor_event(ed_event, window, cx);
                    }
                });
            },
        );
        self._subscriptions.push(sub);
    }

    fn start_lsp_listener(
        &self,
        mut rx: tokio::sync::mpsc::UnboundedReceiver<LspEvent>,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.recv().await {
                let ok = this.update(cx, |ws, cx| match event {
                    LspEvent::DiagnosticsUpdated { path, diagnostics } => {
                        for pane in &ws.panes {
                            let editors = pane.read(cx).editors_for_path(&path, cx);
                            for ed in editors {
                                ed.update(cx, |e, cx| e.set_diagnostics(diagnostics.clone(), cx));
                            }
                        }
                        let all = ws.lsp.all_diagnostics();
                        ws.bottom_panel
                            .update(cx, |panel, cx| panel.set_diagnostics(all, cx));
                        cx.notify();
                    }
                    LspEvent::ServerStateChanged { .. } => {
                        cx.notify();
                    }
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn start_fs_watcher(&mut self, cx: &mut Context<Self>) {
        if let Ok(mut watcher) = WorkspaceWatcher::watch(&self.workspace_root) {
            let mut rx = std::mem::replace(
                &mut watcher.rx,
                tokio::sync::mpsc::unbounded_channel().1,
            );
            self._watcher = Some(watcher);
            let rt = self.tokio_handle.clone();

            cx.spawn(async move |this, cx| {
                while let Some(first_ev) = rx.recv().await {
                    // Debounce bursts (e.g. builds/saves) so the UI thread is never flooded.
                    let _ = rt
                        .spawn(async {
                            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        })
                        .await;
                    let mut dirs = std::collections::HashSet::new();
                    let push_dir = |ev: FsChangeEvent, set: &mut std::collections::HashSet<PathBuf>| {
                        let p = match ev {
                            FsChangeEvent::Created(p)
                            | FsChangeEvent::Modified(p)
                            | FsChangeEvent::Removed(p) => p,
                        };
                        set.insert(p.parent().map(PathBuf::from).unwrap_or(p));
                    };
                    push_dir(first_ev, &mut dirs);
                    while let Ok(ev) = rx.try_recv() {
                        push_dir(ev, &mut dirs);
                    }

                    let ok = this.update(cx, |ws, cx| {
                        for dir in &dirs {
                            ws.sidebar.update(cx, |sb, cx| sb.refresh_dir(dir, cx));
                        }
                        ws.refresh_git(cx);
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    fn refresh_git(&self, cx: &mut Context<Self>) {
        let root = self.workspace_root.clone();
        let rt = self.tokio_handle.clone();
        cx.spawn(async move |this, cx| {
            let status = rt
                .spawn(async move { git::repo_status(&root).await })
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |ws, cx| {
                ws.git_status = status.clone();
                ws.sidebar
                    .update(cx, |sb, cx| sb.set_git_status(status, cx));
                cx.notify();
            });
        })
        .detach();
    }

    fn switch_workspace(&mut self, new_root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) {
        self.workspace_root = new_root.clone();
        self.settings.record_workspace(new_root.clone());

        let (lsp_mgr, lsp_rx) =
            LspManager::new(new_root.clone(), self.settings.language_servers.clone());
        self.lsp = Arc::new(lsp_mgr);
        self.start_lsp_listener(lsp_rx, cx);
        self.start_fs_watcher(cx);

        self.sidebar
            .update(cx, |sb, cx| sb.set_root(&new_root, cx));
        let recents = self.settings.recent_workspaces.clone();
        for pane in &self.panes {
            pane.update(cx, |p, cx| p.set_recent_workspaces(recents.clone(), cx));
        }
        self.bottom_panel
            .update(cx, |bp, cx| bp.set_workspace(new_root.clone(), cx));
        let task_labels: Vec<String> = self
            .bottom_panel
            .read(cx)
            .available_tasks()
            .iter()
            .map(|t| t.label.clone())
            .collect();
        self.palette
            .update(cx, |p, _| p.set_workspace(new_root.clone(), &task_labels));
        self.refresh_git(cx);
        self.set_status_message(format!("Opened {}", new_root.display()));
        cx.notify();
    }

    fn set_active_pane(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.panes.len() {
            return;
        }
        self.active_pane = idx;
        for (i, pane) in self.panes.iter().enumerate() {
            pane.update(cx, |p, cx| p.set_active_pane(i == idx, cx));
        }
        cx.notify();
    }

    fn active_pane_entity(&self) -> Entity<PaneView> {
        self.panes[self.active_pane.min(self.panes.len() - 1)].clone()
    }

    fn active_editor(&self, cx: &App) -> Option<Entity<EditorView>> {
        self.active_pane_entity().read(cx).active_editor()
    }

    fn sync_outline(&self, cx: &mut Context<Self>) {
        if let Some(ed) = self.active_editor(cx) {
            let (title, symbols) = {
                let e = ed.read(cx);
                (e.buffer.title(), e.symbols().to_vec())
            };
            self.sidebar
                .update(cx, |sb, cx| sb.set_outline(title, symbols, cx));
        } else {
            self.sidebar
                .update(cx, |sb, cx| sb.set_outline(String::new(), Vec::new(), cx));
        }
    }

    fn reload_open_files(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        for path in paths {
            for pane in &self.panes {
                let editors = pane.read(cx).editors_for_path(path, cx);
                for ed in editors {
                    ed.update(cx, |e, cx| e.reload_from_disk(cx));
                    self.refresh_editor_git_diffs(ed, path.clone(), cx);
                }
            }
        }
        self.sync_outline(cx);
        cx.notify();
    }

    fn refresh_editor_git_diffs(
        &self,
        editor: Entity<EditorView>,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if !self.settings.editor.git_gutter_diff {
            return;
        }
        let root = self.workspace_root.clone();
        let rt = self.tokio_handle.clone();
        cx.spawn(async move |_this, cx| {
            let diffs = rt
                .spawn(async move { git::file_line_diffs(&root, &path).await })
                .await
                .unwrap_or_default();
            let _ = editor.update(cx, |e, cx| e.set_git_diffs(diffs, cx));
        })
        .detach();
    }

    fn toggle_zen_mode(&mut self, cx: &mut Context<Self>) {
        if !self.zen_mode {
            self.pre_zen_sidebar = self.show_sidebar && !self.sidebar_closing;
            self.pre_zen_bottom = self.show_bottom_panel && !self.bottom_closing;
            self.zen_mode = true;
            self.show_sidebar = false;
            self.sidebar_closing = false;
            self.show_bottom_panel = false;
            self.bottom_closing = false;
            self.set_status_message("✦ Zen Mode enabled (F11 to exit)");
        } else {
            self.zen_mode = false;
            if self.pre_zen_sidebar {
                self.open_sidebar(cx);
            }
            if self.pre_zen_bottom {
                self.open_bottom_panel(cx);
            }
            self.set_status_message("Exited Zen Mode");
        }
        cx.notify();
    }

    fn adjust_editor_zoom(&mut self, delta: f32, reset: bool, cx: &mut Context<Self>) {
        if reset {
            self.settings.editor.font_size = 13.5;
            self.settings.editor.line_height = 21.0;
        } else {
            self.settings.editor.font_size = (self.settings.editor.font_size + delta).clamp(9.0, 28.0);
            self.settings.editor.line_height = (self.settings.editor.font_size * 1.55).round();
        }
        let cfg = self.settings.editor.clone();
        for pane in &self.panes {
            pane.update(cx, |p, cx| p.set_config(cfg.clone(), cx));
        }
        self.settings_view.update(cx, |sv, cx| {
            sv.sync_settings(self.settings.clone(), self.theme.clone(), cx)
        });
        self.set_status_message(format!("Font size: {:.1} px", self.settings.editor.font_size));
        cx.notify();
    }

    fn toggle_minimap(&mut self, cx: &mut Context<Self>) {
        self.settings.editor.show_minimap = !self.settings.editor.show_minimap;
        let cfg = self.settings.editor.clone();
        for pane in &self.panes {
            pane.update(cx, |p, cx| p.set_config(cfg.clone(), cx));
        }
        self.settings_view.update(cx, |sv, cx| {
            sv.sync_settings(self.settings.clone(), self.theme.clone(), cx)
        });
        self.set_status_message(if self.settings.editor.show_minimap {
            "Minimap shown"
        } else {
            "Minimap hidden"
        });
        cx.notify();
    }

    fn cycle_tab_size(&mut self, cx: &mut Context<Self>) {
        self.settings.editor.tab_size = match self.settings.editor.tab_size {
            2 => 4,
            4 => 8,
            _ => 2,
        };
        let cfg = self.settings.editor.clone();
        for pane in &self.panes {
            pane.update(cx, |p, cx| p.set_config(cfg.clone(), cx));
        }
        self.settings_view.update(cx, |sv, cx| {
            sv.sync_settings(self.settings.clone(), self.theme.clone(), cx)
        });
        self.set_status_message(format!("Tab size: {} spaces", self.settings.editor.tab_size));
        cx.notify();
    }

    fn apply_workspace_edit(&mut self, ws_edit: WorkspaceEdit, cx: &mut Context<Self>) -> usize {
        let mut touched_files = 0usize;
        let Some(changes) = ws_edit.changes else {
            return 0;
        };
        for (uri, edits) in changes {
            let Ok(target_path) = uri_to_path(&uri) else {
                continue;
            };
            let mut applied_open = false;
            for pane in &self.panes {
                let editors = pane.read(cx).editors_for_path(&target_path, cx);
                for ed in editors {
                    applied_open = true;
                    ed.update(cx, |e, cx| {
                        let mut text = e.buffer.text();
                        let mut byte_edits: Vec<(usize, usize, String)> = edits
                            .iter()
                            .map(|edit| {
                                let s = e.buffer.lsp_pos_to_byte(
                                    edit.range.start.line,
                                    edit.range.start.character,
                                );
                                let end = e.buffer.lsp_pos_to_byte(
                                    edit.range.end.line,
                                    edit.range.end.character,
                                );
                                (s, end, edit.new_text.clone())
                            })
                            .collect();
                        byte_edits.sort_by(|a, b| b.0.cmp(&a.0));
                        for (s, end, rep) in byte_edits {
                            if end <= text.len() && s <= end {
                                text.replace_range(s..end, &rep);
                            }
                        }
                        e.apply_formatted_text(&text, cx);
                    });
                }
            }
            if !applied_open {
                if let Ok(mut buf) = oxide_editor::TextBuffer::from_file(&target_path) {
                    let mut text = buf.text();
                    let mut byte_edits: Vec<(usize, usize, String)> = edits
                        .iter()
                        .map(|edit| {
                            let s = buf.lsp_pos_to_byte(
                                edit.range.start.line,
                                edit.range.start.character,
                            );
                            let end = buf.lsp_pos_to_byte(
                                edit.range.end.line,
                                edit.range.end.character,
                            );
                            (s, end, edit.new_text.clone())
                        })
                        .collect();
                    byte_edits.sort_by(|a, b| b.0.cmp(&a.0));
                    for (s, end, rep) in byte_edits {
                        if end <= text.len() && s <= end {
                            text.replace_range(s..end, &rep);
                        }
                    }
                    buf.replace_all(&text);
                    let _ = buf.save();
                }
            }
            touched_files += 1;
        }
        touched_files
    }

    pub fn open_initial_file(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.open_file_in_active_pane(path, None, window, cx);
    }

    pub fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(window, cx);
    }

    fn open_file_in_active_pane(
        &mut self,
        path: &Path,
        cursor: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.active_pane_entity();
        let opened = pane.update(cx, |p, cx| p.open_file(path, window, cx));
        if let Ok(editor) = opened {
            let (lang, version, text) = {
                let ed = editor.read(cx);
                (ed.buffer.language(), ed.buffer.version(), ed.buffer.text())
            };
            if let Some((line, col)) = cursor {
                editor.update(cx, |e, cx| e.goto_position(line, col, cx));
            }
            let diags = self.lsp.diagnostics_for(path);
            editor.update(cx, |e, cx| e.set_diagnostics(diags, cx));

            let lsp = Arc::clone(&self.lsp);
            let path_owned = path.to_path_buf();
            self.tokio_handle.spawn(async move {
                lsp.notify_did_open(lang, &path_owned, version, text).await;
            });
            self.refresh_editor_git_diffs(editor.clone(), path.to_path_buf(), cx);
            self.sync_outline(cx);
            cx.notify();
        }
    }

    fn split_pane(&mut self, dir: SplitDirection, window: &mut Window, cx: &mut Context<Self>) {
        self.split_direction = dir;
        if self.panes.len() < 2 {
            let animations_enabled = self.settings.animations_enabled;
            let new_pane = cx.new(|cx| {
                PaneView::new(
                    self.settings.editor.clone(),
                    self.settings.recent_workspaces.clone(),
                    animations_enabled,
                    self.theme.clone(),
                    cx,
                )
            });
            let idx = self.panes.len();
            self.panes.push(new_pane.clone());
            self.subscribe_pane(idx, &new_pane, window, cx);
            self.set_active_pane(idx, cx);
        }
        cx.notify();
    }

    fn handle_editor_event(
        &mut self,
        event: EditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EditorEvent::CursorMoved => {
                cx.notify();
            }
            EditorEvent::RequestSaveAs => {
                self.palette
                    .update(cx, |p, cx| p.open(PaletteMode::SaveAs, window, cx));
            }
            EditorEvent::RequestLineBlame { path, line } => {
                let root = self.workspace_root.clone();
                let rt = self.tokio_handle.clone();
                let target_editor = self.active_editor(cx);
                cx.spawn(async move |_this, cx| {
                    let blame = rt
                        .spawn(async move { git::line_blame(&root, &path, line).await })
                        .await
                        .ok()
                        .flatten();
                    if let Some(ed) = target_editor {
                        let _ = ed.update(cx, |e, cx| e.set_line_blame(line, blame, cx));
                    }
                })
                .detach();
            }
            EditorEvent::BufferChanged {
                path,
                language,
                version,
                text,
            } => {
                if let Some(path) = path {
                    let lsp = Arc::clone(&self.lsp);
                    self.tokio_handle.spawn(async move {
                        lsp.notify_did_change(language, &path, version, text).await;
                    });
                }
                self.sync_outline(cx);
                cx.notify();
            }
            EditorEvent::Saved {
                path,
                language,
                text,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let path_clone = path.clone();
                self.tokio_handle.spawn(async move {
                    lsp.notify_did_save(language, &path_clone, text).await;
                });
                self.set_status_message(format!(
                    "Saved {}",
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file")
                ));
                if let Some(ed) = self.active_editor(cx) {
                    self.refresh_editor_git_diffs(ed, path.clone(), cx);
                }
                self.refresh_git(cx);
                cx.notify();
            }
            EditorEvent::RequestCompletion {
                path,
                language,
                line,
                col,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                let target_editor = self.active_editor(cx);
                cx.spawn(async move |_this, cx| {
                    let items = rt
                        .spawn(async move { lsp.completion(language, &path, line, col).await })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    if let Some(ed) = target_editor {
                        let _ = ed.update(cx, |e, cx| e.set_completions(items, cx));
                    }
                })
                .detach();
            }
            EditorEvent::RequestSignatureHelp {
                path,
                language,
                line,
                col,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                let target_editor = self.active_editor(cx);
                cx.spawn(async move |_this, cx| {
                    let hint = rt
                        .spawn(async move { lsp.signature_help(language, &path, line, col).await })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .flatten();
                    if let Some(ed) = target_editor {
                        let _ = ed.update(cx, |e, cx| e.set_signature_hint(hint, cx));
                    }
                })
                .detach();
            }
            EditorEvent::RequestHover {
                path,
                language,
                line,
                col,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                let target_editor = self.active_editor(cx);
                cx.spawn(async move |_this, cx| {
                    let hover = rt
                        .spawn(async move { lsp.hover(language, &path, line, col).await })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .flatten();
                    if let Some(ed) = target_editor {
                        let _ = ed.update(cx, |e, cx| e.set_hover(hover, cx));
                    }
                })
                .detach();
            }
            EditorEvent::RequestGotoDefinition {
                path,
                language,
                line,
                col,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                let window_handle = window.window_handle();
                cx.spawn(async move |this, cx| {
                    let locs = rt
                        .spawn(async move { lsp.goto_definition(language, &path, line, col).await })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    if let Some(first) = locs.first() {
                        if let Ok(target_path) = uri_to_path(&first.uri) {
                            let target_line = first.range.start.line as usize;
                            let target_col = first.range.start.character as usize;
                            let _ = window_handle.update(cx, |_, window, cx| {
                                let _ = this.update(cx, |ws, cx| {
                                    ws.open_file_in_active_pane(
                                        &target_path,
                                        Some((target_line, target_col)),
                                        window,
                                        cx,
                                    );
                                });
                            });
                        }
                    }
                })
                .detach();
            }
            EditorEvent::RequestReferences {
                path,
                language,
                line,
                col,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                let window_handle = window.window_handle();
                cx.spawn(async move |this, cx| {
                    let refs = rt
                        .spawn(async move { lsp.references(language, &path, line, col).await })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    let count = refs.len();
                    let _ = window_handle.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |ws, cx| {
                            ws.open_bottom_panel(cx);
                            ws.bottom_panel
                                .update(cx, |bp, cx| bp.set_references(refs, window, cx));
                            ws.set_status_message(format!("Found {count} references"));
                            cx.notify();
                        });
                    });
                })
                .detach();
            }
            EditorEvent::RequestCodeActions {
                path,
                language,
                line,
                col,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                let target_editor = self.active_editor(cx);
                cx.spawn(async move |this, cx| {
                    let actions = rt
                        .spawn(async move { lsp.code_actions(language, &path, line, col).await })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    if actions.is_empty() {
                        let _ = this.update(cx, |ws, cx| {
                            ws.set_status_message("No code actions available at cursor");
                            cx.notify();
                        });
                    } else if let Some(ed) = target_editor {
                        let _ = ed.update(cx, |e, cx| e.set_code_actions(actions, cx));
                    }
                })
                .detach();
            }
            EditorEvent::ApplyWorkspaceEdit(ws_edit) => {
                let files = self.apply_workspace_edit(ws_edit, cx);
                self.set_status_message(format!("Applied quick fix ({files} file(s))"));
                cx.notify();
            }
            EditorEvent::RequestFormat { path, language } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                let tab_size = self.settings.editor.tab_size as u32;
                let insert_spaces = self.settings.editor.insert_spaces;
                let target_editor = self.active_editor(cx);
                cx.spawn(async move |this, cx| {
                    let edits = rt
                        .spawn(async move {
                            lsp.format_document(language, &path, tab_size, insert_spaces)
                                .await
                        })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or_default();
                    if edits.is_empty() {
                        return;
                    }
                    if let Some(ed) = target_editor {
                        let _ = ed.update(cx, |e, cx| {
                            let mut text = e.buffer.text();
                            let mut byte_edits: Vec<(usize, usize, String)> = edits
                                .iter()
                                .map(|edit| {
                                    let s = e
                                        .buffer
                                        .lsp_pos_to_byte(edit.range.start.line, edit.range.start.character);
                                    let end = e
                                        .buffer
                                        .lsp_pos_to_byte(edit.range.end.line, edit.range.end.character);
                                    (s, end, edit.new_text.clone())
                                })
                                .collect();
                            byte_edits.sort_by(|a, b| b.0.cmp(&a.0));
                            for (s, end, replacement) in byte_edits {
                                if end <= text.len() && s <= end {
                                    text.replace_range(s..end, &replacement);
                                }
                            }
                            e.apply_formatted_text(&text, cx);
                        });
                    }
                    let _ = this.update(cx, |ws, cx| {
                        ws.set_status_message("Formatted document");
                        cx.notify();
                    });
                })
                .detach();
            }
            EditorEvent::RequestRename {
                path,
                language,
                line,
                col,
                new_name,
            } => {
                let lsp = Arc::clone(&self.lsp);
                let rt = self.tokio_handle.clone();
                cx.spawn(async move |this, cx| {
                    let edit = rt
                        .spawn(async move {
                            lsp.rename(language, &path, line, col, new_name).await
                        })
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .flatten();
                    if let Some(ws_edit) = edit {
                        let _ = this.update(cx, |ws, cx| {
                            let files = ws.apply_workspace_edit(ws_edit, cx);
                            ws.set_status_message(format!("Renamed symbol in {files} file(s)"));
                            cx.notify();
                        });
                    }
                })
                .detach();
            }
        }
    }

    fn apply_settings(&mut self, new_settings: Settings, cx: &mut Context<Self>) {
        let theme_changed = self.settings.theme != new_settings.theme;
        let anim_changed = self.settings.animations_enabled != new_settings.animations_enabled;
        self.settings = new_settings.clone();

        if theme_changed {
            self.theme = GpuiTheme::from_name(&self.settings.theme);
            let t = self.theme.clone();
            self.sidebar.update(cx, |s, cx| s.set_theme(t.clone(), cx));
            for pane in &self.panes {
                pane.update(cx, |p, cx| p.set_theme(t.clone(), cx));
            }
            self.bottom_panel
                .update(cx, |b, cx| b.set_theme(t.clone(), cx));
            self.palette.update(cx, |p, cx| p.set_theme(t, cx));
        }

        if anim_changed {
            self.motion_pill_gen = self.motion_pill_gen.wrapping_add(1);
            let enabled = self.settings.animations_enabled;
            self.sidebar
                .update(cx, |s, cx| s.set_animations_enabled(enabled, cx));
            self.bottom_panel
                .update(cx, |b, cx| b.set_animations_enabled(enabled, cx));
            self.palette
                .update(cx, |p, cx| p.set_animations_enabled(enabled, cx));
            for pane in &self.panes {
                pane.update(cx, |p, cx| p.set_animations_enabled(enabled, cx));
            }
        }

        let ed_cfg = self.settings.editor.clone();
        for pane in &self.panes {
            pane.update(cx, |p, cx| p.set_config(ed_cfg.clone(), cx));
        }
        let term_cfg = self.settings.terminal.clone();
        self.bottom_panel
            .update(cx, |b, cx| b.set_terminal_config(term_cfg, cx));

        cx.notify();
    }

    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.active_menu = None;
        let settings = self.settings.clone();
        let theme = self.theme.clone();
        self.settings_view
            .update(cx, |sv, cx| sv.open(settings, theme, window, cx));
    }

    fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        let next_theme = ThemePalette::by_name(&self.settings.theme).next().build();
        let next = next_theme.name.clone();
        self.settings.theme = next.clone();
        self.theme = GpuiTheme::from_name(&next);
        let t = self.theme.clone();
        self.sidebar.update(cx, |s, cx| s.set_theme(t.clone(), cx));
        for pane in &self.panes {
            pane.update(cx, |p, cx| p.set_theme(t.clone(), cx));
        }
        self.bottom_panel
            .update(cx, |b, cx| b.set_theme(t.clone(), cx));
        self.palette.update(cx, |p, cx| p.set_theme(t.clone(), cx));
        self.settings_view
            .update(cx, |sv, cx| sv.sync_settings(self.settings.clone(), t, cx));
        self.set_status_message(format!("Theme: {next}"));
        cx.notify();
    }

    fn set_status_message(&mut self, msg: impl Into<String>) {
        self.status_message = Some(msg.into());
        self.status_toast_gen = self.status_toast_gen.wrapping_add(1);
    }

    fn toggle_animations(&mut self, cx: &mut Context<Self>) {
        let enabled = !self.settings.animations_enabled;
        self.settings.animations_enabled = enabled;
        self.motion_pill_gen = self.motion_pill_gen.wrapping_add(1);
        self.sidebar
            .update(cx, |s, cx| s.set_animations_enabled(enabled, cx));
        self.bottom_panel
            .update(cx, |b, cx| b.set_animations_enabled(enabled, cx));
        self.palette
            .update(cx, |p, cx| p.set_animations_enabled(enabled, cx));
        for pane in &self.panes {
            pane.update(cx, |p, cx| p.set_animations_enabled(enabled, cx));
        }
        self.settings_view.update(cx, |sv, cx| {
            sv.sync_settings(self.settings.clone(), self.theme.clone(), cx)
        });
        self.set_status_message(if enabled {
            "✦ UI animations enabled"
        } else {
            "○ UI animations disabled"
        });
        cx.notify();
    }

    fn open_sidebar(&mut self, cx: &mut Context<Self>) {
        if !self.show_sidebar || self.sidebar_closing {
            self.show_sidebar = true;
            self.sidebar_closing = false;
            self.sidebar_anim_gen = self.sidebar_anim_gen.wrapping_add(1);
            cx.notify();
        }
    }

    fn close_sidebar(&mut self, cx: &mut Context<Self>) {
        if !self.show_sidebar || self.sidebar_closing {
            return;
        }
        if !self.settings.animations_enabled {
            self.show_sidebar = false;
            self.sidebar_closing = false;
            cx.notify();
            return;
        }
        self.sidebar_closing = true;
        self.sidebar_anim_gen = self.sidebar_anim_gen.wrapping_add(1);
        let expected = self.sidebar_anim_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(205))
                .await;
            let _ = this.update(cx, |ws, cx| {
                if ws.sidebar_closing && ws.sidebar_anim_gen == expected {
                    ws.show_sidebar = false;
                    ws.sidebar_closing = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_sidebar_visibility(&mut self, cx: &mut Context<Self>) {
        if self.show_sidebar && !self.sidebar_closing {
            self.close_sidebar(cx);
        } else {
            self.open_sidebar(cx);
        }
    }

    fn open_bottom_panel(&mut self, cx: &mut Context<Self>) {
        if !self.show_bottom_panel || self.bottom_closing {
            self.show_bottom_panel = true;
            self.bottom_closing = false;
            self.bottom_anim_gen = self.bottom_anim_gen.wrapping_add(1);
            cx.notify();
        }
    }

    fn close_bottom_panel(&mut self, cx: &mut Context<Self>) {
        if !self.show_bottom_panel || self.bottom_closing {
            return;
        }
        if !self.settings.animations_enabled {
            self.show_bottom_panel = false;
            self.bottom_closing = false;
            cx.notify();
            return;
        }
        self.bottom_closing = true;
        self.bottom_anim_gen = self.bottom_anim_gen.wrapping_add(1);
        let expected = self.bottom_anim_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(205))
                .await;
            let _ = this.update(cx, |ws, cx| {
                if ws.bottom_closing && ws.bottom_anim_gen == expected {
                    ws.show_bottom_panel = false;
                    ws.bottom_closing = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_bottom_visibility(&mut self, cx: &mut Context<Self>) {
        if self.show_bottom_panel && !self.bottom_closing {
            self.close_bottom_panel(cx);
        } else {
            self.open_bottom_panel(cx);
        }
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        match self.settings.save() {
            Ok(path) => {
                self.set_status_message(format!("Saved settings to {}", path.display()));
            }
            Err(err) => {
                self.set_status_message(format!("Failed to save settings: {err}"));
            }
        }
        cx.notify();
    }

    fn execute_menu_action(
        &mut self,
        action: MenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.active_menu = None;
        match action {
            MenuAction::NewFile => {
                self.execute_palette_command(PaletteCommand::NewFile, window, cx)
            }
            MenuAction::OpenFolder => {
                self.execute_palette_command(PaletteCommand::OpenFolderPrompt, window, cx)
            }
            MenuAction::SaveFile => {
                self.execute_palette_command(PaletteCommand::SaveFile, window, cx)
            }
            MenuAction::SaveFileAs => {
                self.execute_palette_command(PaletteCommand::SaveFileAs, window, cx)
            }
            MenuAction::OpenSettings => self.open_settings(window, cx),
            MenuAction::SaveSettings => self.save_settings(cx),
            MenuAction::CloseTab => {
                let pane = self.active_pane_entity();
                pane.update(cx, |p, cx| p.close_active_tab(cx));
            }
            MenuAction::Quit => cx.quit(),
            MenuAction::Undo => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::Undo), cx);
                }
            }
            MenuAction::Redo => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::Redo), cx);
                }
            }
            MenuAction::Find => {
                self.execute_palette_command(PaletteCommand::ToggleFind, window, cx)
            }
            MenuAction::SearchInFiles => {
                self.execute_palette_command(PaletteCommand::FocusSearch, window, cx)
            }
            MenuAction::ToggleComment => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::ToggleComment), cx);
                }
            }
            MenuAction::DeleteLine => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::DeleteLine), cx);
                }
            }
            MenuAction::SelectAll => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::SelectAll), cx);
                }
            }
            MenuAction::AddCursorAbove => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::AddCursorAbove), cx);
                }
            }
            MenuAction::AddCursorBelow => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::AddCursorBelow), cx);
                }
            }
            MenuAction::SelectNextOccurrence => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::SelectNextOccurrence), cx);
                }
            }
            MenuAction::CommandPalette => {
                self.palette
                    .update(cx, |p, cx| p.open(PaletteMode::Commands, window, cx));
            }
            MenuAction::QuickOpen => {
                self.palette
                    .update(cx, |p, cx| p.open(PaletteMode::QuickOpen, window, cx));
            }
            MenuAction::GotoSymbol => {
                self.execute_palette_command(PaletteCommand::GotoSymbol, window, cx);
            }
            MenuAction::GotoLine => {
                self.execute_palette_command(PaletteCommand::GotoLine, window, cx);
            }
            MenuAction::ToggleSidebar => self.toggle_sidebar_visibility(cx),
            MenuAction::ToggleBottomPanel => self.toggle_bottom_visibility(cx),
            MenuAction::ToggleZenMode => self.toggle_zen_mode(cx),
            MenuAction::ToggleMinimap => self.toggle_minimap(cx),
            MenuAction::ZoomIn => self.adjust_editor_zoom(1.0, false, cx),
            MenuAction::ZoomOut => self.adjust_editor_zoom(-1.0, false, cx),
            MenuAction::ResetZoom => self.adjust_editor_zoom(0.0, true, cx),
            MenuAction::SplitRight => self.split_pane(SplitDirection::Horizontal, window, cx),
            MenuAction::SplitDown => self.split_pane(SplitDirection::Vertical, window, cx),
            MenuAction::CycleTheme => self.cycle_theme(cx),
            MenuAction::ToggleAnimations => self.toggle_animations(cx),
            MenuAction::GotoDefinition => {
                self.execute_palette_command(PaletteCommand::GotoDefinition, window, cx)
            }
            MenuAction::FindReferences => {
                self.execute_palette_command(PaletteCommand::FindReferences, window, cx)
            }
            MenuAction::CodeAction => {
                self.execute_palette_command(PaletteCommand::CodeAction, window, cx)
            }
            MenuAction::ShowHover => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::ShowHover), cx);
                }
            }
            MenuAction::FormatDocument => {
                self.execute_palette_command(PaletteCommand::FormatDocument, window, cx)
            }
            MenuAction::FoldAll => {
                self.execute_palette_command(PaletteCommand::FoldAll, window, cx)
            }
            MenuAction::UnfoldAll => {
                self.execute_palette_command(PaletteCommand::UnfoldAll, window, cx)
            }
            MenuAction::RunTask(idx) => {
                self.execute_palette_command(PaletteCommand::RunTask(idx), window, cx)
            }
            MenuAction::FocusOutput => {
                self.open_bottom_panel(cx);
                self.bottom_panel
                    .update(cx, |b, cx| b.set_tab(BottomTab::Output, window, cx));
            }
            MenuAction::FocusTerminal => {
                self.execute_palette_command(PaletteCommand::FocusTerminal, window, cx)
            }
            MenuAction::NewTerminal => {
                self.execute_palette_command(PaletteCommand::NewTerminal, window, cx)
            }
            MenuAction::FocusProblems => {
                self.execute_palette_command(PaletteCommand::FocusProblems, window, cx)
            }
            MenuAction::AboutOxide => {
                self.set_status_message("Oxide IDE v0.1.0 — Built in Rust with GPUI");
            }
        }
        cx.notify();
    }

    fn execute_palette_command(
        &mut self,
        cmd: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            PaletteCommand::NewFile => {
                let pane = self.active_pane_entity();
                pane.update(cx, |p, cx| {
                    p.open_untitled(window, cx);
                });
            }
            PaletteCommand::SaveFile => {
                if let Some(ed) = self.active_editor(cx) {
                    window.defer(cx, move |_, cx| {
                        ed.update(cx, |e, cx| e.save(cx));
                    });
                }
            }
            PaletteCommand::SaveFileAs => {
                self.palette
                    .update(cx, |p, cx| p.open(PaletteMode::SaveAs, window, cx));
            }
            PaletteCommand::OpenFolderPrompt => {
                self.palette
                    .update(cx, |p, cx| p.open(PaletteMode::OpenFolder, window, cx));
            }
            PaletteCommand::ToggleZenMode => self.toggle_zen_mode(cx),
            PaletteCommand::ToggleMinimap => self.toggle_minimap(cx),
            PaletteCommand::ZoomIn => self.adjust_editor_zoom(1.0, false, cx),
            PaletteCommand::ZoomOut => self.adjust_editor_zoom(-1.0, false, cx),
            PaletteCommand::ResetZoom => self.adjust_editor_zoom(0.0, true, cx),
            PaletteCommand::SelectLanguage => {
                self.palette
                    .update(cx, |p, cx| p.open(PaletteMode::SelectLanguage, window, cx));
            }
            PaletteCommand::SplitRight => self.split_pane(SplitDirection::Horizontal, window, cx),
            PaletteCommand::SplitDown => self.split_pane(SplitDirection::Vertical, window, cx),
            PaletteCommand::ToggleSidebar => {
                self.toggle_sidebar_visibility(cx);
            }
            PaletteCommand::ToggleBottomPanel => {
                self.toggle_bottom_visibility(cx);
            }
            PaletteCommand::FocusSearch => {
                self.open_sidebar(cx);
                self.sidebar
                    .update(cx, |s, cx| s.set_mode(SidebarMode::Search, cx));
                let fh = self.sidebar.read(cx).focus_handle(cx);
                window.focus(&fh);
                cx.notify();
            }
            PaletteCommand::FocusTerminal => {
                self.open_bottom_panel(cx);
                self.bottom_panel
                    .update(cx, |b, cx| b.set_tab(BottomTab::Terminal, window, cx));
            }
            PaletteCommand::NewTerminal => {
                self.open_bottom_panel(cx);
                self.bottom_panel.update(cx, |b, cx| b.new_terminal(cx));
                let fh = self.bottom_panel.read(cx).focus_handle(cx);
                window.focus(&fh);
            }
            PaletteCommand::FocusProblems => {
                self.open_bottom_panel(cx);
                self.bottom_panel
                    .update(cx, |b, cx| b.set_tab(BottomTab::Problems, window, cx));
            }
            PaletteCommand::GotoSymbol => {
                let symbols = self
                    .active_editor(cx)
                    .map(|ed| ed.read(cx).symbols().to_vec())
                    .unwrap_or_default();
                self.palette
                    .update(cx, |p, cx| p.open_symbols(symbols, window, cx));
            }
            PaletteCommand::GotoLine => {
                self.palette
                    .update(cx, |p, cx| p.open(PaletteMode::GotoLine, window, cx));
            }
            PaletteCommand::ToggleFind => {
                if let Some(ed) = self.active_editor(cx) {
                    ed.update(cx, |e, cx| {
                        e.find.open = !e.find.open;
                        e.find.recompute(&e.buffer);
                        cx.notify();
                    });
                }
            }
            PaletteCommand::FoldAll => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::FoldAll), cx);
                }
            }
            PaletteCommand::UnfoldAll => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::UnfoldAll), cx);
                }
            }
            PaletteCommand::FormatDocument => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::FormatDocument), cx);
                }
            }
            PaletteCommand::GotoDefinition => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::GotoDefinition), cx);
                }
            }
            PaletteCommand::FindReferences => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::FindReferences), cx);
                }
            }
            PaletteCommand::CodeAction => {
                if let Some(ed) = self.active_editor(cx) {
                    let fh = ed.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    window.dispatch_action(Box::new(crate::actions::CodeAction), cx);
                }
            }
            PaletteCommand::CycleTheme => self.cycle_theme(cx),
            PaletteCommand::ToggleAnimations => self.toggle_animations(cx),
            PaletteCommand::OpenSettings => self.open_settings(window, cx),
            PaletteCommand::SaveSettings => self.save_settings(cx),
            PaletteCommand::RunTask(idx) => {
                let task = self
                    .bottom_panel
                    .read(cx)
                    .available_tasks()
                    .get(idx)
                    .cloned();
                if let Some(task) = task {
                    self.open_bottom_panel(cx);
                    self.bottom_panel
                        .update(cx, |b, cx| b.execute_task(task, cx));
                    cx.notify();
                }
            }
        }
    }

    fn render_activity_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let active_mode = self.sidebar.read(cx).mode;
        let animate = self.settings.animations_enabled;
        let sidebar_visible = self.show_sidebar && !self.sidebar_closing;
        let bottom_visible = self.show_bottom_panel && !self.bottom_closing;
        let act_gen = self.activity_anim_gen;

        let active_pill = |active: bool, key: &'static str| {
            let pill = div()
                .w(px(3.0))
                .h(px(20.0))
                .rounded(px(2.0))
                .bg(if active { theme.accent } else { theme.background });
            if active && animate {
                pill.with_animation(
                    (key, act_gen),
                    micro_spring_anim(),
                    |el, delta| el.h(px(22.0 * delta)).opacity(delta.clamp(0.0, 1.0)),
                )
                .into_any_element()
            } else {
                pill.into_any_element()
            }
        };

        div()
            .w(px(48.0))
            .h_full()
            .py(px(8.0))
            .bg(theme.background)
            .border_r_1()
            .border_color(theme.border)
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    // Explorer
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .child(active_pill(
                                sidebar_visible && active_mode == SidebarMode::Explorer,
                                "act-pill-explorer",
                            ))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if sidebar_visible && active_mode == SidebarMode::Explorer {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_color(
                                        if sidebar_visible && active_mode == SidebarMode::Explorer {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        },
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            if this.show_sidebar
                                                && !this.sidebar_closing
                                                && this.sidebar.read(cx).mode
                                                    == SidebarMode::Explorer
                                            {
                                                this.close_sidebar(cx);
                                            } else {
                                                this.activity_anim_gen =
                                                    this.activity_anim_gen.wrapping_add(1);
                                                this.open_sidebar(cx);
                                                this.sidebar.update(cx, |s, cx| {
                                                    s.set_mode(SidebarMode::Explorer, cx)
                                                });
                                            }
                                            cx.notify();
                                        }),
                                    )
                                    .child("▤"),
                            ),
                    )
                    // Search
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .child(active_pill(
                                sidebar_visible && active_mode == SidebarMode::Search,
                                "act-pill-search",
                            ))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if sidebar_visible && active_mode == SidebarMode::Search {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_color(
                                        if sidebar_visible && active_mode == SidebarMode::Search {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        },
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.activity_anim_gen =
                                                this.activity_anim_gen.wrapping_add(1);
                                            this.open_sidebar(cx);
                                            this.sidebar
                                                .update(cx, |s, cx| s.set_mode(SidebarMode::Search, cx));
                                            cx.notify();
                                        }),
                                    )
                                    .child("⌕"),
                            ),
                    )
                    // Git
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .child(active_pill(
                                sidebar_visible && active_mode == SidebarMode::Git,
                                "act-pill-git",
                            ))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if sidebar_visible && active_mode == SidebarMode::Git {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_color(
                                        if sidebar_visible && active_mode == SidebarMode::Git {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        },
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.activity_anim_gen =
                                                this.activity_anim_gen.wrapping_add(1);
                                            this.open_sidebar(cx);
                                            this.sidebar
                                                .update(cx, |s, cx| s.set_mode(SidebarMode::Git, cx));
                                            cx.notify();
                                        }),
                                    )
                                    .child("⎇"),
                            ),
                    )
                    // Outline (Document Symbols)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .child(active_pill(
                                sidebar_visible && active_mode == SidebarMode::Outline,
                                "act-pill-outline",
                            ))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if sidebar_visible && active_mode == SidebarMode::Outline {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_color(
                                        if sidebar_visible && active_mode == SidebarMode::Outline {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        },
                                    )
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.activity_anim_gen =
                                                this.activity_anim_gen.wrapping_add(1);
                                            this.open_sidebar(cx);
                                            this.sync_outline(cx);
                                            this.sidebar
                                                .update(cx, |s, cx| s.set_mode(SidebarMode::Outline, cx));
                                            cx.notify();
                                        }),
                                    )
                                    .child("§"),
                            ),
                    )
                    // Terminal toggle
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(3.0))
                            .child(active_pill(bottom_visible, "act-pill-term"))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(if bottom_visible {
                                        theme.elevated_surface
                                    } else {
                                        theme.background
                                    })
                                    .text_color(if bottom_visible {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, window, cx| {
                                            this.toggle_bottom_visibility(cx);
                                            if this.show_bottom_panel && !this.bottom_closing {
                                                this.bottom_panel.update(cx, |b, cx| {
                                                    b.set_tab(BottomTab::Terminal, window, cx)
                                                });
                                            }
                                            cx.notify();
                                        }),
                                    )
                                    .child(">_"),
                            ),
                    ),
            )
            // Bottom icons: Command Palette, Settings Gear & Theme toggle
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w(px(36.0))
                            .h(px(36.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(theme.text_muted)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.palette.update(cx, |p, cx| {
                                        p.open(PaletteMode::Commands, window, cx)
                                    });
                                }),
                            )
                            .child("⌘"),
                    )
                    .child(
                        div()
                            .w(px(36.0))
                            .h(px(36.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(if self.settings_view.read(cx).visible {
                                theme.accent
                            } else {
                                theme.text_muted
                            })
                            .bg(if self.settings_view.read(cx).visible {
                                theme.accent_muted
                            } else {
                                theme.background
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| this.open_settings(window, cx)),
                            )
                            .child("⚙"),
                    )
                    .child(
                        div()
                            .w(px(36.0))
                            .h(px(36.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(theme.text_muted)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| this.cycle_theme(cx)),
                            )
                            .child("◐"),
                    ),
            )
    }
}

impl Render for WorkspaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let ui_font: SharedString = self.settings.ui_font_family.clone().into();
        let animations_enabled = self.settings.animations_enabled;

        // Collect live status bar & title bar metrics
        let (cursor, cursor_count, language, active_file) = if let Some(ed) = self.active_editor(cx)
        {
            let e = ed.read(cx);
            (
                e.buffer.primary_cursor_pos(),
                e.buffer.selections().len(),
                e.buffer.language(),
                Some(e.buffer.title()),
            )
        } else {
            (CursorPos::default(), 1, LanguageId::PlainText, None)
        };
        let (error_count, warning_count) = self.lsp.diagnostic_counts();
        let lsp_state = if language == LanguageId::PlainText {
            LspServerState::Idle
        } else {
            self.lsp.state_for(language)
        };

        let workspace_name = self
            .workspace_root
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| self.workspace_root.display().to_string());

        let title_props = TitleBarProps {
            workspace_name,
            active_file,
            active_menu: self.active_menu,
            animations_enabled,
            motion_pill_gen: self.motion_pill_gen,
            show_sidebar: self.show_sidebar && !self.sidebar_closing,
            show_bottom_panel: self.show_bottom_panel && !self.bottom_closing,
            is_maximized: window.is_maximized(),
        };

        let title_actions = TitleBarActions {
            on_menu_click: {
                let entity = cx.entity().clone();
                Box::new(move |menu, _, _, cx| {
                    entity.update(cx, |this, cx| {
                        if this.active_menu == Some(menu) {
                            this.active_menu = None;
                        } else {
                            this.active_menu = Some(menu);
                            this.menu_anim_gen = this.menu_anim_gen.wrapping_add(1);
                        }
                        cx.notify();
                    });
                })
            },
            on_quick_open: Box::new(cx.listener(|this, _, window, cx| {
                this.active_menu = None;
                this.palette
                    .update(cx, |p, cx| p.open(PaletteMode::QuickOpen, window, cx));
            })),
            on_toggle_sidebar: Box::new(cx.listener(|this, _, _, cx| {
                this.active_menu = None;
                this.toggle_sidebar_visibility(cx);
            })),
            on_toggle_bottom: Box::new(cx.listener(|this, _, _, cx| {
                this.active_menu = None;
                this.toggle_bottom_visibility(cx);
            })),
            on_split_right: Box::new(cx.listener(|this, _, window, cx| {
                this.active_menu = None;
                this.split_pane(SplitDirection::Horizontal, window, cx);
            })),
            on_toggle_animations: Box::new(cx.listener(|this, _, _, cx| {
                this.active_menu = None;
                this.toggle_animations(cx);
            })),
            on_cycle_theme: Box::new(cx.listener(|this, _, _, cx| {
                this.active_menu = None;
                this.cycle_theme(cx);
            })),
        };

        let task_labels: Vec<String> = self
            .bottom_panel
            .read(cx)
            .available_tasks()
            .iter()
            .map(|t| t.label.clone())
            .collect();

        let status_data = StatusBarData {
            git_branch: self.git_status.branch.clone(),
            git_ahead: self.git_status.ahead,
            git_behind: self.git_status.behind,
            error_count,
            warning_count,
            lsp_state,
            cursor,
            cursor_count,
            language,
            tab_size: self.settings.editor.tab_size,
            zen_mode: self.zen_mode,
            status_message: self.status_message.clone(),
            animations_enabled,
            toast_anim_gen: self.status_toast_gen,
        };

        let status_actions = StatusBarActions {
            on_git_click: Box::new(cx.listener(|this, _, _, cx| {
                this.open_sidebar(cx);
                this.sidebar
                    .update(cx, |s, cx| s.set_mode(SidebarMode::Git, cx));
                cx.notify();
            })),
            on_problems_click: Box::new(cx.listener(|this, _, window, cx| {
                this.open_bottom_panel(cx);
                this.bottom_panel
                    .update(cx, |b, cx| b.set_tab(BottomTab::Problems, window, cx));
                cx.notify();
            })),
            on_zen_click: Box::new(cx.listener(|this, _, _, cx| {
                this.toggle_zen_mode(cx);
            })),
            on_cursor_click: Box::new(cx.listener(|this, _, window, cx| {
                this.palette
                    .update(cx, |p, cx| p.open(PaletteMode::GotoLine, window, cx));
            })),
            on_indent_click: Box::new(cx.listener(|this, _, _, cx| {
                this.cycle_tab_size(cx);
            })),
            on_language_click: Box::new(cx.listener(|this, _, window, cx| {
                this.palette
                    .update(cx, |p, cx| p.open(PaletteMode::SelectLanguage, window, cx));
            })),
        };

        let panes_is_vertical = self.split_direction == SplitDirection::Vertical;

        let sidebar_width = self.sidebar_width;
        let bottom_height = self.bottom_panel_height;
        let is_resizing_sidebar = self.resizing == ResizeTarget::Sidebar;
        let is_resizing_bottom = self.resizing == ResizeTarget::BottomPanel;
        let accent_color = theme.accent;

        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.text)
            .font_family(ui_font)
            .track_focus(&self.focus_handle)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                match this.resizing {
                    ResizeTarget::None => {}
                    ResizeTarget::Sidebar => {
                        let x: f32 = ev.position.x.into();
                        let delta = x - this.resize_start_coord;
                        this.sidebar_width = (this.resize_start_size + delta).clamp(180.0, 520.0);
                        cx.notify();
                    }
                    ResizeTarget::BottomPanel => {
                        let y: f32 = ev.position.y.into();
                        let delta = this.resize_start_coord - y;
                        this.bottom_panel_height =
                            (this.resize_start_size + delta).clamp(120.0, 520.0);
                        let h = this.bottom_panel_height;
                        this.bottom_panel
                            .update(cx, |b, _| b.resize_for_panel_height(h));
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resizing != ResizeTarget::None {
                        this.resizing = ResizeTarget::None;
                        cx.notify();
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.palette
                    .update(cx, |p, cx| p.open(PaletteMode::Commands, window, cx));
            }))
            .on_action(cx.listener(|this, _: &OpenQuickOpen, window, cx| {
                this.palette
                    .update(cx, |p, cx| p.open(PaletteMode::QuickOpen, window, cx));
            }))
            .on_action(cx.listener(|this, _: &OpenSymbolOutline, window, cx| {
                this.execute_palette_command(PaletteCommand::GotoSymbol, window, cx);
            }))
            .on_action(cx.listener(|this, _: &GotoLine, window, cx| {
                this.execute_palette_command(PaletteCommand::GotoLine, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.execute_palette_command(PaletteCommand::FocusSearch, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                let pane = this.active_pane_entity();
                pane.update(cx, |p, cx| p.next_tab(window, cx));
                this.sync_outline(cx);
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                let pane = this.active_pane_entity();
                pane.update(cx, |p, cx| p.prev_tab(window, cx));
                this.sync_outline(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.toggle_sidebar_visibility(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleBottomPanel, _, cx| {
                this.toggle_bottom_visibility(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleAnimations, _, cx| {
                this.toggle_animations(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusTerminal, window, cx| {
                this.open_bottom_panel(cx);
                this.bottom_panel
                    .update(cx, |b, cx| b.set_tab(BottomTab::Terminal, window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FocusProblems, window, cx| {
                this.open_bottom_panel(cx);
                this.bottom_panel
                    .update(cx, |b, cx| b.set_tab(BottomTab::Problems, window, cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewFile, window, cx| {
                let pane = this.active_pane_entity();
                pane.update(cx, |p, cx| {
                    p.open_untitled(window, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &SaveFile, window, cx| {
                if let Some(ed) = this.active_editor(cx) {
                    window.defer(cx, move |_, cx| {
                        ed.update(cx, |e, cx| e.save(cx));
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &SaveFileAs, window, cx| {
                this.palette
                    .update(cx, |p, cx| p.open(PaletteMode::SaveAs, window, cx));
            }))
            .on_action(cx.listener(|this, _: &ToggleZenMode, _, cx| {
                this.toggle_zen_mode(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMinimap, _, cx| {
                this.toggle_minimap(cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                this.adjust_editor_zoom(1.0, false, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.adjust_editor_zoom(-1.0, false, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| {
                this.adjust_editor_zoom(0.0, true, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseActiveTab, _, cx| {
                let pane = this.active_pane_entity();
                pane.update(cx, |p, cx| p.close_active_tab(cx));
            }))
            .on_action(cx.listener(|this, _: &SplitRight, window, cx| {
                this.split_pane(SplitDirection::Horizontal, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SplitDown, window, cx| {
                this.split_pane(SplitDirection::Vertical, window, cx);
            }))
            .on_action(cx.listener(|this, _: &CycleTheme, _, cx| {
                this.cycle_theme(cx);
            }))
            .on_action(cx.listener(|this, _: &SaveSettings, _, cx| {
                this.save_settings(cx);
            }))
            .on_action(cx.listener(|this, _: &DismissOverlay, _, cx| {
                this.active_menu = None;
                this.palette.update(cx, |p, cx| p.close(cx));
                this.settings_view.update(cx, |sv, cx| sv.close(cx));
                cx.notify();
            }))
            .on_action(cx.listener(|_this, _: &Quit, _, cx| {
                cx.quit();
            }))
            // Custom GPU-rendered Title Bar (replaces default OS window chrome)
            .child(render_title_bar(&title_props, &theme, title_actions))
            // Main horizontal workbench body
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .when(!self.zen_mode, |body| body.child(self.render_activity_bar(cx)))
                    .when(self.show_sidebar, |body| {
                        let closing = self.sidebar_closing;
                        let anim_id = self.sidebar_anim_gen;
                        let sidebar_box = div()
                            .h_full()
                            .w(px(sidebar_width))
                            .overflow_hidden()
                            .child(self.sidebar.clone());
                        let sidebar_el = if animations_enabled && !is_resizing_sidebar {
                            if closing {
                                sidebar_box
                                    .with_animation(
                                        ("sidebar-close-anim", anim_id),
                                        panel_close_anim(),
                                        move |el, delta| {
                                            let inv = 1.0 - delta;
                                            el.w(px(sidebar_width * inv))
                                                .ml(px(-18.0 * delta))
                                                .opacity(inv)
                                        },
                                    )
                                    .into_any_element()
                            } else {
                                sidebar_box
                                    .with_animation(
                                        ("sidebar-open-anim", anim_id),
                                        panel_slide_anim(),
                                        move |el, delta| {
                                            el.w(px(sidebar_width * delta))
                                                .ml(px(-24.0 * (1.0 - delta)))
                                                .opacity(delta)
                                        },
                                    )
                                    .into_any_element()
                            }
                        } else {
                            sidebar_box.into_any_element()
                        };

                        // Draggable vertical resize sash between Sidebar and Editor
                        let sash = div()
                            .id("sidebar-resize-sash")
                            .w(px(4.0))
                            .h_full()
                            .cursor_col_resize()
                            .bg(if is_resizing_sidebar {
                                accent_color
                            } else {
                                theme.border
                            })
                            .hover(move |s| s.bg(accent_color))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.resizing = ResizeTarget::Sidebar;
                                    this.resize_start_coord = ev.position.x.into();
                                    this.resize_start_size = this.sidebar_width;
                                    cx.notify();
                                }),
                            );

                        body.child(sidebar_el).child(sash)
                    })
                    // Center column: Editor split panes + Resizable Bottom panel
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_1()
                                    .w_full()
                                    .flex()
                                    .map(|container| {
                                        if panes_is_vertical {
                                            container.flex_col()
                                        } else {
                                            container.flex_row()
                                        }
                                    })
                                    .overflow_hidden()
                                    .children(self.panes.iter().map(|pane| {
                                        div()
                                            .flex_1()
                                            .size_full()
                                            .overflow_hidden()
                                            .child(pane.clone())
                                    })),
                            )
                            .when(self.show_bottom_panel, |col| {
                                // Draggable horizontal resize sash between Editor and Bottom Panel
                                let h_sash = div()
                                    .id("bottom-resize-sash")
                                    .h(px(4.0))
                                    .w_full()
                                    .cursor_row_resize()
                                    .bg(if is_resizing_bottom {
                                        accent_color
                                    } else {
                                        theme.border
                                    })
                                    .hover(move |s| s.bg(accent_color))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.resizing = ResizeTarget::BottomPanel;
                                            this.resize_start_coord = ev.position.y.into();
                                            this.resize_start_size = this.bottom_panel_height;
                                            cx.notify();
                                        }),
                                    );

                                let closing = self.bottom_closing;
                                let anim_id = self.bottom_anim_gen;
                                let panel_box = div()
                                    .w_full()
                                    .h(px(bottom_height))
                                    .overflow_hidden()
                                    .child(self.bottom_panel.clone());
                                let panel_el = if animations_enabled && !is_resizing_bottom {
                                    if closing {
                                        panel_box
                                            .with_animation(
                                                ("bottom-panel-close-anim", anim_id),
                                                panel_close_anim(),
                                                move |el, delta| {
                                                    let inv = 1.0 - delta;
                                                    el.h(px(bottom_height * inv))
                                                        .mt(px(14.0 * delta))
                                                        .opacity(inv)
                                                },
                                            )
                                            .into_any_element()
                                    } else {
                                        panel_box
                                            .with_animation(
                                                ("bottom-panel-open-anim", anim_id),
                                                panel_slide_anim(),
                                                move |el, delta| {
                                                    el.h(px(bottom_height * delta))
                                                        .mt(px(18.0 * (1.0 - delta)))
                                                        .opacity(delta)
                                                },
                                            )
                                            .into_any_element()
                                    }
                                } else {
                                    panel_box.into_any_element()
                                };

                                col.child(h_sash).child(panel_el)
                            }),
                    ),
            )
            // Interactive Bottom Status Bar
            .child(render_status_bar(&status_data, &theme, status_actions))
            // Active VS Code top-bar dropdown menu overlay
            .when_some(self.active_menu, |root, menu| {
                let entity = cx.entity().clone();
                root.child(render_top_menu_dropdown(
                    menu,
                    &task_labels,
                    animations_enabled,
                    self.menu_anim_gen,
                    &theme,
                    move |action, _, window, cx| {
                        entity.update(cx, |this, cx| {
                            this.execute_menu_action(action, window, cx);
                        });
                    },
                    cx.listener(|this, _, _, cx| {
                        this.active_menu = None;
                        cx.notify();
                    }),
                ))
            })
            // Modal Settings menu overlay
            .child(self.settings_view.clone())
            // Modal Command Palette / Quick Open overlay
            .child(self.palette.clone())
    }
}
