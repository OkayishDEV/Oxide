use crate::editor_view::{EditorEvent, EditorView};
use crate::motion::{micro_spring_anim, quick_slide_anim};
use crate::theme::GpuiTheme;
use gpui::{
    AnimationExt, App, Context, Entity, EventEmitter, Focusable, FontWeight, IntoElement,
    MouseButton, Subscription, Window, div, prelude::*, px,
};
use oxide_core::{EditorConfig, LanguageId};
use oxide_editor::TextBuffer;
use std::path::{Path, PathBuf};

/// Direction for splitting editor panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    None,
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone)]
pub enum PaneEvent {
    Activated,
    Editor(EditorEvent),
    RequestSplit(SplitDirection),
    RequestNewFile,
    RequestOpenFolder,
    RequestQuickOpen,
    RequestOpenSettings,
    OpenRecentWorkspace(PathBuf),
}

/// A tabbed container hosting one or more `EditorView` entities.
pub struct PaneView {
    pub tabs: Vec<Entity<EditorView>>,
    pub active_tab: usize,
    subscriptions: Vec<Subscription>,
    config: EditorConfig,
    recent_workspaces: Vec<PathBuf>,
    animations_enabled: bool,
    tab_anim_gen: usize,
    theme: GpuiTheme,
    is_active_pane: bool,
}

impl EventEmitter<PaneEvent> for PaneView {}

impl PaneView {
    pub fn new(
        config: EditorConfig,
        recent_workspaces: Vec<PathBuf>,
        animations_enabled: bool,
        theme: GpuiTheme,
        _cx: &mut Context<Self>,
    ) -> Self {
        Self {
            tabs: Vec::new(),
            active_tab: 0,
            subscriptions: Vec::new(),
            config,
            recent_workspaces,
            animations_enabled,
            tab_anim_gen: 0,
            theme,
            is_active_pane: true,
        }
    }

    pub fn set_recent_workspaces(&mut self, recent: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.recent_workspaces = recent;
        cx.notify();
    }

    pub fn next_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() > 1 {
            self.active_tab = (self.active_tab + 1) % self.tabs.len();
            self.tab_anim_gen = self.tab_anim_gen.wrapping_add(1);
            if let Some(ed) = self.tabs.get(self.active_tab) {
                let fh = ed.read(cx).focus_handle(cx);
                window.focus(&fh);
            }
            cx.notify();
        }
    }

    pub fn prev_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() > 1 {
            self.active_tab = self
                .active_tab
                .checked_sub(1)
                .unwrap_or(self.tabs.len() - 1);
            self.tab_anim_gen = self.tab_anim_gen.wrapping_add(1);
            if let Some(ed) = self.tabs.get(self.active_tab) {
                let fh = ed.read(cx).focus_handle(cx);
                window.focus(&fh);
            }
            cx.notify();
        }
    }

    pub fn set_animations_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.animations_enabled = enabled;
        for tab in &self.tabs {
            tab.update(cx, |ed, cx| ed.set_animations_enabled(enabled, cx));
        }
        cx.notify();
    }

    pub fn set_config(&mut self, config: EditorConfig, cx: &mut Context<Self>) {
        self.config = config.clone();
        for tab in &self.tabs {
            tab.update(cx, |ed, cx| ed.set_config(config.clone(), cx));
        }
        cx.notify();
    }

    pub fn set_active_pane(&mut self, active: bool, cx: &mut Context<Self>) {
        self.is_active_pane = active;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: GpuiTheme, cx: &mut Context<Self>) {
        self.theme = theme.clone();
        for tab in &self.tabs {
            tab.update(cx, |ed, cx| ed.set_theme(theme.clone(), cx));
        }
        cx.notify();
    }

    pub fn active_editor(&self) -> Option<Entity<EditorView>> {
        self.tabs.get(self.active_tab).cloned()
    }

    /// Open a file into a tab (or focus it if already open in this pane).
    pub fn open_file(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<Entity<EditorView>> {
        if let Some(existing_idx) = self
            .tabs
            .iter()
            .position(|tab| tab.read(cx).buffer.path() == Some(path))
        {
            self.active_tab = existing_idx;
            let ed = self.tabs[existing_idx].clone();
            let fh = ed.read(cx).focus_handle(cx);
            window.focus(&fh);
            cx.notify();
            return Ok(ed);
        }

        let buffer = TextBuffer::from_file(path)?;
        Ok(self.add_buffer(buffer, window, cx))
    }

    pub fn open_untitled(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<EditorView> {
        let buffer = TextBuffer::new_empty(LanguageId::PlainText);
        self.add_buffer(buffer, window, cx)
    }

    pub fn add_buffer(
        &mut self,
        buffer: TextBuffer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<EditorView> {
        let config = self.config.clone();
        let theme = self.theme.clone();
        let animations_enabled = self.animations_enabled;
        let editor = cx.new(|cx| EditorView::new(buffer, config, animations_enabled, theme, cx));
        let sub = cx.subscribe(&editor, |_this, _ed, event: &EditorEvent, cx| {
            cx.emit(PaneEvent::Editor(event.clone()));
        });
        self.subscriptions.push(sub);
        self.tabs.push(editor.clone());
        self.active_tab = self.tabs.len() - 1;
        self.tab_anim_gen = self.tab_anim_gen.wrapping_add(1);
        let fh = editor.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
        editor
    }

    pub fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        if index < self.subscriptions.len() {
            let _ = self.subscriptions.remove(index);
        }
        if self.active_tab >= self.tabs.len() && !self.tabs.is_empty() {
            self.active_tab = self.tabs.len() - 1;
        }
        cx.notify();
    }

    pub fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if !self.tabs.is_empty() {
            self.close_tab(self.active_tab, cx);
        }
    }

    pub fn editors_for_path(&self, path: &PathBuf, cx: &App) -> Vec<Entity<EditorView>> {
        self.tabs
            .iter()
            .filter(|tab| tab.read(cx).buffer.path() == Some(path.as_path()))
            .cloned()
            .collect()
    }
}

