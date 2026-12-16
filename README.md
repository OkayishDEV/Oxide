<p align="center">
  <img src="assets/banner.png" alt="Oxide — GPU-Accelerated IDE in Rust" width="100%" />
</p>

<h1 align="center">◆ Oxide IDE</h1>

<p align="center">
  <strong>A blazing-fast, cross-platform, GPU-accelerated desktop IDE written 100% in Rust with GPUI.</strong><br/>
  Zero Electron. Zero WebViews. Pure native Vulkan / Metal / DirectX 12 performance.
</p>

<p align="center">
  <a href="https://github.com/OkayishDEV/Oxide/actions/workflows/ci.yml"><img src="https://github.com/OkayishDEV/Oxide/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
  <img src="https://img.shields.io/badge/Rust-2024_Edition-orange?logo=rust" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/UI-GPUI_0.2-blue" alt="GPUI" />
  <img src="https://img.shields.io/badge/Syntax-Tree--sitter_(8_Languages)-green" alt="Tree-sitter" />
  <img src="https://img.shields.io/badge/LSP-Full_IntelliSense-purple" alt="LSP" />
  <img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-lightgrey" alt="License" />
</p>

---

## Screenshots

### GPU-Rendered Editor, Interactive Minimap & Integrated Terminal (`Oxide Dark`)
<p align="center">
  <img src="assets/screenshot-editor.png" alt="Oxide IDE — Editor, Minimap, File Explorer & Integrated Terminal" width="100%" />
</p>

### Live Settings & 6 Built-in Themes (`Catppuccin Mocha`)
<p align="center">
  <img src="assets/screenshot-settings.png" alt="Oxide IDE — Interactive Settings & 6 Built-in Themes" width="100%" />
</p>

### Welcome Screen & Quick Actions (`Tokyo Night`)
<p align="center">
  <img src="assets/screenshot-welcome.png" alt="Oxide IDE — Welcome Screen in Tokyo Night" width="100%" />
</p>

---

## Why Oxide?

Modern IDEs shouldn't eat gigabytes of RAM or stutter on large files just to render text. **Oxide** combines the speed and architecture of a native GPU-rendered Rust engine ([GPUI](https://www.gpui.rs/) + `ropey` + `tree-sitter`) with the daily-driver polish developers expect from VS Code and JetBrains:

- **Native GPU Rendering**: Virtualized line rendering, interactive code minimap, spring-physics UI animations (togglable via `Ctrl/Cmd+Shift+A`), and a custom VS Code–style client-side title bar.
- **Real Language Intelligence**: Async JSON-RPC 2.0 LSP client with auto-triggered IntelliSense, signature help, documentation previews, hover cards, go-to-definition (`F12` / `Ctrl+Click`), find all references (`Shift+F12`), quick fixes / code actions (`Ctrl+.`), multi-file symbol rename (`F2`), format-on-save, wavy diagnostic underlines, and inline Error Lens.
- **Full Git Integration**: Gutter diff bars (added / modified / deleted vs `HEAD`), inline Git blame on the active line, color-coded unified diff previews, stage/unstage single or all files, discard changes, and commit right from the sidebar.
- **Multi-Tab Integrated Terminal**: Native cross-platform PTY (`portable-pty`) + VT100/ANSI terminal grid (`vte`) with theme-synced 16-color ANSI palettes, live PTY resizing, multiple shell tabs, and auto-discovered task runners.
- **6 Built-in Themes**: **Oxide Dark**, **Tokyo Night**, **Catppuccin Mocha**, **Gruvbox Dark**, **Nord**, and **Oxide Light** — updating UI chrome, syntax highlighting, and terminal ANSI colors simultaneously.

---

## Key Features

### Editor & IntelliSense
- **Rope-backed text engine** (`ropey`) with undo/redo, multi-cursor (`Alt+Up/Down`, `Ctrl/Cmd+D`, `Alt+Click`), mouse-drag selection, double-click word, triple-click line, smart Home, block `Tab` / `Shift+Tab` indent/outdent, move/duplicate/delete line, auto-closing pairs, matching bracket highlights, and same-word occurrence highlighting.
- **Interactive Code Minimap**: Proportional right-edge overview showing active viewport, cursor position, diagnostics, and Git diff markers — click anywhere to jump.
- **Tree-sitter Highlighting, Folding & Outline**: Built-in grammars for **Rust, TypeScript, TSX, JavaScript, Python, Go, JSON, and Markdown**, with AST code folding, symbol-aware breadcrumbs, Go to Symbol (`Ctrl/Cmd+Shift+O`), and a live Outline sidebar.
- **Cursor-Anchored LSP IntelliSense**: Auto-triggered completions (LSP + snippets + local buffer symbols) with kind badges and documentation preview pane, signature help parameter hints, code actions (`Ctrl+.`), and multi-file refactoring.

