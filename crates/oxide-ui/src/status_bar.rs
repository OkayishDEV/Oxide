use crate::motion::micro_spring_anim;
use crate::theme::GpuiTheme;
use gpui::{AnimationExt, App, IntoElement, MouseButton, MouseDownEvent, Window, div, prelude::*, px};
use oxide_core::LanguageId;
use oxide_editor::CursorPos;
use oxide_lsp::LspServerState;

pub struct StatusBarData {
    pub git_branch: Option<String>,
    pub git_ahead: usize,
    pub git_behind: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub lsp_state: LspServerState,
    pub cursor: CursorPos,
    pub cursor_count: usize,
    pub language: LanguageId,
    pub tab_size: usize,
    pub zen_mode: bool,
    pub status_message: Option<String>,
    pub animations_enabled: bool,
    pub toast_anim_gen: usize,
}

pub struct StatusBarActions {
    pub on_git_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_problems_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_zen_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_cursor_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_indent_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_language_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
}

/// Renders the interactive bottom IDE status bar (Git, Problems, LSP, Toast, Zen, Cursor, Spaces, Language).
pub fn render_status_bar(
    data: &StatusBarData,
    theme: &GpuiTheme,
    actions: StatusBarActions,
) -> impl IntoElement {
    let hover_bg = theme.hover_bg;
    let branch_label = match &data.git_branch {
        Some(branch) => {
            let mut s = format!("⎇ {branch}");
            if data.git_ahead > 0 {
                s.push_str(&format!(" ↑{}", data.git_ahead));
            }
            if data.git_behind > 0 {
                s.push_str(&format!(" ↓{}", data.git_behind));
            }
            s
        }
        None => "⎇ No Git".to_string(),
    };

    let (lsp_label, lsp_color) = match &data.lsp_state {
        LspServerState::Idle => ("LSP: Idle".to_string(), theme.text_subtle),
        LspServerState::Starting(cmd) => (format!("LSP: Starting {cmd}…"), theme.warning),
        LspServerState::Ready(cmd) => (format!("● LSP: {cmd}"), theme.git_added),
        LspServerState::Unavailable(msg) => (format!("○ LSP: {msg}"), theme.text_muted),
    };

    let cursor_label = if data.cursor_count > 1 {
        format!(
            "Ln {}, Col {} ({} cursors)",
            data.cursor.line + 1,
            data.cursor.col + 1,
            data.cursor_count
        )
    } else {
        format!("Ln {}, Col {}", data.cursor.line + 1, data.cursor.col + 1)
    };

    div()
        .h(px(24.0))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .bg(theme.status_bar_bg)
        .border_t_1()
        .border_color(theme.border)
        .text_size(px(11.5))
        .text_color(theme.status_bar_fg)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("sb-git")
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .text_color(theme.accent)
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            (actions.on_git_click)(ev, window, cx);
                        })
                        .child(branch_label),
                )
                .child(
                    div()
                        .id("sb-problems")
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(7.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            (actions.on_problems_click)(ev, window, cx);
                        })
                        .child(
                            div()
                                .text_color(if data.error_count > 0 {
                                    theme.error
                                } else {
                                    theme.text_muted
                                })
                                .child(format!("✕ {}", data.error_count)),
                        )
                        .child(
                            div()
                                .text_color(if data.warning_count > 0 {
                                    theme.warning
                                } else {
                                    theme.text_muted
                                })
                                .child(format!("▲ {}", data.warning_count)),
                        ),
                )
                .child(div().text_color(lsp_color).child(lsp_label))
                .when(data.zen_mode, |el| {
                    el.child(
                        div()
                            .id("sb-zen")
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(theme.accent_muted)
                            .text_color(theme.accent)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                (actions.on_zen_click)(ev, window, cx);
                            })
                            .child("✦ ZEN (F11)"),
                    )
                })
                .when_some(data.status_message.clone(), |el, msg| {
                    let pill = div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(theme.accent_muted)
                        .text_color(theme.text)
                        .child(msg);
                    if data.animations_enabled {
                        el.child(pill.with_animation(
                            ("status-toast-anim", data.toast_anim_gen),
                            micro_spring_anim(),
                            |t, delta| {
                                t.ml(px(14.0 * (1.0 - delta)))
                                    .opacity(delta.clamp(0.0, 1.0))
                            },
                        ))
                    } else {
                        el.child(pill)
                    }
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
                        .id("sb-cursor")
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            (actions.on_cursor_click)(ev, window, cx);
                        })
                        .child(cursor_label),
                )
                .child(
                    div()
                        .id("sb-indent")
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            (actions.on_indent_click)(ev, window, cx);
                        })
                        .child(format!("Spaces: {}", data.tab_size)),
                )
                .child("UTF-8")
                .child(
                    div()
                        .id("sb-lang")
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .text_color(theme.accent)
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            (actions.on_language_click)(ev, window, cx);
                        })
                        .child(data.language.display_name()),
                ),
        )
}
