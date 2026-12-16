mod actions;
mod bottom_panel_view;
mod command_palette;
mod editor_view;
mod file_tree_view;
mod motion;
mod pane_view;
mod settings_view;
mod status_bar;
mod theme;
mod title_bar;
mod workspace_view;

use crate::actions::bind_default_keys;
use crate::workspace_view::WorkspaceView;
use gpui::{
    App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowDecorations,
    WindowOptions, px, size,
};
use oxide_core::Settings;
use std::path::PathBuf;

struct CliLaunchOptions {
    workspace_root: PathBuf,
    initial_files: Vec<PathBuf>,
    theme_override: Option<String>,
    open_settings: bool,
}

fn parse_cli_args() -> CliLaunchOptions {
    let mut workspace_root: Option<PathBuf> = None;
    let mut initial_files = Vec::new();
    let mut theme_override = None;
    let mut open_settings = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--theme" {
            theme_override = args.next();
        } else if arg == "--settings" {
            open_settings = true;
        } else {
            let p = PathBuf::from(&arg);
            if p.is_dir() && workspace_root.is_none() {
                workspace_root = Some(p.canonicalize().unwrap_or(p));
            } else if p.is_file() {
                let canon = p.canonicalize().unwrap_or(p);
                if workspace_root.is_none() {
                    if let Some(parent) = canon.parent() {
                        workspace_root = Some(parent.to_path_buf());
                    }
                }
                initial_files.push(canon);
            }
        }
    }

    CliLaunchOptions {
        workspace_root: workspace_root
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))),
        initial_files,
        theme_override,
        open_settings,
    }
}

fn resolve_available_font(preferred: &str, fallbacks: &[&str], installed: &[String]) -> String {
    if installed.iter().any(|f| f == preferred) {
        return preferred.to_string();
    }
    for candidate in fallbacks {
        if installed.iter().any(|f| f == candidate) {
            return (*candidate).to_string();
        }
    }
    installed
        .first()
        .cloned()
        .unwrap_or_else(|| preferred.to_string())
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("oxide=info,warn")),
        )
        .init();

    // Shared multi-threaded Tokio runtime for LSP stdio, Git CLI, file watcher, and task runner.
    let tokio_rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("oxide-tokio")
        .build()
        .expect("failed to initialize Tokio runtime");
    let tokio_handle = tokio_rt.handle().clone();

    let cli = parse_cli_args();
    let workspace_root = cli.workspace_root;
    let initial_files = cli.initial_files;
    let open_settings = cli.open_settings;
    let mut settings = Settings::load_or_default();
    if let Some(theme_name) = cli.theme_override {
        settings.theme = theme_name;
    }

    Application::new().run(move |cx: &mut App| {
        bind_default_keys(cx);

        // Pick installed system UI & monospace fonts cleanly across Linux, macOS, and Windows.
        let installed_fonts = cx.text_system().all_font_names();
        settings.ui_font_family = resolve_available_font(
            &settings.ui_font_family,
            &[
                "Inter",
                "Noto Sans",
                "DejaVu Sans",
                "Ubuntu",
                "Cantarell",
                "Segoe UI",
                "Helvetica",
                ".SystemUIFont",
            ],
            &installed_fonts,
        );
        let mono_fallbacks = [
            "JetBrains Mono",
            "JetBrainsMono Nerd Font Mono",
            "JetBrainsMono Nerd Font",
            "Fira Code",
            "Cascadia Code",
            "Red Hat Mono",
            "Noto Sans Mono",
            "DejaVu Sans Mono",
            "Menlo",
            "Consolas",
            "DejaVu Sans",
        ];
        settings.editor.font_family =
            resolve_available_font(&settings.editor.font_family, &mono_fallbacks, &installed_fonts);
        settings.terminal.font_family = resolve_available_font(
            &settings.terminal.font_family,
            &mono_fallbacks,
            &installed_fonts,
        );

        let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_decorations: Some(WindowDecorations::Client),
                titlebar: Some(TitlebarOptions {
                    title: Some(format!("Oxide — {}", workspace_root.display()).into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                focus: true,
                show: true,
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    let mut ws = WorkspaceView::new(
                        workspace_root.clone(),
                        settings.clone(),
                        tokio_handle.clone(),
                        window,
                        cx,
                    );
                    for file in &initial_files {
                        ws.open_initial_file(file, window, cx);
                    }
                    if open_settings {
                        ws.open_settings_modal(window, cx);
                    }
                    ws
                })
            },
        )
        .expect("failed to open Oxide main window");

        cx.activate(true);
    });
}
