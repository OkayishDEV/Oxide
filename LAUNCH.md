# Oxide IDE — Launch & Promotion Kit

Ready-to-post copy for sharing **Oxide** across developer communities once your GitHub repository is live. Replace `https://github.com/OkayishDEV/Oxide` with your published GitHub URL!

---

## 1. Hacker News (`Show HN`)

**Title:**
`Show HN: Oxide – A GPU-accelerated desktop IDE written in 100% Rust with GPUI`

**Post Text:**
> Hey HN! I built **Oxide**, a cross-platform, GPU-accelerated desktop IDE written entirely in Rust using GPUI (Zed's GPU UI framework) — no Electron, no webviews.
>
> Repo: https://github.com/OkayishDEV/Oxide
>
> What's inside (6-crate Cargo workspace):
> - **GPU-rendered editor**: `ropey` text buffer, Tree-sitter highlighting/folding/outline for 8 languages (Rust, TS/TSX, JS, Python, Go, JSON, Markdown), interactive code minimap, multi-cursor, drag selection, indent guides, auto-pairs, and same-word occurrence highlighting.
> - **Full LSP IntelliSense**: Async JSON-RPC 2.0 client supporting auto-triggered completions + docs preview, signature help, hover, go-to-definition (`F12` / `Ctrl+Click`), find all references (`Shift+F12`), quick fixes (`Ctrl+.`), multi-file rename (`F2`), wavy underlines, and inline Error Lens.
> - **Built-in Git**: Gutter diff bars vs `HEAD`, inline Git blame on the active line, color-coded diff previews, stage/unstage/discard, and commit.
> - **Multi-tab native PTY terminal**: `portable-pty` + `vte` with theme-synced 16-color ANSI palettes, live PTY resize, and auto-discovered task runners.
> - **Workbench polish**: Resizable panels, VS Code–style custom title bar, workspace full-text search & replace, Zen mode (`F11`), live Settings UI, togglable spring animations, and 6 built-in themes (Oxide Dark, Tokyo Night, Catppuccin Mocha, Gruvbox Dark, Nord, Oxide Light).
>
> Would love feedback from anyone building native desktop tools in Rust or experimenting with GPUI!

---

## 2. Reddit (`r/rust`, `r/linux`, `r/programming`)

**Title:**
`I built Oxide — a GPU-accelerated desktop IDE in pure Rust + GPUI (LSP IntelliSense, Minimap, Git Blame, Multi-Terminal, 6 Themes)`

**Body:**
> I've been building **Oxide**, a native cross-platform IDE written completely in Rust on top of GPUI (`gpui`), `ropey`, `tree-sitter`, `lsp-types`, `portable-pty`, and `vte`.
>
> **GitHub:** https://github.com/OkayishDEV/Oxide
>
> **Highlights:**
> - **Zero Electron / WebView**: Pure Vulkan / Metal / DX12 GPU-rendered UI with virtualized lines and togglable spring animations.
> - **Rich Editor**: Interactive code minimap, multi-cursor, drag selection, Tree-sitter syntax + AST folding + symbol outline (`Ctrl+Shift+O`), indent guides, and same-word highlights.
> - **Live LSP**: Works out-of-the-box with `rust-analyzer`, `typescript-language-server`, `pyright`, `gopls`, `vscode-json-language-server`, and `marksman` — including completions, signature help, hover, references, quick fixes, and multi-file rename.
> - **Git & Terminal**: Gutter diff indicators, inline Git blame, color-coded diff viewer, and a multi-tab PTY terminal whose 16-color ANSI palette updates live with all 6 themes.
> - **Workspace Power**: Full-text `.gitignore`-aware Search & Replace in Files, File Explorer CRUD, resizable panels, and Zen Mode (`F11`).
>
> Try it with `cargo run --release -p oxide-ui`. PRs, feedback, and theme ideas welcome!

---

## 3. X / Twitter Launch Thread

**Tweet 1:**
> Just open-sourced **Oxide** ◆ — a GPU-accelerated desktop IDE built 100% in Rust with GPUI.
>
> Zero Electron. Zero WebViews.
> - Interactive code minimap & Tree-sitter (8 languages)
> - Full LSP IntelliSense (completions, quick fixes, references, multi-file rename)
> - Git gutter diffs & inline blame
> - Multi-tab PTY terminal with 6 synced themes
>
> GitHub: https://github.com/OkayishDEV/Oxide
> #rustlang #opensource #devtools

**Tweet 2 (Reply):**
> Built as a clean 6-crate Cargo workspace (`oxide-core`, `oxide-fs`, `oxide-editor`, `oxide-lsp`, `oxide-terminal`, `oxide-ui`) so every subsystem stays modular and fast.
>
> Highlights:
> - VS Code–style custom title bar & resizable panels
> - Workspace-wide Search & Replace (`Ctrl+Shift+F`)
> - Zen Mode (`F11`) & live Editor Zoom
> - Togglable spring UI animations (`Ctrl+Shift+A`)
>
> Give it a ⭐ and try `cargo run --release -p oxide-ui`!

---

## 4. Discord / Rust Community Servers (`#showcase`)

> Hey everyone! Sharing **Oxide**, a GPU-accelerated IDE I built in pure Rust using GPUI (`gpui 0.2.2`), `ropey`, `tree-sitter`, `portable-pty`, and `vte`.
>
> Features include an interactive minimap, 8-language Tree-sitter highlighting + AST outline, async LSP IntelliSense (completions, signature help, quick fixes, find references, multi-file rename), Git gutter diffs + inline blame, workspace search & replace, multi-tab themed PTY terminal, Zen mode, and 6 themes.
>
> Repo: https://github.com/OkayishDEV/Oxide — feedback & contributions welcome!

---

## 5. GitHub Discoverability Checklist

Once pushed to GitHub:
1. Upload `assets/banner.png` in **Repo Settings → General → Social preview** so links on X, Reddit, Discord, and Slack render a rich preview card.
2. Add a live screen recording GIF/screenshot of Oxide running on your desktop right under the banner in `README.md` (visual demos 5x engagement on `r/rust` and HN!).
3. Submit to **This Week in Rust** (`https://github.com/rust-lang/this-week-in-rust`) and **awesome-rust**!
