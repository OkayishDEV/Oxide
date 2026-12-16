use crate::motion::{micro_spring_anim, modal_spring_anim, spring_overshoot};
use crate::theme::GpuiTheme;
use gpui::{
    AnimationExt, App, FontWeight, IntoElement, MouseButton, MouseDownEvent, Window,
    WindowControlArea, div, prelude::*, px,
};

/// Top-level VS Code–style menu categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopMenu {
    File,
    Edit,
    Selection,
    View,
    Go,
    Run,
    Terminal,
    Help,
}

impl TopMenu {
    pub const ALL: &'static [TopMenu] = &[
        Self::File,
        Self::Edit,
        Self::Selection,
        Self::View,
        Self::Go,
        Self::Run,
        Self::Terminal,
        Self::Help,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::File => "File",
            Self::Edit => "Edit",
            Self::Selection => "Selection",
            Self::View => "View",
            Self::Go => "Go",
            Self::Run => "Run",
            Self::Terminal => "Terminal",
            Self::Help => "Help",
        }
    }

    /// Horizontal offset from left edge of the window so the dropdown aligns beneath its menu label.
    pub fn dropdown_left_px(self) -> f32 {
        match self {
            Self::File => 34.0,
            Self::Edit => 70.0,
            Self::Selection => 108.0,
            Self::View => 174.0,
            Self::Go => 216.0,
            Self::Run => 248.0,
            Self::Terminal => 286.0,
            Self::Help => 348.0,
        }
    }
}

/// Action dispatched when clicking a dropdown menu item.
#[derive(Debug, Clone)]
pub enum MenuAction {
    NewFile,
    OpenFolder,
    SaveFile,
    SaveFileAs,
    OpenSettings,
    SaveSettings,
    CloseTab,
    Quit,
    Undo,
    Redo,
    Find,
    SearchInFiles,
    ToggleComment,
    DeleteLine,
    SelectAll,
    AddCursorAbove,
    AddCursorBelow,
    SelectNextOccurrence,
    CommandPalette,
    QuickOpen,
    GotoSymbol,
    GotoLine,
    ToggleSidebar,
    ToggleBottomPanel,
    ToggleZenMode,
    ToggleMinimap,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    SplitRight,
    SplitDown,
    CycleTheme,
    ToggleAnimations,
    GotoDefinition,
    FindReferences,
    CodeAction,
    ShowHover,
    FormatDocument,
    FoldAll,
    UnfoldAll,
    RunTask(usize),
    FocusOutput,
    FocusTerminal,
    NewTerminal,
    FocusProblems,
    AboutOxide,
}

#[derive(Debug, Clone)]
pub enum MenuEntry {
    Item {
        label: String,
        shortcut: &'static str,
        action: MenuAction,
    },
    Separator,
}

