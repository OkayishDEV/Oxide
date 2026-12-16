use crate::motion::{micro_spring_anim, quick_slide_anim};
use crate::theme::{GpuiTheme, rgb_u32_to_hsla};
use gpui::{
    AnimationExt, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle,
    IntoElement, KeyDownEvent, MouseButton, SharedString, StyledText, UniformListScrollHandle,
    Window, div, prelude::*, px, uniform_list,
};
use oxide_core::{TaskConfig, TaskRegistry, TerminalConfig};
use oxide_lsp::{DiagnosticEntry, DiagnosticSeverity, ReferenceLocation};
use oxide_terminal::{TaskOutputLine, TaskStream, TerminalSession, run_task};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Terminal,
    Problems,
    References,
    Output,
}

#[derive(Debug, Clone)]
pub enum BottomPanelEvent {
    JumpToLocation {
        path: PathBuf,
        line: usize,
        col: usize,
    },
}

struct TerminalTab {
    title: String,
    session: TerminalSession,
}

/// Tabbed bottom panel: Multi-tab Integrated PTY Terminal, LSP Problems panel,
/// LSP References panel, and Task Output runner.
pub struct BottomPanelView {
    pub active_tab: BottomTab,
    workspace_root: PathBuf,
    tokio_handle: tokio::runtime::Handle,
    terminal_config: TerminalConfig,
    terminals: Vec<TerminalTab>,
    active_terminal: usize,
    next_terminal_num: usize,
    last_pty_rows: u16,
    last_pty_cols: u16,
    diagnostics: Vec<DiagnosticEntry>,
    references: Vec<ReferenceLocation>,
    tasks: TaskRegistry,
    output_lines: Vec<TaskOutputLine>,
    problems_scroll: UniformListScrollHandle,
    references_scroll: UniformListScrollHandle,
    animations_enabled: bool,
    tab_anim_gen: usize,
    focus_handle: FocusHandle,
    theme: GpuiTheme,
}

impl EventEmitter<BottomPanelEvent> for BottomPanelView {}

impl Focusable for BottomPanelView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BottomPanelView {
    pub fn new(
        workspace_root: PathBuf,
        tokio_handle: tokio::runtime::Handle,
        terminal_config: TerminalConfig,
        animations_enabled: bool,
        theme: GpuiTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let tasks = TaskRegistry::discover(&workspace_root);
        let mut view = Self {
            active_tab: BottomTab::Terminal,
            workspace_root,
            tokio_handle,
            terminal_config,
            terminals: Vec::new(),
            active_terminal: 0,
            next_terminal_num: 1,
            last_pty_rows: 12,
            last_pty_cols: 120,
            diagnostics: Vec::new(),
            references: Vec::new(),
            tasks,
            output_lines: Vec::new(),
            problems_scroll: UniformListScrollHandle::new(),
            references_scroll: UniformListScrollHandle::new(),
            animations_enabled,
            tab_anim_gen: 0,
            focus_handle: cx.focus_handle(),
            theme,
        };
        view.new_terminal(cx);
        view
    }