### Workspace, Search & Navigation
- **Full-Text Workspace Search & Replace (`Ctrl/Cmd+Shift+F`)**: `.gitignore`-aware literal & regex search across files with inline match highlighting, click-to-jump, and workspace-wide Replace All.
- **File Explorer with CRUD & Git Badges**: Lazily-loaded virtualized tree with live `notify` watching, New File/Folder, Rename, safe two-step Delete confirmation, language badges, and Git status indicators.
- **Resizable Workbench & Zen Mode (`F11`)**: Draggable resize sashes between Sidebar, Split Panes, and Bottom Panel; one-keystroke distraction-free Zen Mode; live Editor Zoom (`Ctrl+=` / `Ctrl+-` / `Ctrl+0`); interactive clickable Status Bar; and interactive Settings modal (`Ctrl/Cmd+,`).

---

## Architecture

Oxide is structured as a clean 6-crate Cargo workspace:

```text
Oxide/
├── Cargo.toml                 # Workspace root, profiles & platform patches
├── .oxide/tasks.json          # Project task runner definitions
└── crates/
    ├── oxide-core/            # Settings (JSON), 6 themes + ANSI palettes, snippets, tasks, async Git
    ├── oxide-fs/              # Lazy file tree + CRUD, debounced notify watcher, fuzzy & full-text search/replace
    ├── oxide-editor/          # Rope buffer, multi-cursor, Tree-sitter syntax/folding/symbols, find & replace
    ├── oxide-lsp/             # Async JSON-RPC 2.0 stdio LSP client & multi-language server manager
    ├── oxide-terminal/        # Native PTY (portable-pty), VT100/ANSI screen (vte), streaming task runner
    └── oxide-ui/              # GPUI desktop workbench: custom title bar, sidebar, split panes, minimap editor,
                               # multi-terminal bottom panel, command palette, settings modal, spring motion
```

---

## Keybindings

`Secondary` maps to **Cmd** on macOS and **Ctrl** on Linux / Windows.

| Category | Action | Shortcut |
| --- | --- | --- |
| **Navigation** | Command Palette | `Secondary+Shift+P` |
| | Quick Open File | `Secondary+P` |
| | Go to Symbol in Editor | `Secondary+Shift+O` |
| | Go to Line (`line:col`) | `Secondary+G` |
| | Search & Replace in Files | `Secondary+Shift+F` |
| **Workbench** | Toggle Sidebar / Bottom Panel | `Secondary+B` / `Secondary+J` |
| | Zen Mode (Distraction-Free) | `F11` |
| | Focus Terminal / Problems | ``Ctrl+` `` / `Secondary+Shift+M` |
| | Split Right / Split Down | `Secondary+\` / `Secondary+Shift+\` |
| | Next / Previous Tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| | Zoom In / Out / Reset | `Secondary+=` / `Secondary+-` / `Secondary+0` |
| | Open Settings / Toggle Animations | `Secondary+,` / `Secondary+Shift+A` |
| **Editing** | New / Save / Save As / Close Tab | `Secondary+N` / `S` / `Shift+S` / `W` |
| | Multi-Cursor Above / Below / Next Match | `Alt+Up` / `Alt+Down` / `Secondary+D` |
| | Duplicate / Delete / Move Line | `Secondary+Shift+D` / `Shift+K` / `Alt+Shift+Up/Down` |
| | Insert Line Below / Above | `Secondary+Enter` / `Secondary+Shift+Enter` |
| | Find & Replace in File | `Secondary+F` (`F3` / `Shift+F3`) |
| | Toggle Line Comment | `Secondary+/` |
| **LSP** | Completion / Signature Help / Hover | `Ctrl+Space` / `Secondary+Shift+Space` / `Secondary+K` |
| | Go to Definition / Find References | `F12` (`Secondary+Click`) / `Shift+F12` |
| | Quick Fix / Rename / Format | `Secondary+.` / `F2` / `Alt+Shift+F` |

---

## Building & Running

### Prerequisites

- **Rust 1.85+** (Rust 2024 Edition) via [rustup.rs](https://rustup.rs)
- **Linux**: `libxkbcommon-dev`, `libwayland-dev`, `libxcb1-dev`, `libvulkan-dev` (plus a Vulkan driver such as `vulkan-radeon`, `vulkan-intel`, or NVIDIA), `libfontconfig1-dev`, `pkg-config`
- **macOS**: Xcode Command Line Tools (Metal)
- **Windows**: MSVC Build Tools (DirectX 12)

### Quick Start

```bash
# Clone & launch Oxide in the current workspace
git clone https://github.com/OkayishDEV/Oxide.git
cd Oxide
cargo run --release -p oxide-ui

# Or open a specific project directory
cargo run --release -p oxide-ui -- /path/to/your/project

# Run the workspace test suite
cargo test -p oxide-core -p oxide-fs -p oxide-editor -p oxide-lsp -p oxide-terminal
cargo test -p oxide-ui motion
```

### Language Servers

Oxide auto-connects to installed language servers on `PATH`:

| Language | Default Server |
| --- | --- |
| Rust | `rust-analyzer` |
| TypeScript / TSX / JS | `typescript-language-server --stdio` |
| Python | `pyright-langserver --stdio` |
| Go | `gopls serve` |
| JSON | `vscode-json-language-server --stdio` |
| Markdown | `marksman server` |

Customize servers, themes, editor options, and terminal settings interactively via **Settings (`Ctrl/Cmd+,`)** or by editing `settings.json` in your platform config directory.

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