pub fn menu_entries(menu: TopMenu, task_labels: &[String], animations_enabled: bool) -> Vec<MenuEntry> {
    match menu {
        TopMenu::File => vec![
            MenuEntry::Item {
                label: "New Text File".into(),
                shortcut: "Ctrl+N",
                action: MenuAction::NewFile,
            },
            MenuEntry::Item {
                label: "Open Folder…".into(),
                shortcut: "",
                action: MenuAction::OpenFolder,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Save".into(),
                shortcut: "Ctrl+S",
                action: MenuAction::SaveFile,
            },
            MenuEntry::Item {
                label: "Save As…".into(),
                shortcut: "Ctrl+Shift+S",
                action: MenuAction::SaveFileAs,
            },
            MenuEntry::Item {
                label: "Settings…".into(),
                shortcut: "Ctrl+,",
                action: MenuAction::OpenSettings,
            },
            MenuEntry::Item {
                label: "Save Settings (JSON)".into(),
                shortcut: "",
                action: MenuAction::SaveSettings,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Close Editor".into(),
                shortcut: "Ctrl+W",
                action: MenuAction::CloseTab,
            },
            MenuEntry::Item {
                label: "Exit".into(),
                shortcut: "Ctrl+Q",
                action: MenuAction::Quit,
            },
        ],
        TopMenu::Edit => vec![
            MenuEntry::Item {
                label: "Undo".into(),
                shortcut: "Ctrl+Z",
                action: MenuAction::Undo,
            },
            MenuEntry::Item {
                label: "Redo".into(),
                shortcut: "Ctrl+Shift+Z",
                action: MenuAction::Redo,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Find & Replace".into(),
                shortcut: "Ctrl+F",
                action: MenuAction::Find,
            },
            MenuEntry::Item {
                label: "Find in Files".into(),
                shortcut: "Ctrl+Shift+F",
                action: MenuAction::SearchInFiles,
            },
            MenuEntry::Item {
                label: "Toggle Line Comment".into(),
                shortcut: "Ctrl+/",
                action: MenuAction::ToggleComment,
            },
            MenuEntry::Item {
                label: "Delete Line".into(),
                shortcut: "Ctrl+Shift+K",
                action: MenuAction::DeleteLine,
            },
        ],
        TopMenu::Selection => vec![
            MenuEntry::Item {
                label: "Select All".into(),
                shortcut: "Ctrl+A",
                action: MenuAction::SelectAll,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Add Cursor Above".into(),
                shortcut: "Alt+Up",
                action: MenuAction::AddCursorAbove,
            },
            MenuEntry::Item {
                label: "Add Cursor Below".into(),
                shortcut: "Alt+Down",
                action: MenuAction::AddCursorBelow,
            },
            MenuEntry::Item {
                label: "Add Next Occurrence".into(),
                shortcut: "Ctrl+D",
                action: MenuAction::SelectNextOccurrence,
            },
        ],
        TopMenu::View => vec![
            MenuEntry::Item {
                label: "Command Palette…".into(),
                shortcut: "Ctrl+Shift+P",
                action: MenuAction::CommandPalette,
            },
            MenuEntry::Item {
                label: "Quick Open File…".into(),
                shortcut: "Ctrl+P",
                action: MenuAction::QuickOpen,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Primary Side Bar".into(),
                shortcut: "Ctrl+B",
                action: MenuAction::ToggleSidebar,
            },
            MenuEntry::Item {
                label: "Panel".into(),
                shortcut: "Ctrl+J",
                action: MenuAction::ToggleBottomPanel,
            },
            MenuEntry::Item {
                label: "Zen Mode".into(),
                shortcut: "F11",
                action: MenuAction::ToggleZenMode,
            },
            MenuEntry::Item {
                label: "Toggle Minimap".into(),
                shortcut: "",
                action: MenuAction::ToggleMinimap,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Zoom In".into(),
                shortcut: "Ctrl+=",
                action: MenuAction::ZoomIn,
            },
            MenuEntry::Item {
                label: "Zoom Out".into(),
                shortcut: "Ctrl+-",
                action: MenuAction::ZoomOut,
            },
            MenuEntry::Item {
                label: "Reset Zoom".into(),
                shortcut: "Ctrl+0",
                action: MenuAction::ResetZoom,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Split Editor Right".into(),
                shortcut: "Ctrl+\\",
                action: MenuAction::SplitRight,
            },
            MenuEntry::Item {
                label: "Split Editor Down".into(),
                shortcut: "Ctrl+Shift+\\",
                action: MenuAction::SplitDown,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Cycle Color Theme".into(),
                shortcut: "",
                action: MenuAction::CycleTheme,
            },
            MenuEntry::Item {
                label: if animations_enabled {
                    "✓ UI Animations".into()
                } else {
                    "UI Animations".into()
                },
                shortcut: "Ctrl+Shift+A",
                action: MenuAction::ToggleAnimations,
            },
        ],
        TopMenu::Go => vec![
            MenuEntry::Item {
                label: "Go to File…".into(),
                shortcut: "Ctrl+P",
                action: MenuAction::QuickOpen,
            },
            MenuEntry::Item {
                label: "Go to Symbol in Editor…".into(),
                shortcut: "Ctrl+Shift+O",
                action: MenuAction::GotoSymbol,
            },
            MenuEntry::Item {
                label: "Go to Line…".into(),
                shortcut: "Ctrl+G",
                action: MenuAction::GotoLine,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Go to Definition".into(),
                shortcut: "F12",
                action: MenuAction::GotoDefinition,
            },
            MenuEntry::Item {
                label: "Find All References".into(),
                shortcut: "Shift+F12",
                action: MenuAction::FindReferences,
            },
            MenuEntry::Item {
                label: "Quick Fix / Code Action".into(),
                shortcut: "Ctrl+.",
                action: MenuAction::CodeAction,
            },
            MenuEntry::Item {
                label: "Show Hover Info".into(),
                shortcut: "Ctrl+K",
                action: MenuAction::ShowHover,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Format Document".into(),
                shortcut: "Alt+Shift+F",
                action: MenuAction::FormatDocument,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "Fold All".into(),
                shortcut: "",
                action: MenuAction::FoldAll,
            },
            MenuEntry::Item {
                label: "Unfold All".into(),
                shortcut: "Ctrl+Shift+]",
                action: MenuAction::UnfoldAll,
            },
        ],
        TopMenu::Run => {
            let mut items = Vec::new();
            for (idx, label) in task_labels.iter().take(6).enumerate() {
                items.push(MenuEntry::Item {
                    label: format!("Run Task: {label}"),
                    shortcut: "",
                    action: MenuAction::RunTask(idx),
                });
            }
            if !items.is_empty() {
                items.push(MenuEntry::Separator);
            }
            items.push(MenuEntry::Item {
                label: "Show Output & Tasks".into(),
                shortcut: "",
                action: MenuAction::FocusOutput,
            });
            items
        }
        TopMenu::Terminal => vec![
            MenuEntry::Item {
                label: "New Terminal".into(),
                shortcut: "",
                action: MenuAction::NewTerminal,
            },
            MenuEntry::Item {
                label: "Focus Integrated Terminal".into(),
                shortcut: "Ctrl+`",
                action: MenuAction::FocusTerminal,
            },
            MenuEntry::Item {
                label: "Show Problems".into(),
                shortcut: "Ctrl+Shift+M",
                action: MenuAction::FocusProblems,
            },
            MenuEntry::Item {
                label: "Show Output".into(),
                shortcut: "",
                action: MenuAction::FocusOutput,
            },
        ],
        TopMenu::Help => vec![
            MenuEntry::Item {
                label: "Show All Commands".into(),
                shortcut: "Ctrl+Shift+P",
                action: MenuAction::CommandPalette,
            },
            MenuEntry::Separator,
            MenuEntry::Item {
                label: "About Oxide".into(),
                shortcut: "",
                action: MenuAction::AboutOxide,
            },
        ],
    }
}

