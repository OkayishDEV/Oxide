use crate::motion::{modal_exit_anim, modal_spring_anim, quick_slide_anim, spring_overshoot};
use crate::theme::{GpuiTheme, hex_to_hsla};
use gpui::{
    AnimationExt, App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, IntoElement,
    KeyDownEvent, MouseButton, SharedString, Window, div, prelude::*, px,
};
use oxide_core::{LanguageId, Settings, Theme};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCategory {
    Appearance,
    Editor,
    Terminal,
    LanguageServers,
}

impl SettingsCategory {
    const ALL: &'static [SettingsCategory] = &[
        Self::Appearance,
        Self::Editor,
        Self::Terminal,
        Self::LanguageServers,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Editor => "Editor",
            Self::Terminal => "Terminal",
            Self::LanguageServers => "Language Servers",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Appearance => "◐",
            Self::Editor => "✎",
            Self::Terminal => ">_",
            Self::LanguageServers => "⚡",
        }
    }
}

#[derive(Debug, Clone)]
pub enum SettingsEvent {
    Changed(Settings),
    Save(Settings),
    Close,
}

/// Interactive Settings menu modal (`Ctrl/Cmd+,` or Activity Bar gear icon).
/// Changes apply live across the IDE and can be persisted to `settings.json`.
pub struct SettingsView {
    pub visible: bool,
    closing: bool,
    category: SettingsCategory,
    settings: Settings,
    theme: GpuiTheme,
    open_anim_gen: usize,
    cat_anim_gen: usize,
    focus_handle: FocusHandle,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

impl Focusable for SettingsView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SettingsView {
    pub fn new(settings: Settings, theme: GpuiTheme, cx: &mut Context<Self>) -> Self {
        Self {
            visible: false,
            closing: false,
            category: SettingsCategory::Appearance,
            settings,
            theme,
            open_anim_gen: 0,
            cat_anim_gen: 0,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn sync_settings(&mut self, settings: Settings, theme: GpuiTheme, cx: &mut Context<Self>) {
        self.settings = settings;
        self.theme = theme;
        cx.notify();
    }

    pub fn open(&mut self, settings: Settings, theme: GpuiTheme, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = settings;
        self.theme = theme;
        self.visible = true;
        self.closing = false;
        self.open_anim_gen = self.open_anim_gen.wrapping_add(1);
        window.focus(&self.focus_handle);
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if !self.visible || self.closing {
            return;
        }
        if !self.settings.animations_enabled {
            self.visible = false;
            self.closing = false;
            cx.notify();
            return;
        }
        self.closing = true;
        self.open_anim_gen = self.open_anim_gen.wrapping_add(1);
        let expected = self.open_anim_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(165))
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.closing && view.open_anim_gen == expected {
                    view.visible = false;
                    view.closing = false;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn emit_changed(&mut self, cx: &mut Context<Self>) {
        self.theme = GpuiTheme::from_name(&self.settings.theme);
        cx.emit(SettingsEvent::Changed(self.settings.clone()));
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            self.close(cx);
            cx.emit(SettingsEvent::Close);
        }
    }

    fn render_toggle_row(
        &self,
        title: &'static str,
        subtitle: &'static str,
        enabled: bool,
        on_toggle: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        div()
            .w_full()
            .py(px(10.0))
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(99.0))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if enabled { theme.accent } else { theme.border })
                    .bg(if enabled {
                        theme.accent_muted
                    } else {
                        theme.background
                    })
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if enabled {
                        theme.accent
                    } else {
                        theme.text_muted
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            on_toggle(this, cx);
                        }),
                    )
                    .child(if enabled { "ON" } else { "OFF" }),
            )
    }

    fn render_stepper_row(
        &self,
        title: &'static str,
        subtitle: &'static str,
        value_label: String,
        on_dec: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        on_inc: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme.clone();
        let hover_bg = theme.hover_bg;
        div()
            .w_full()
            .py(px(10.0))
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(subtitle),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("dec-{title}")))
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(4.0))
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    on_dec(this, cx);
                                }),
                            )
                            .child("−"),
                    )
                    .child(
                        div()
                            .min_w(px(52.0))
                            .flex()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(theme.text)
                            .child(value_label),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("inc-{title}")))
                            .w(px(26.0))
                            .h(px(24.0))
                            .rounded(px(4.0))
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    on_inc(this, cx);
                                }),
                            )
                            .child("+"),
                    ),
            )
    }

    fn render_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let presets = Theme::all_presets();
        let rows: Vec<Vec<Theme>> = presets.chunks(3).map(|c| c.to_vec()).collect();

        div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .pb(px(8.0))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.text_muted)
                    .child("COLOR THEME (6 BUILT-IN PRESETS)"),
            )
            .child(
                div()
                    .pb(px(12.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .children(rows.into_iter().map(|row| {
                        div()
                            .w_full()
                            .flex()
                            .flex_row()
                            .gap(px(8.0))
                            .children(row.into_iter().map(|preset| {
                                let name = preset.name.clone();
                                let selected = self.settings.theme == name;
                                let bg = hex_to_hsla(preset.colors.editor_background);
                                let accent = hex_to_hsla(preset.colors.accent);
                                let kw = hex_to_hsla(preset.syntax.keyword);
                                let st = hex_to_hsla(preset.syntax.string);
                                let txt = hex_to_hsla(preset.colors.text);

                                div()
                                    .flex_1()
                                    .p(px(9.0))
                                    .rounded(px(8.0))
                                    .cursor_pointer()
                                    .bg(bg)
                                    .border_2()
                                    .border_color(if selected {
                                        theme.accent
                                    } else {
                                        theme.border
                                    })
                                    .flex()
                                    .flex_col()
                                    .gap(px(7.0))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.settings.theme = name.clone();
                                            this.emit_changed(cx);
                                        }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .justify_between()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(txt)
                                                    .child(preset.name),
                                            )
                                            .when(selected, |el| {
                                                el.child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(accent)
                                                        .child("✓"),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .gap(px(5.0))
                                            .child(div().w(px(14.0)).h(px(6.0)).rounded(px(3.0)).bg(accent))
                                            .child(div().w(px(14.0)).h(px(6.0)).rounded(px(3.0)).bg(kw))
                                            .child(div().w(px(14.0)).h(px(6.0)).rounded(px(3.0)).bg(st)),
                                    )
                            }))
                    })),
            )
            .child(self.render_toggle_row(
                "UI Animations",
                "Enable spring modals, sliding drawers, and smooth tab transitions (Ctrl+Shift+A)",
                self.settings.animations_enabled,
                |this, cx| {
                    this.settings.animations_enabled = !this.settings.animations_enabled;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_stepper_row(
                "UI Font Size",
                "Base font size for menus, sidebar, and chrome",
                format!("{:.0} px", self.settings.ui_font_size),
                |this, cx| {
                    this.settings.ui_font_size = (this.settings.ui_font_size - 1.0).max(10.0);
                    this.emit_changed(cx);
                },
                |this, cx| {
                    this.settings.ui_font_size = (this.settings.ui_font_size + 1.0).min(20.0);
                    this.emit_changed(cx);
                },
                cx,
            ))
    }

    fn render_editor(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let tab_sizes = [2usize, 4, 8];

        div()
            .flex()
            .flex_col()
            .child(self.render_stepper_row(
                "Editor Font Size",
                "Code font size in pixels",
                format!("{:.1} px", self.settings.editor.font_size),
                |this, cx| {
                    this.settings.editor.font_size =
                        (this.settings.editor.font_size - 0.5).max(9.0);
                    this.emit_changed(cx);
                },
                |this, cx| {
                    this.settings.editor.font_size =
                        (this.settings.editor.font_size + 0.5).min(28.0);
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_stepper_row(
                "Line Height",
                "Vertical row spacing for virtualized editor lines",
                format!("{:.0} px", self.settings.editor.line_height),
                |this, cx| {
                    this.settings.editor.line_height =
                        (this.settings.editor.line_height - 1.0).max(15.0);
                    this.emit_changed(cx);
                },
                |this, cx| {
                    this.settings.editor.line_height =
                        (this.settings.editor.line_height + 1.0).min(38.0);
                    this.emit_changed(cx);
                },
                cx,
            ))
            // Tab size segmented selector
            .child(
                div()
                    .w_full()
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child("Tab Size"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child("Number of spaces per indentation level"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .children(tab_sizes.into_iter().map(|sz| {
                                let active = self.settings.editor.tab_size == sz;
                                div()
                                    .px(px(10.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(if active { theme.accent } else { theme.border })
                                    .bg(if active {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_size(px(12.0))
                                    .text_color(if active {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.settings.editor.tab_size = sz;
                                            this.emit_changed(cx);
                                        }),
                                    )
                                    .child(format!("{sz}"))
                            })),
                    ),
            )
            .child(self.render_toggle_row(
                "Show Line Numbers",
                "Display line numbers and fold chevrons in the editor gutter",
                self.settings.editor.show_line_numbers,
                |this, cx| {
                    this.settings.editor.show_line_numbers =
                        !this.settings.editor.show_line_numbers;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Inline Error Lens",
                "Render LSP diagnostics inline at the end of affected lines",
                self.settings.editor.inline_error_lens,
                |this, cx| {
                    this.settings.editor.inline_error_lens =
                        !this.settings.editor.inline_error_lens;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Highlight Active Line",
                "Subtly tint the line containing the primary cursor",
                self.settings.editor.highlight_active_line,
                |this, cx| {
                    this.settings.editor.highlight_active_line =
                        !this.settings.editor.highlight_active_line;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Auto Indent",
                "Automatically indent new lines after `{`, `(`, or `:`",
                self.settings.editor.auto_indent,
                |this, cx| {
                    this.settings.editor.auto_indent = !this.settings.editor.auto_indent;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Code Minimap",
                "Show an interactive proportional code overview rail along the right edge",
                self.settings.editor.show_minimap,
                |this, cx| {
                    this.settings.editor.show_minimap = !this.settings.editor.show_minimap;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Git Gutter Diff Bars",
                "Highlight added, modified, and deleted lines against HEAD in the gutter",
                self.settings.editor.git_gutter_diff,
                |this, cx| {
                    this.settings.editor.git_gutter_diff = !this.settings.editor.git_gutter_diff;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Inline Git Blame",
                "Display concise Git author and commit info at the end of the active line",
                self.settings.editor.git_blame_inline,
                |this, cx| {
                    this.settings.editor.git_blame_inline = !this.settings.editor.git_blame_inline;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Auto-Close Brackets & Quotes",
                "Automatically pair (), [], {}, \"\", and '' while typing",
                self.settings.editor.auto_close_pairs,
                |this, cx| {
                    this.settings.editor.auto_close_pairs = !this.settings.editor.auto_close_pairs;
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(self.render_toggle_row(
                "Format on Save",
                "Automatically format documents via LSP when saving (Ctrl+S)",
                self.settings.editor.format_on_save,
                |this, cx| {
                    this.settings.editor.format_on_save = !this.settings.editor.format_on_save;
                    this.emit_changed(cx);
                },
                cx,
            ))
    }

    fn render_terminal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let scrollbacks = [500usize, 2000, 5000, 10000];
        let shell_label = self
            .settings
            .terminal
            .shell
            .clone()
            .unwrap_or_else(|| "System default ($SHELL)".into());

        div()
            .flex()
            .flex_col()
            .child(self.render_stepper_row(
                "Terminal Font Size",
                "Font size for the integrated PTY terminal and Output panel",
                format!("{:.1} px", self.settings.terminal.font_size),
                |this, cx| {
                    this.settings.terminal.font_size =
                        (this.settings.terminal.font_size - 0.5).max(9.0);
                    this.emit_changed(cx);
                },
                |this, cx| {
                    this.settings.terminal.font_size =
                        (this.settings.terminal.font_size + 0.5).min(24.0);
                    this.emit_changed(cx);
                },
                cx,
            ))
            .child(
                div()
                    .w_full()
                    .py(px(10.0))
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child("Scrollback Lines"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child("Maximum lines retained in terminal scrollback buffer"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(4.0))
                            .children(scrollbacks.into_iter().map(|lines| {
                                let active = self.settings.terminal.scrollback_lines == lines;
                                div()
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .border_1()
                                    .border_color(if active { theme.accent } else { theme.border })
                                    .bg(if active {
                                        theme.accent_muted
                                    } else {
                                        theme.background
                                    })
                                    .text_size(px(11.5))
                                    .text_color(if active {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.settings.terminal.scrollback_lines = lines;
                                            this.emit_changed(cx);
                                        }),
                                    )
                                    .child(format!("{lines}"))
                            })),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .py(px(10.0))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text)
                                    .child("Shell Executable"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(theme.text_muted)
                                    .child("Customize `terminal.shell` in settings.json"),
                            ),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .text_size(px(11.5))
                            .text_color(theme.text_muted)
                            .child(shell_label),
                    ),
            )
    }

    fn render_language_servers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme.clone();
        let languages = [
            LanguageId::Rust,
            LanguageId::TypeScript,
            LanguageId::Tsx,
            LanguageId::JavaScript,
            LanguageId::Python,
            LanguageId::Go,
            LanguageId::Json,
            LanguageId::Markdown,
        ];

        div()
            .flex()
            .flex_col()
            .children(languages.into_iter().filter_map(|lang| {
                let cfg = self.settings.language_servers.get(&lang)?.clone();
                let cmd_line = if cfg.args.is_empty() {
                    cfg.command.clone()
                } else {
                    format!("{} {}", cfg.command, cfg.args.join(" "))
                };
                let enabled = cfg.enabled;

                Some(
                    div()
                        .w_full()
                        .py(px(8.0))
                        .border_b_1()
                        .border_color(theme.border)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.text)
                                        .child(lang.display_name()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(theme.text_muted)
                                        .child(cmd_line),
                                ),
                        )
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded(px(99.0))
                                .cursor_pointer()
                                .border_1()
                                .border_color(if enabled { theme.accent } else { theme.border })
                                .bg(if enabled {
                                    theme.accent_muted
                                } else {
                                    theme.background
                                })
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if enabled {
                                    theme.accent
                                } else {
                                    theme.text_muted
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(entry) =
                                            this.settings.language_servers.get_mut(&lang)
                                        {
                                            entry.enabled = !entry.enabled;
                                        }
                                        this.emit_changed(cx);
                                    }),
                                )
                                .child(if enabled { "ENABLED" } else { "DISABLED" }),
                        ),
                )
            }))
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }
        let theme = self.theme.clone();
        let hover_bg = theme.hover_bg;
        let animate = self.settings.animations_enabled;
        let closing = self.closing;
        let anim_id = self.open_anim_gen;
        let cat_anim_id = self.cat_anim_gen;
        let config_path = Settings::config_path()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "settings.json".into());

        let content = div()
            .flex_1()
            .h_full()
            .p(px(20.0))
            .overflow_hidden()
            .map(|el| match self.category {
                SettingsCategory::Appearance => el.child(self.render_appearance(cx)),
                SettingsCategory::Editor => el.child(self.render_editor(cx)),
                SettingsCategory::Terminal => el.child(self.render_terminal(cx)),
                SettingsCategory::LanguageServers => el.child(self.render_language_servers(cx)),
            });

        let animated_content = if animate && !closing {
            content
                .with_animation(
                    ("settings-cat-slide", cat_anim_id),
                    quick_slide_anim(),
                    |el, delta| el.mt(px(10.0 * (1.0 - delta))).opacity(delta),
                )
                .into_any_element()
        } else {
            content.into_any_element()
        };

        let modal = div()
            .w(px(740.0))
            .h(px(520.0))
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
            // Header
            .child(
                div()
                    .h(px(44.0))
                    .w_full()
                    .px(px(16.0))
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
                            .gap(px(8.0))
                            .child(div().text_color(theme.accent).child("⚙"))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.text)
                                    .child("Settings"),
                            ),
                    )
                    .child(
                        div()
                            .id("settings-close-btn")
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(theme.text_muted)
                            .hover(move |s| s.bg(hover_bg))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.close(cx);
                                    cx.emit(SettingsEvent::Close);
                                }),
                            )
                            .child("✕"),
                    ),
            )
            // Body: Left category nav + Right settings form
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(px(185.0))
                            .h_full()
                            .p(px(10.0))
                            .bg(theme.surface)
                            .border_r_1()
                            .border_color(theme.border)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .children(SettingsCategory::ALL.iter().copied().map(|cat| {
                                let active = self.category == cat;
                                div()
                                    .id(("settings-cat", cat as usize))
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .bg(if active {
                                        theme.accent_muted
                                    } else {
                                        theme.surface
                                    })
                                    .text_color(if active {
                                        theme.accent
                                    } else {
                                        theme.text_muted
                                    })
                                    .hover(move |s| s.bg(hover_bg))
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .text_size(px(12.5))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            if this.category != cat {
                                                this.category = cat;
                                                this.cat_anim_gen =
                                                    this.cat_anim_gen.wrapping_add(1);
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .child(cat.icon())
                                    .child(cat.label())
                            })),
                    )
                    .child(animated_content),
            )
            // Footer: Config path + Reset + Save
            .child(
                div()
                    .h(px(46.0))
                    .w_full()
                    .px(px(16.0))
                    .bg(theme.surface)
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_subtle)
                            .overflow_hidden()
                            .child(config_path),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("settings-reset-btn")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(theme.background)
                                    .border_1()
                                    .border_color(theme.border)
                                    .text_size(px(12.0))
                                    .text_color(theme.text_muted)
                                    .hover(move |s| s.bg(hover_bg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            let ui_font = this.settings.ui_font_family.clone();
                                            let ed_font = this.settings.editor.font_family.clone();
                                            let tm_font =
                                                this.settings.terminal.font_family.clone();
                                            this.settings = Settings::default();
                                            this.settings.ui_font_family = ui_font;
                                            this.settings.editor.font_family = ed_font;
                                            this.settings.terminal.font_family = tm_font;
                                            this.emit_changed(cx);
                                        }),
                                    )
                                    .child("Reset Defaults"),
                            )
                            .child(
                                div()
                                    .id("settings-save-btn")
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(theme.accent)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.background)
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            cx.emit(SettingsEvent::Save(this.settings.clone()));
                                        }),
                                    )
                                    .child("Save to settings.json"),
                            ),
                    ),
            );

        let animated_modal = if animate {
            if closing {
                modal
                    .with_animation(
                        ("settings-modal-close", anim_id),
                        modal_exit_anim(),
                        |el, delta| {
                            let inv = 1.0 - delta;
                            el.mt(px(-16.0 * delta)).opacity(inv)
                        },
                    )
                    .into_any_element()
            } else {
                modal
                    .with_animation(
                        ("settings-modal-open", anim_id),
                        modal_spring_anim(),
                        |el, delta| {
                            let s = spring_overshoot(delta);
                            el.mt(px(-24.0 * (1.0 - s)))
                                .opacity(delta.clamp(0.0, 1.0))
                        },
                    )
                    .into_any_element()
            }
        } else {
            modal.into_any_element()
        };

        let backdrop = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000077))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close(cx);
                    cx.emit(SettingsEvent::Close);
                }),
            )
            .child(animated_modal);

        if animate {
            if closing {
                backdrop
                    .with_animation(
                        ("settings-bg-close", anim_id),
                        modal_exit_anim(),
                        |el, delta| el.opacity(1.0 - delta),
                    )
                    .into_any_element()
            } else {
                backdrop
                    .with_animation(
                        ("settings-bg-open", anim_id),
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
