# Contributing to Oxide

Thank you for your interest in contributing to **Oxide**!

## Development Setup

1. Install Rust 1.85+ via [rustup.rs](https://rustup.rs) (Oxide uses Rust Edition 2024).
2. Install platform GUI libraries:
   - **Linux**: `libxkbcommon-dev`, `libwayland-dev`, `libxcb1-dev`, `libvulkan-dev` (plus a Vulkan ICD like `vulkan-radeon`, `vulkan-intel`, or NVIDIA), `libfontconfig1-dev`, `pkg-config`.
   - **macOS**: Xcode Command Line Tools (Metal).
   - **Windows**: MSVC Build Tools (DirectX 12).
3. Run tests and launch the IDE:
   ```bash
   cargo test -p oxide-core -p oxide-fs -p oxide-editor -p oxide-lsp -p oxide-terminal
   cargo test -p oxide-ui motion
   cargo run -p oxide-ui
   ```

## Architecture Guidelines

- Keep non-UI logic inside `oxide-core`, `oxide-fs`, `oxide-editor`, `oxide-lsp`, or `oxide-terminal` so unit tests stay fast and headless.
- In `oxide-ui` (GPUI `0.2.2`):
  - Keep all `StyledText::with_highlights` spans strictly sorted and non-overlapping.
  - Defer cross-entity updates inside `cx.subscribe` / `cx.listener` callbacks via `cx.defer_in(window, ...)` or `window.defer(cx, ...)` to prevent re-entrant entity lease panics.
  - Keep custom easing functions passed to `.with_easing(...)` strictly within `0.0..=1.0`.

## Pull Requests

1. Fork the repository and create a feature branch (`git checkout -b feat/my-feature`).
2. Ensure `cargo build -p oxide-ui` and all workspace tests pass with zero warnings in Oxide crates.
3. Open a pull request describing the motivation and changes.