pub struct TitleBarProps {
    pub workspace_name: String,
    pub active_file: Option<String>,
    pub active_menu: Option<TopMenu>,
    pub animations_enabled: bool,
    pub motion_pill_gen: usize,
    pub show_sidebar: bool,
    pub show_bottom_panel: bool,
    pub is_maximized: bool,
}

pub struct TitleBarActions {
    pub on_menu_click: Box<dyn Fn(TopMenu, &MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_quick_open: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_toggle_sidebar: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_toggle_bottom: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_split_right: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_toggle_animations: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
    pub on_cycle_theme: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
}

/// VS Code–style compact 35px custom title bar:
/// Left: Brand icon + interactive menu bar (File, Edit, Selection, View, Go, Run, Terminal, Help)
/// Center: Centered Command Center search box (`⌕ Workspace`)
/// Right: Layout toggles (Sidebar, Panel, Split) + Motion/Theme toggles + flush Min/Max/Close controls
pub fn render_title_bar(
    props: &TitleBarProps,
    theme: &GpuiTheme,
    actions: TitleBarActions,
) -> impl IntoElement {
    let command_center_text = match &props.active_file {
        Some(file) => format!("{} — {}", props.workspace_name, file),
        None => props.workspace_name.clone(),
    };
    let hover_bg = theme.hover_bg;
    let active_menu = props.active_menu;
    let on_menu_click = std::rc::Rc::new(actions.on_menu_click);

    div()
        .id("oxide-vscode-title-bar")
        .h(px(35.0))
        .w_full()
        .bg(theme.background)
        .border_b_1()
        .border_color(theme.border)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count >= 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        // Left: App icon + VS Code menu bar
        .child(
            div()
                .h_full()
                .pl(px(10.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(1.0))
                .child(
                    div()
                        .pr(px(8.0))
                        .text_size(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.accent)
                        .child("◆"),
                )
                .children(TopMenu::ALL.iter().copied().map(|menu| {
                    let is_open = active_menu == Some(menu);
                    let cb = on_menu_click.clone();
                    div()
                        .id(("top-menu", menu as usize))
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .bg(if is_open {
                            theme.hover_bg
                        } else {
                            theme.background
                        })
                        .text_color(if is_open { theme.text } else { theme.text_muted })
                        .hover(move |s| s.bg(hover_bg))
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            cx.stop_propagation();
                            cb(menu, ev, window, cx);
                        })
                        .child(menu.label())
                })),
        )
        // Center: VS Code Command Center search bar
        .child(
            div()
                .flex_1()
                .h_full()
                .px(px(12.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("vscode-command-center")
                        .w(px(380.0))
                        .max_w(px(460.0))
                        .h(px(23.0))
                        .px(px(10.0))
                        .rounded(px(6.0))
                        .bg(theme.surface)
                        .border_1()
                        .border_color(theme.border)
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(6.0))
                        .text_size(px(12.0))
                        .text_color(theme.text_muted)
                        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                            cx.stop_propagation();
                            (actions.on_quick_open)(ev, window, cx);
                        })
                        .child(div().text_size(px(11.5)).child("⌕"))
                        .child(
                            div()
                                .overflow_hidden()
                                .child(command_center_text),
                        ),
                ),
        )
        // Right: Layout controls + Motion toggle + Flush VS Code window controls
        .child(
            div()
                .h_full()
                .flex()
                .flex_row()
                .items_center()
                .child(
                    div()
                        .pr(px(8.0))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(2.0))
                        // Toggle Primary Side Bar
                        .child(
                            div()
                                .id("tb-layout-sidebar")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(13.0))
                                .text_color(if props.show_sidebar {
                                    theme.text
                                } else {
                                    theme.text_subtle
                                })
                                .hover(move |s| s.bg(hover_bg))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    (actions.on_toggle_sidebar)(ev, window, cx);
                                })
                                .child("◧"),
                        )
                        // Toggle Bottom Panel
                        .child(
                            div()
                                .id("tb-layout-bottom")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(13.0))
                                .text_color(if props.show_bottom_panel {
                                    theme.text
                                } else {
                                    theme.text_subtle
                                })
                                .hover(move |s| s.bg(hover_bg))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    (actions.on_toggle_bottom)(ev, window, cx);
                                })
                                .child("⬓"),
                        )
                        // Split Editor Right
                        .child(
                            div()
                                .id("tb-layout-split")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(13.0))
                                .text_color(theme.text_muted)
                                .hover(move |s| s.bg(hover_bg))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    (actions.on_split_right)(ev, window, cx);
                                })
                                .child("◨"),
                        )
                        // Subtle separator
                        .child(div().mx(px(4.0)).w(px(1.0)).h(px(14.0)).bg(theme.border))
                        // Animations toggle button
                        .child({
                            let pill = div()
                                .id("tb-motion-toggle")
                                .px(px(6.0))
                                .h(px(22.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(11.0))
                                .bg(if props.animations_enabled {
                                    theme.accent_muted
                                } else {
                                    theme.background
                                })
                                .text_color(if props.animations_enabled {
                                    theme.accent
                                } else {
                                    theme.text_subtle
                                })
                                .hover(move |s| s.bg(hover_bg))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    (actions.on_toggle_animations)(ev, window, cx);
                                })
                                .child(if props.animations_enabled {
                                    "✦ FX"
                                } else {
                                    "○ FX"
                                });
                            if props.animations_enabled && props.motion_pill_gen > 0 {
                                pill.with_animation(
                                    ("motion-pill-pop", props.motion_pill_gen),
                                    micro_spring_anim(),
                                    |el, delta| {
                                        el.mt(px(-3.0 * (1.0 - delta)))
                                            .opacity(0.6 + 0.4 * delta)
                                    },
                                )
                                .into_any_element()
                            } else {
                                pill.into_any_element()
                            }
                        })
                        // Theme cycle icon
                        .child(
                            div()
                                .id("tb-theme-toggle")
                                .w(px(26.0))
                                .h(px(24.0))
                                .rounded(px(4.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(12.5))
                                .text_color(theme.text_muted)
                                .hover(move |s| s.bg(hover_bg))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    (actions.on_cycle_theme)(ev, window, cx);
                                })
                                .child("◐"),
                        ),
                )
                // Flush full-height VS Code window controls (Minimize / Maximize / Close)
                .child(
                    div()
                        .h_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(
                            div()
                                .id("win-ctrl-min")
                                .w(px(44.0))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .hover(move |s| s.bg(hover_bg))
                                .window_control_area(WindowControlArea::Min)
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    cx.stop_propagation();
                                    window.minimize_window();
                                })
                                .child("─"),
                        )
                        .child(
                            div()
                                .id("win-ctrl-max")
                                .w(px(44.0))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .hover(move |s| s.bg(hover_bg))
                                .window_control_area(WindowControlArea::Max)
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    cx.stop_propagation();
                                    window.zoom_window();
                                })
                                .child(if props.is_maximized { "❐" } else { "□" }),
                        )
                        .child(
                            div()
                                .id("win-ctrl-close")
                                .w(px(44.0))
                                .h_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .hover(|s| s.bg(gpui::rgb(0xE81123)).text_color(gpui::rgb(0xFFFFFF)))
                                .window_control_area(WindowControlArea::Close)
                                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                    cx.stop_propagation();
                                    window.remove_window();
                                })
                                .child("✕"),
                        ),
                ),
        )
}