impl Render for PaneView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.editor_background)
            .border_1()
            .border_color(if self.is_active_pane {
                theme.border
            } else {
                theme.background
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if !this.is_active_pane {
                        cx.emit(PaneEvent::Activated);
                    }
                }),
            )
            // Tab bar
            .child(
                div()
                    .h(px(34.0))
                    .w_full()
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h_full()
                            .overflow_hidden()
                            .children(self.tabs.iter().enumerate().map(|(idx, tab)| {
                                let ed = tab.read(cx);
                                let title = ed.buffer.title();
                                let lang = ed.buffer.language();
                                let dirty = ed.buffer.is_dirty();
                                let active = idx == self.active_tab;
                                let (lang_badge, badge_color) = match lang {
                                    LanguageId::Rust => ("RS", theme.warning),
                                    LanguageId::TypeScript | LanguageId::Tsx => ("TS", theme.info),
                                    LanguageId::JavaScript => ("JS", theme.warning),
                                    LanguageId::Python => ("PY", theme.git_added),
                                    LanguageId::Go => ("GO", theme.hint),
                                    LanguageId::Json => ("{}", theme.warning),
                                    LanguageId::Markdown => ("MD", theme.accent),
                                    LanguageId::PlainText => ("·", theme.text_subtle),
                                };
                                let label = if dirty {
                                    format!("● {title}")
                                } else {
                                    title
                                };

                                let active_bar = div()
                                    .h(px(2.0))
                                    .w_full()
                                    .bg(if active {
                                        theme.accent
                                    } else {
                                        theme.tab_inactive_bg
                                    });
                                let top_accent = if active && self.animations_enabled {
                                    active_bar
                                        .with_animation(
                                            ("tab-accent-bar", self.tab_anim_gen),
                                            micro_spring_anim(),
                                            |el, delta| {
                                                el.mx(px(28.0 * (1.0 - delta).max(0.0)))
                                                    .opacity(delta.clamp(0.0, 1.0))
                                            },
                                        )
                                        .into_any_element()
                                } else {
                                    active_bar.into_any_element()
                                };

                                div()
                                    .id(("editor-tab", idx))
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .bg(if active {
                                        theme.tab_active_bg
                                    } else {
                                        theme.tab_inactive_bg
                                    })
                                    .border_r_1()
                                    .border_color(theme.border)
                                    .child(top_accent)
                                    .child(
                                        div()
                                            .flex_1()
                                            .px(px(12.0))
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(8.0))
                                            .cursor_pointer()
                                            .text_size(px(12.5))
                                            .text_color(if active {
                                                theme.text
                                            } else {
                                                theme.text_muted
                                            })
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, window, cx| {
                                                    this.active_tab = idx;
                                                    this.tab_anim_gen =
                                                        this.tab_anim_gen.wrapping_add(1);
                                                    if let Some(ed) = this.tabs.get(idx) {
                                                        let fh = ed.read(cx).focus_handle(cx);
                                                        window.focus(&fh);
                                                    }
                                                    cx.emit(PaneEvent::Activated);
                                                    cx.notify();
                                                }),
                                            )
                                            .on_mouse_down(
                                                MouseButton::Middle,
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.close_tab(idx, cx);
                                                }),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(9.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(badge_color)
                                                    .child(lang_badge),
                                            )
                                            .child(label)
                                            .child(
                                                div()
                                                    .px(px(4.0))
                                                    .rounded(px(3.0))
                                                    .text_size(px(11.0))
                                                    .text_color(theme.text_subtle)
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.close_tab(idx, cx);
                                                        }),
                                                    )
                                                    .child("×"),
                                            ),
                                    )
                            })),
                    )
                    // Split pane quick buttons
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .pr(px(8.0))
                            .text_size(px(12.0))
                            .text_color(theme.text_muted)
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|_, _, _, cx| {
                                            cx.stop_propagation();
                                            cx.emit(PaneEvent::RequestSplit(
                                                SplitDirection::Horizontal,
                                            ));
                                        }),
                                    )
                                    .child("⬓"),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|_, _, _, cx| {
                                            cx.stop_propagation();
                                            cx.emit(PaneEvent::RequestSplit(
                                                SplitDirection::Vertical,
                                            ));
                                        }),
                                    )
                                    .child("⬒"),
                            ),
                    ),
            )
            // Active editor or welcome empty state
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .map(|container| {
                        if let Some(editor) = self.active_editor() {
                            if self.animations_enabled {
                                container.child(
                                    div()
                                        .size_full()
                                        .child(editor)
                                        .with_animation(
                                            ("pane-tab-slide", self.tab_anim_gen),
                                            quick_slide_anim(),
                                            |el, delta| {
                                                el.mt(px(10.0 * (1.0 - delta))).opacity(delta)
                                            },
                                        ),
                                )
                            } else {
                                container.child(editor)
                            }
                        } else {
                            let hover_bg = theme.hover_bg;
                            let recents = self.recent_workspaces.clone();
                            let action_card =
                                |icon: &'static str, title: &'static str, shortcut: &'static str, event: PaneEvent| {
                                    div()
                                        .w(px(164.0))
                                        .p(px(12.0))
                                        .rounded(px(8.0))
                                        .bg(theme.surface)
                                        .border_1()
                                        .border_color(theme.border)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(hover_bg))
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.0))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |_, _, _, cx| {
                                                cx.stop_propagation();
                                                cx.emit(event.clone());
                                            }),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .text_size(px(14.0))
                                                        .text_color(theme.accent)
                                                        .child(icon),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(theme.text_subtle)
                                                        .child(shortcut),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text)
                                                .child(title),
                                        )
                                };

                            container.child(
                                div()
                                    .size_full()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(18.0))
                                    .px(px(24.0))
                                    .text_color(theme.text_muted)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(24.0))
                                                            .text_color(theme.accent)
                                                            .child("◆"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(26.0))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(theme.text)
                                                            .child("OXIDE"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(theme.text_muted)
                                                    .child("GPU-Accelerated General-Purpose IDE in Rust"),
                                            ),
                                    )
                                    // Quick action cards
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(10.0))
                                            .child(action_card(
                                                "+",
                                                "New File",
                                                "Ctrl+N",
                                                PaneEvent::RequestNewFile,
                                            ))
                                            .child(action_card(
                                                "⌕",
                                                "Quick Open",
                                                "Ctrl+P",
                                                PaneEvent::RequestQuickOpen,
                                            ))
                                            .child(action_card(
                                                "▤",
                                                "Open Folder",
                                                "Workspace",
                                                PaneEvent::RequestOpenFolder,
                                            ))
                                            .child(action_card(
                                                "⚙",
                                                "Settings",
                                                "Ctrl+,",
                                                PaneEvent::RequestOpenSettings,
                                            )),
                                    )
                                    // Recent workspaces list
                                    .when(!recents.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .w(px(520.0))
                                                .mt(px(4.0))
                                                .p(px(12.0))
                                                .rounded(px(8.0))
                                                .bg(theme.surface)
                                                .border_1()
                                                .border_color(theme.border)
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(
                                                    div()
                                                        .pb(px(4.0))
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.text_subtle)
                                                        .child("RECENT WORKSPACES"),
                                                )
                                                .children(recents.into_iter().take(5).map(|ws_path| {
                                                    let name = ws_path
                                                        .file_name()
                                                        .and_then(|n| n.to_str())
                                                        .unwrap_or("workspace")
                                                        .to_string();
                                                    let full = ws_path.display().to_string();
                                                    div()
                                                        .px(px(8.0))
                                                        .py(px(5.0))
                                                        .rounded(px(5.0))
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(hover_bg))
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap(px(12.0))
                                                        .on_mouse_down(
                                                            MouseButton::Left,
                                                            cx.listener(move |_, _, _, cx| {
                                                                cx.stop_propagation();
                                                                cx.emit(
                                                                    PaneEvent::OpenRecentWorkspace(
                                                                        ws_path.clone(),
                                                                    ),
                                                                );
                                                            }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(12.5))
                                                                .font_weight(FontWeight::MEDIUM)
                                                                .text_color(theme.accent)
                                                                .child(name),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .text_color(theme.text_subtle)
                                                                .overflow_hidden()
                                                                .child(full),
                                                        )
                                                })),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(theme.text_subtle)
                                            .child("Ctrl+Shift+F Search in Files  •  Ctrl+Shift+O Go to Symbol  •  Ctrl+G Go to Line  •  Ctrl+` Terminal"),
                                    ),
                            )
                        }
                    }),
            )
    }
}