    pub fn set_animations_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.animations_enabled = enabled;
        cx.notify();
    }

    pub fn set_terminal_config(&mut self, config: TerminalConfig, cx: &mut Context<Self>) {
        self.terminal_config = config;
        cx.notify();
    }

    pub fn set_workspace(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.workspace_root = root.clone();
        self.tasks = TaskRegistry::discover(&root);
        self.terminals.clear();
        self.active_terminal = 0;
        self.next_terminal_num = 1;
        self.new_terminal(cx);
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: GpuiTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    pub fn set_diagnostics(&mut self, diagnostics: Vec<DiagnosticEntry>, cx: &mut Context<Self>) {
        self.diagnostics = diagnostics;
        cx.notify();
    }

    pub fn set_references(
        &mut self,
        refs: Vec<ReferenceLocation>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.references = refs;
        self.set_tab(BottomTab::References, window, cx);
    }

    pub fn set_tab(&mut self, tab: BottomTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_tab != tab {
            self.tab_anim_gen = self.tab_anim_gen.wrapping_add(1);
        }
        self.active_tab = tab;
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub fn available_tasks(&self) -> &[TaskConfig] {
        &self.tasks.tasks
    }

    /// Resize all open PTY sessions to match the current panel height in pixels.
    pub fn resize_for_panel_height(&mut self, panel_height_px: f32) {
        let usable = (panel_height_px - 48.0).max(60.0);
        let rows = ((usable / 18.0).floor() as u16).clamp(4, 60);
        let cols = self.last_pty_cols;
        if rows != self.last_pty_rows {
            self.last_pty_rows = rows;
            for tab in &self.terminals {
                let _ = tab.session.resize(rows, cols);
            }
        }
    }

    pub fn new_terminal(&mut self, cx: &mut Context<Self>) {
        match TerminalSession::spawn(
            &self.workspace_root,
            self.terminal_config.shell.as_deref(),
            self.last_pty_rows,
            self.last_pty_cols,
            self.terminal_config.scrollback_lines,
        ) {
            Ok(session) => {
                let mut rev_rx = session.revision_rx.clone();
                let title = format!("Shell {}", self.next_terminal_num);
                self.next_terminal_num += 1;
                self.terminals.push(TerminalTab { title, session });
                self.active_terminal = self.terminals.len() - 1;
                self.active_tab = BottomTab::Terminal;

                cx.spawn(async move |this, cx| {
                    while rev_rx.changed().await.is_ok() {
                        let updated = this.update(cx, |_panel, cx| {
                            cx.notify();
                        });
                        if updated.is_err() {
                            break;
                        }
                    }
                })
                .detach();
                cx.notify();
            }
            Err(err) => {
                self.output_lines.push(TaskOutputLine {
                    stream: TaskStream::Stderr,
                    text: format!("Terminal startup failed: {err}"),
                });
                cx.notify();
            }
        }
    }

    pub fn close_terminal(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.terminals.len() {
            self.terminals.remove(idx);
            if self.active_terminal >= self.terminals.len() && !self.terminals.is_empty() {
                self.active_terminal = self.terminals.len() - 1;
            }
            cx.notify();
        }
    }

    fn active_terminal_session(&self) -> Option<&TerminalSession> {
        self.terminals.get(self.active_terminal).map(|t| &t.session)
    }

    pub fn execute_task(&mut self, task: TaskConfig, cx: &mut Context<Self>) {
        self.active_tab = BottomTab::Output;
        self.output_lines.clear();
        let root = self.workspace_root.clone();
        let handle = self.tokio_handle.clone();

        let rx_result = {
            let _guard = handle.enter();
            run_task(task, &root)
        };

        match rx_result {
            Ok(mut rx) => {
                cx.spawn(async move |this, cx| {
                    while let Some(line) = rx.recv().await {
                        let ok = this.update(cx, |panel, cx| {
                            panel.output_lines.push(line);
                            if panel.output_lines.len() > 2000 {
                                panel.output_lines.remove(0);
                            }
                            cx.notify();
                        });
                        if ok.is_err() {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(err) => {
                self.output_lines.push(TaskOutputLine {
                    stream: TaskStream::Stderr,
                    text: format!("Failed to start task: {err}"),
                });
            }
        }
        cx.notify();
    }

    fn handle_terminal_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab != BottomTab::Terminal {
            return;
        }
        let Some(term) = self.active_terminal_session() else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        // Ctrl+Shift+V paste clipboard into PTY
        if (mods.control || mods.platform) && mods.shift && key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard() {
                if let Some(text) = item.text() {
                    let _ = term.write_str(&text);
                    cx.notify();
                }
            }
            return;
        }

        if mods.control && key.len() == 1 {
            let b = key.as_bytes()[0].to_ascii_lowercase();
            if (b'a'..=b'z').contains(&b) {
                let ctrl_byte = b - b'a' + 1;
                let _ = term.write_bytes(&[ctrl_byte]);
                cx.notify();
                return;
            }
        }

        let seq: Option<&[u8]> = match key {
            "enter" => Some(b"\r"),
            "backspace" => Some(b"\x7f"),
            "tab" => Some(b"\t"),
            "escape" => Some(b"\x1b"),
            "up" => Some(b"\x1b[A"),
            "down" => Some(b"\x1b[B"),
            "right" => Some(b"\x1b[C"),
            "left" => Some(b"\x1b[D"),
            "home" => Some(b"\x1b[H"),
            "end" => Some(b"\x1b[F"),
            "delete" => Some(b"\x1b[3~"),
            "pageup" => Some(b"\x1b[5~"),
            "pagedown" => Some(b"\x1b[6~"),
            _ => None,
        };

        if let Some(bytes) = seq {
            let _ = term.write_bytes(bytes);
        } else if !mods.control && !mods.platform {
            if let Some(ch) = &event.keystroke.key_char {
                let _ = term.write_str(ch);
            }
        }
        cx.notify();
    }

    fn render_terminal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let default_fg = theme.raw.colors.terminal_fg.rgb_u32();
        let default_bg = theme.raw.colors.terminal_bg.rgb_u32();
        let ansi_palette = theme.terminal_palette_u32;
        let font_family: SharedString = self.terminal_config.font_family.clone().into();
        let font_size = self.terminal_config.font_size;

        let Some(term) = self.active_terminal_session() else {
            return div()
                .flex_1()
                .w_full()
                .bg(theme.terminal_bg)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(5.0))
                        .bg(theme.accent_muted)
                        .text_size(px(12.0))
                        .text_color(theme.accent)
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| this.new_terminal(cx)),
                        )
                        .child("+ Open New Terminal"),
                )
                .into_any_element();
        };

        let (rows, cursor_row, cursor_col) = {
            let screen = term.screen.lock();
            (screen.visible_lines(), screen.cursor_row, screen.cursor_col)
        };

        div()
            .flex_1()
            .w_full()
            .p(px(8.0))
            .bg(theme.terminal_bg)
            .text_color(theme.terminal_fg)
            .font_family(font_family)
            .text_size(px(font_size))
            .flex()
            .flex_col()
            .overflow_hidden()
            .children(rows.into_iter().enumerate().map(|(r_idx, cells)| {
                let mut line = String::with_capacity(cells.len());
                let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
                for (c_idx, cell) in cells.iter().enumerate() {
                    let start = line.len();
                    line.push(cell.ch);
                    let end = line.len();
                    let is_cursor = r_idx == cursor_row && c_idx == cursor_col;
                    if is_cursor {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                background_color: Some(theme.cursor),
                                color: Some(theme.terminal_bg),
                                ..Default::default()
                            },
                        ));
                    } else if cell.fg != oxide_terminal::AnsiColor::Default
                        || cell.bg != oxide_terminal::AnsiColor::Default
                        || cell.bold
                    {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: if cell.fg != oxide_terminal::AnsiColor::Default {
                                    Some(rgb_u32_to_hsla(
                                        cell.fg.to_rgb_u32(default_fg, &ansi_palette),
                                    ))
                                } else {
                                    None
                                },
                                background_color: if cell.bg != oxide_terminal::AnsiColor::Default {
                                    Some(rgb_u32_to_hsla(
                                        cell.bg.to_rgb_u32(default_bg, &ansi_palette),
                                    ))
                                } else {
                                    None
                                },
                                font_weight: if cell.bold {
                                    Some(FontWeight::BOLD)
                                } else {
                                    None
                                },
                                ..Default::default()
                            },
                        ));
                    }
                }
                div()
                    .h(px(18.0))
                    .w_full()
                    .child(StyledText::new(line).with_highlights(highlights))
            }))
            .into_any_element()
    }

    fn render_problems(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let count = self.diagnostics.len();

        if count == 0 {
            return div()
                .flex_1()
                .w_full()
                .p(px(14.0))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("No problems detected in workspace.")
                .into_any_element();
        }

        div()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .child(
                uniform_list(
                    "oxide-problems-list",
                    count,
                    cx.processor(move |this, range: Range<usize>, _window, cx| {
                        let hover_bg = this.theme.hover_bg;
                        range
                            .filter_map(|idx| this.diagnostics.get(idx).cloned().map(|d| (idx, d)))
                            .map(|(idx, diag)| {
                                let (badge, color) = match diag.severity {
                                    DiagnosticSeverity::Error => ("✕", this.theme.error),
                                    DiagnosticSeverity::Warning => ("▲", this.theme.warning),
                                    DiagnosticSeverity::Information => ("ℹ", this.theme.info),
                                    DiagnosticSeverity::Hint => ("•", this.theme.hint),
                                };
                                let rel = diag
                                    .path
                                    .strip_prefix(&this.workspace_root)
                                    .unwrap_or(&diag.path)
                                    .display()
                                    .to_string();
                                let path = diag.path.clone();
                                let line = diag.line as usize;
                                let col = diag.col as usize;

                                div()
                                    .id(("problem-row", idx))
                                    .h(px(26.0))
                                    .w_full()
                                    .px(px(12.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .text_size(px(12.0))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_, _, _, cx| {
                                            cx.emit(BottomPanelEvent::JumpToLocation {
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
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(div().text_color(color).child(badge))
                                            .child(
                                                div()
                                                    .text_color(this.theme.text)
                                                    .child(diag.message),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_color(this.theme.text_muted)
                                            .child(format!("{rel}:{}:{}", line + 1, col + 1)),
                                    )
                            })
                            .collect()
                    }),
                )
                .size_full()
                .track_scroll(self.problems_scroll.clone()),
            )
            .into_any_element()
    }

    fn render_references(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let count = self.references.len();

        if count == 0 {
            return div()
                .flex_1()
                .w_full()
                .p(px(14.0))
                .text_size(px(12.5))
                .text_color(theme.text_muted)
                .child("Press Shift+F12 on any symbol to find all references.")
                .into_any_element();
        }

        div()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .child(
                uniform_list(
                    "oxide-references-list",
                    count,
                    cx.processor(move |this, range: Range<usize>, _window, cx| {
                        let hover_bg = this.theme.hover_bg;
                        range
                            .filter_map(|idx| this.references.get(idx).cloned().map(|r| (idx, r)))
                            .map(|(idx, loc)| {
                                let rel = loc
                                    .path
                                    .strip_prefix(&this.workspace_root)
                                    .unwrap_or(&loc.path)
                                    .display()
                                    .to_string();
                                let path = loc.path.clone();
                                let line = loc.line;
                                let col = loc.col;

                                div()
                                    .id(("ref-row", idx))
                                    .h(px(26.0))
                                    .w_full()
                                    .px(px(12.0))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(hover_bg))
                                    .text_size(px(12.0))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_, _, _, cx| {
                                            cx.emit(BottomPanelEvent::JumpToLocation {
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
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(div().text_color(this.theme.accent).child("↳"))
                                            .child(div().text_color(this.theme.text).child(rel)),
                                    )
                                    .child(
                                        div()
                                            .text_color(this.theme.text_muted)
                                            .child(format!("Ln {}, Col {}", line + 1, col + 1)),
                                    )
                            })
                            .collect()
                    }),
                )
                .size_full()
                .track_scroll(self.references_scroll.clone()),
            )
            .into_any_element()
    }

    fn render_output(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let font_family: SharedString = self.terminal_config.font_family.clone().into();

        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .bg(theme.terminal_bg)
            .child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .bg(theme.surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .text_size(px(11.5))
                    .child(div().text_color(theme.text_muted).child("Run Task:"))
                    .children(self.tasks.tasks.iter().take(6).cloned().map(|task| {
                        let label = task.label.clone();
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(theme.elevated_surface)
                            .text_color(theme.accent)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    this.execute_task(task.clone(), cx);
                                }),
                            )
                            .child(format!("▶ {label}"))
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .p(px(8.0))
                    .overflow_hidden()
                    .font_family(font_family)
                    .text_size(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(self.output_lines.iter().rev().take(24).rev().map(|line| {
                        let color = match line.stream {
                            TaskStream::Info => theme.accent,
                            TaskStream::Stdout => theme.terminal_fg,
                            TaskStream::Stderr => theme.error,
                        };
                        div().text_color(color).child(line.text.clone())
                    })),
            )
    }
}

impl Render for BottomPanelView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let hover_bg = theme.hover_bg;
        let fh = self.focus_handle.clone();
        let problem_count = self.diagnostics.len();
        let ref_count = self.references.len();

        let animate = self.animations_enabled;
        let anim_id = self.tab_anim_gen;

        let tab_btn = |label: String, tab: BottomTab, active: bool, key: &'static str| {
            let underline = div()
                .h(px(2.0))
                .w_full()
                .rounded(px(1.0))
                .bg(if active { theme.accent } else { theme.surface });
            let animated_underline = if active && animate {
                underline
                    .with_animation(
                        (key, anim_id),
                        micro_spring_anim(),
                        |el, delta| {
                            el.opacity(delta.clamp(0.0, 1.0))
                                .mx(px(16.0 * (1.0 - delta).max(0.0)))
                        },
                    )
                    .into_any_element()
            } else {
                underline.into_any_element()
            };

            div()
                .px(px(10.0))
                .pt(px(5.0))
                .pb(px(3.0))
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .text_size(px(11.5))
                .text_color(if active { theme.text } else { theme.text_muted })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.set_tab(tab, window, cx);
                    }),
                )
                .child(label)
                .child(animated_underline)
        };

        let tab_term = tab_btn(
            "TERMINAL".into(),
            BottomTab::Terminal,
            self.active_tab == BottomTab::Terminal,
            "bt-tab-term",
        );
        let tab_prob = tab_btn(
            format!("PROBLEMS ({problem_count})"),
            BottomTab::Problems,
            self.active_tab == BottomTab::Problems,
            "bt-tab-prob",
        );
        let tab_refs = tab_btn(
            format!("REFERENCES ({ref_count})"),
            BottomTab::References,
            self.active_tab == BottomTab::References,
            "bt-tab-refs",
        );
        let tab_out = tab_btn(
            "OUTPUT / TASKS".into(),
            BottomTab::Output,
            self.active_tab == BottomTab::Output,
            "bt-tab-out",
        );

        let body = div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .map(|el| match self.active_tab {
                BottomTab::Terminal => el.child(self.render_terminal(cx)),
                BottomTab::Problems => el.child(self.render_problems(cx)),
                BottomTab::References => el.child(self.render_references(cx)),
                BottomTab::Output => el.child(self.render_output(cx)),
            });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.surface)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_terminal_key))
            .on_mouse_down(MouseButton::Left, move |_, window, _| {
                window.focus(&fh);
            })
            // Panel tab strip + multi-terminal selector controls
            .child(
                div()
                    .h(px(32.0))
                    .w_full()
                    .px(px(8.0))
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
                            .gap(px(4.0))
                            .child(tab_term)
                            .child(tab_prob)
                            .child(tab_refs)
                            .child(tab_out),
                    )
                    .when(self.active_tab == BottomTab::Terminal, |bar| {
                        bar.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .text_size(px(11.0))
                                .children(self.terminals.iter().enumerate().map(|(idx, t)| {
                                    let active = idx == self.active_terminal;
                                    div()
                                        .id(("term-pill", idx))
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .bg(if active {
                                            theme.accent_muted
                                        } else {
                                            theme.background
                                        })
                                        .text_color(if active {
                                            theme.accent
                                        } else {
                                            theme.text_muted
                                        })
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.0))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.active_terminal = idx;
                                                window.focus(&this.focus_handle);
                                                cx.notify();
                                            }),
                                        )
                                        .child(t.title.clone())
                                        .child(
                                            div()
                                                .text_color(theme.text_subtle)
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.close_terminal(idx, cx);
                                                    }),
                                                )
                                                .child("×"),
                                        )
                                }))
                                .child(
                                    div()
                                        .id("term-add-btn")
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .bg(theme.elevated_surface)
                                        .text_color(theme.text)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.new_terminal(cx);
                                            }),
                                        )
                                        .child("+"),
                                )
                                .child(
                                    div()
                                        .id("term-clear-btn")
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .text_color(theme.text_muted)
                                        .hover(move |s| s.bg(hover_bg))
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(t) = this.active_terminal_session() {
                                                    let _ = t.write_bytes(&[0x0c]); // Ctrl+L clear
                                                }
                                                cx.notify();
                                            }),
                                        )
                                        .child("Clear"),
                                ),
                        )
                    }),
            )
            // Tab body with smooth upward glide
            .child(if animate {
                body.with_animation(
                    ("bottom-tab-body", anim_id),
                    quick_slide_anim(),
                    |el, delta| el.mt(px(12.0 * (1.0 - delta))).opacity(delta),
                )
                .into_any_element()
            } else {
                body.into_any_element()
            })
    }
}