/// Renders the floating VS Code dropdown menu beneath the active `TopMenu` item.
pub fn render_top_menu_dropdown(
    menu: TopMenu,
    task_labels: &[String],
    animations_enabled: bool,
    menu_anim_gen: usize,
    theme: &GpuiTheme,
    on_select: impl Fn(MenuAction, &MouseDownEvent, &mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let entries = menu_entries(menu, task_labels, animations_enabled);
    let hover_bg = theme.accent_muted;
    let on_select = std::rc::Rc::new(on_select);

    let dropdown = div()
        .absolute()
        .top(px(36.0))
        .left(px(menu.dropdown_left_px()))
        .min_w(px(230.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(theme.elevated_surface)
        .border_1()
        .border_color(theme.border)
        .flex()
        .flex_col()
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .children(entries.into_iter().enumerate().map(|(idx, entry)| match entry {
            MenuEntry::Separator => div()
                .my(px(4.0))
                .mx(px(8.0))
                .h(px(1.0))
                .bg(theme.border)
                .into_any_element(),
            MenuEntry::Item {
                label,
                shortcut,
                action,
            } => {
                let cb = on_select.clone();
                div()
                    .id(("menu-item", idx))
                    .mx(px(4.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(20.0))
                    .text_size(px(12.0))
                    .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                        cx.stop_propagation();
                        cb(action.clone(), ev, window, cx);
                    })
                    .child(div().text_color(theme.text).child(label))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text_subtle)
                            .child(shortcut),
                    )
                    .into_any_element()
            }
        }));

    let animated_dropdown = if animations_enabled {
        dropdown
            .with_animation(
                ("top-menu-dropdown", menu_anim_gen),
                modal_spring_anim(),
                |el, delta| {
                    let s = spring_overshoot(delta);
                    el.mt(px(-10.0 * (1.0 - s))).opacity(delta.clamp(0.0, 1.0))
                },
            )
            .into_any_element()
    } else {
        dropdown.into_any_element()
    };

    // Transparent full-window click catcher so clicking anywhere outside closes the menu cleanly
    div()
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, on_dismiss)
        .child(animated_dropdown)
}
