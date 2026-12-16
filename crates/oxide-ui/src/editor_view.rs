use crate::actions::{
    AddCursorAbove, AddCursorBelow, CodeAction, Copy, Cut, DeleteLine, DismissOverlay,
    DuplicateLine, FindNext, FindPrev, FindReferences, FoldAll, FormatDocument, GotoDefinition,
    InsertLineAbove, InsertLineBelow, MoveLineDown, MoveLineUp, Paste, Redo, RenameSymbol,
    SaveFile, SelectAll, SelectNextOccurrence, ShowHover, ToggleComment, ToggleFindBar,
    ToggleFoldAtCursor, TriggerCompletion, TriggerSignatureHelp, Undo, UnfoldAll,
};
use crate::motion::{modal_spring_anim, quick_slide_anim, spring_overshoot, stagger_progress};
use crate::theme::GpuiTheme;
use gpui::{
    Animation, AnimationExt, App, Bounds, ClipboardItem, Context, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, FontWeight, HighlightStyle, Hsla, IntoElement, KeyDownEvent,
    MouseButton, MouseMoveEvent, Pixels, Point, ScrollStrategy, SharedString, StyledText,
    UTF16Selection, UnderlineStyle, UniformListScrollHandle, Window, canvas, div, prelude::*, px,
    uniform_list,
};
use lsp_types::{CompletionItem, CompletionItemKind, Documentation, InsertTextFormat, WorkspaceEdit};
use oxide_core::{EditorConfig, GitLineDiff, LanguageId, Snippet, SnippetRegistry};
use oxide_editor::{
    CursorPos, DocumentSymbolEntry, FindReplaceState, FoldManager, HighlightSpan, SyntaxEngine,
    TextBuffer, extract_document_symbols,
};
use oxide_lsp::{CodeActionItem, DiagnosticEntry, DiagnosticSeverity, SignatureHint};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// Events emitted by `EditorView` to `PaneView` and `WorkspaceView`.
#[derive(Debug, Clone)]
pub enum EditorEvent {
    BufferChanged {
        path: Option<PathBuf>,
        language: LanguageId,
        version: i32,
        text: String,
    },
    Saved {
        path: PathBuf,
        language: LanguageId,
        text: String,
    },
    RequestSaveAs,
    CursorMoved,
    RequestLineBlame {
        path: PathBuf,
        line: usize,
    },
    RequestCompletion {
        path: PathBuf,
        language: LanguageId,
        line: u32,
        col: u32,
    },
    RequestSignatureHelp {
        path: PathBuf,
        language: LanguageId,
        line: u32,
        col: u32,
    },
    RequestHover {
        path: PathBuf,
        language: LanguageId,
        line: u32,
        col: u32,
    },
    RequestGotoDefinition {
        path: PathBuf,
        language: LanguageId,
        line: u32,
        col: u32,
    },
    RequestReferences {
        path: PathBuf,
        language: LanguageId,
        line: u32,
        col: u32,
    },
    RequestCodeActions {
        path: PathBuf,
        language: LanguageId,
        line: u32,
        col: u32,
    },
    ApplyWorkspaceEdit(WorkspaceEdit),
    RequestFormat {
        path: PathBuf,
        language: LanguageId,
    },
    RequestRename {
        path: PathBuf,
        language: LanguageId,
        line: u32,
        col: u32,
        new_name: String,
    },
}

/// GPU-rendered, virtualized code editor with Tree-sitter highlighting, multi-cursor,
/// wavy diagnostic underlines, indent guides, bracket matching, auto-pairs, drag selection,
/// clipboard, and live LSP IntelliSense (completions, signature help, hover, code actions, references).
pub struct EditorView {
    pub buffer: TextBuffer,
    syntax: SyntaxEngine,
    folds: FoldManager,
    pub find: FindReplaceState,
    snippets: SnippetRegistry,
    cached_highlights: Vec<Vec<HighlightSpan>>,
    cached_visible_lines: Vec<usize>,
    cached_symbols: Vec<DocumentSymbolEntry>,
    cached_brackets: Option<(usize, usize)>,
    cached_word_under_cursor: Option<String>,
    git_diffs: HashMap<usize, GitLineDiff>,
    active_line_blame: Option<(usize, String)>,
    blame_gen: usize,
    diagnostics: Vec<DiagnosticEntry>,
    /// Raw completions received from the language server.
    lsp_completions: Vec<CompletionItem>,
    /// Filtered & ranked completions (LSP + snippets + local buffer identifiers).
    completions: Vec<CompletionItem>,
    completion_selected: usize,
    show_completions: bool,
    intellisense_gen: usize,
    signature_hint: Option<SignatureHint>,
    code_actions: Vec<CodeActionItem>,
    code_action_selected: usize,
    show_code_actions: bool,
    hover_text: Option<String>,
    rename_mode: bool,
    rename_input: String,
    find_focus_replace: bool,
    is_dragging: bool,
    marked_range: Option<Range<usize>>,
    scroll_handle: UniformListScrollHandle,
    editor_origin_x: Rc<Cell<f32>>,
    top_visible_index: Rc<Cell<usize>>,
    focus_handle: FocusHandle,
    config: EditorConfig,
    animations_enabled: bool,
    find_anim_gen: usize,
    overlay_anim_gen: usize,
    theme: GpuiTheme,
}

impl EventEmitter<EditorEvent> for EditorView {}

impl Focusable for EditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EditorView {
    pub fn new(
        buffer: TextBuffer,
        config: EditorConfig,
        animations_enabled: bool,
        theme: GpuiTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            buffer,
            syntax: SyntaxEngine::new(),
            folds: FoldManager::default(),
            find: FindReplaceState::default(),
            snippets: SnippetRegistry::default(),
            cached_highlights: Vec::new(),
            cached_visible_lines: Vec::new(),
            cached_symbols: Vec::new(),
            cached_brackets: None,
            cached_word_under_cursor: None,
            git_diffs: HashMap::new(),
            active_line_blame: None,
            blame_gen: 0,
            diagnostics: Vec::new(),
            lsp_completions: Vec::new(),
            completions: Vec::new(),
            completion_selected: 0,
            show_completions: false,
            intellisense_gen: 0,
            signature_hint: None,
            code_actions: Vec::new(),
            code_action_selected: 0,
            show_code_actions: false,
            hover_text: None,
            rename_mode: false,
            rename_input: String::new(),
            find_focus_replace: false,
            is_dragging: false,
            marked_range: None,
            scroll_handle: UniformListScrollHandle::new(),
            editor_origin_x: Rc::new(Cell::new(0.0)),
            top_visible_index: Rc::new(Cell::new(0)),
            focus_handle: cx.focus_handle(),
            config,
            animations_enabled,
            find_anim_gen: 0,
            overlay_anim_gen: 0,
            theme,
        };
        view.recompute_syntax_and_folds();
        view
    }

    pub fn set_animations_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.animations_enabled = enabled;
        cx.notify();
    }

    pub fn set_config(&mut self, config: EditorConfig, cx: &mut Context<Self>) {
        self.buffer.set_tab_size(config.tab_size);
        self.config = config;
        cx.notify();
    }

    pub fn set_language(&mut self, language: LanguageId, cx: &mut Context<Self>) {
        self.buffer.set_language(language);
        self.recompute_syntax_and_folds();
        cx.notify();
    }

    pub fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        if self.buffer.reload_from_disk().is_ok() {
            self.recompute_syntax_and_folds();
            cx.notify();
        }
    }

    pub fn set_git_diffs(&mut self, diffs: HashMap<usize, GitLineDiff>, cx: &mut Context<Self>) {
        self.git_diffs = diffs;
        cx.notify();
    }

    pub fn set_line_blame(&mut self, line: usize, blame: Option<String>, cx: &mut Context<Self>) {
        self.active_line_blame = blame.map(|b| (line, b));
        cx.notify();
    }

    pub fn save_as(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if let Err(err) = self.buffer.save_as(path.clone()) {
            tracing::warn!("Could not save_as buffer: {err}");
            return;
        }
        self.recompute_syntax_and_folds();
        cx.emit(EditorEvent::Saved {
            path,
            language: self.buffer.language(),
            text: self.buffer.text(),
        });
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

    /// Receive completions from the language server and merge with snippets/local symbols.
    pub fn set_completions(&mut self, items: Vec<CompletionItem>, cx: &mut Context<Self>) {
        self.lsp_completions = items;
        self.rebuild_filtered_completions(true);
        if self.show_completions {
            self.overlay_anim_gen = self.overlay_anim_gen.wrapping_add(1);
        }
        cx.notify();
    }

    pub fn set_signature_hint(&mut self, hint: Option<SignatureHint>, cx: &mut Context<Self>) {
        self.signature_hint = hint;
        cx.notify();
    }

    pub fn set_code_actions(&mut self, actions: Vec<CodeActionItem>, cx: &mut Context<Self>) {
        self.code_actions = actions;
        self.code_action_selected = 0;
        self.show_code_actions = !self.code_actions.is_empty();
        if self.show_code_actions {
            self.show_completions = false;
            self.overlay_anim_gen = self.overlay_anim_gen.wrapping_add(1);
        }
        cx.notify();
    }

    pub fn symbols(&self) -> &[DocumentSymbolEntry] {
        &self.cached_symbols
    }

    fn enclosing_symbol(&self, line: usize) -> Option<&DocumentSymbolEntry> {
        self.cached_symbols
            .iter()
            .rev()
            .find(|s| s.line <= line)
    }

    fn apply_selected_code_action(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.code_actions.get(self.code_action_selected).cloned() else {
            self.show_code_actions = false;
            return;
        };
        self.show_code_actions = false;
        if let Some(edit) = action.edit {
            cx.emit(EditorEvent::ApplyWorkspaceEdit(edit));
        }
        cx.notify();
    }

    pub fn set_hover(&mut self, text: Option<String>, cx: &mut Context<Self>) {
        self.hover_text = text;
        self.overlay_anim_gen = self.overlay_anim_gen.wrapping_add(1);
        cx.notify();
    }

    pub fn apply_formatted_text(&mut self, new_text: &str, cx: &mut Context<Self>) {
        self.buffer.replace_all(new_text);
        self.after_buffer_edit(cx);
    }

    pub fn goto_position(&mut self, line: usize, col: usize, cx: &mut Context<Self>) {
        self.buffer.set_cursor_pos(CursorPos { line, col });
        self.cached_brackets = self.buffer.matching_brackets();
        if let Some(vis_idx) = self.cached_visible_lines.iter().position(|&l| l == line) {
            self.scroll_handle
                .scroll_to_item(vis_idx, ScrollStrategy::Center);
        }
        cx.emit(EditorEvent::CursorMoved);
        cx.notify();
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.buffer.path().is_none() {
            cx.emit(EditorEvent::RequestSaveAs);
            return;
        }
        if let Err(err) = self.buffer.save() {
            tracing::warn!("Could not save buffer: {err}");
            return;
        }
        if let Some(path) = self.buffer.path() {
            cx.emit(EditorEvent::Saved {
                path: path.to_path_buf(),
                language: self.buffer.language(),
                text: self.buffer.text(),
            });
            if self.config.format_on_save {
                cx.emit(EditorEvent::RequestFormat {
                    path: path.to_path_buf(),
                    language: self.buffer.language(),
                });
            }
        }
        cx.notify();
    }

    fn recompute_syntax_and_folds(&mut self) {
        let source = self.buffer.text();
        let lang = self.buffer.language();
        self.cached_highlights = self.syntax.highlight_lines(lang, &source);
        let tree = self.syntax.parse(lang, &source);
        self.cached_symbols = extract_document_symbols(lang, &source, tree.as_ref());
        self.folds.update_from_tree(tree.as_ref());
        self.cached_visible_lines = self.folds.visible_lines(self.buffer.len_lines());
        self.cached_brackets = self.buffer.matching_brackets();
        self.cached_word_under_cursor = self.buffer.word_under_cursor();
        if self.find.open {
            self.find.recompute(&self.buffer);
        }
    }

    fn after_buffer_edit(&mut self, cx: &mut Context<Self>) {
        self.recompute_syntax_and_folds();
        self.scroll_cursor_into_view();
        cx.emit(EditorEvent::BufferChanged {
            path: self.buffer.path().map(PathBuf::from),
            language: self.buffer.language(),
            version: self.buffer.version(),
            text: self.buffer.text(),
        });
        cx.emit(EditorEvent::CursorMoved);
        cx.notify();
    }

    fn after_cursor_move(&mut self, cx: &mut Context<Self>) {
        self.cached_brackets = self.buffer.matching_brackets();
        self.cached_word_under_cursor = self.buffer.word_under_cursor();
        self.hover_text = None;
        self.schedule_git_blame(cx);
        cx.emit(EditorEvent::CursorMoved);
        cx.notify();
    }

    fn schedule_git_blame(&mut self, cx: &mut Context<Self>) {
        if !self.config.git_blame_inline {
            self.active_line_blame = None;
            return;
        }
        let Some(path) = self.buffer.path().map(PathBuf::from) else {
            return;
        };
        let line = self.buffer.primary_cursor_pos().line;
        if self.active_line_blame.as_ref().map(|(l, _)| *l) == Some(line) {
            return;
        }
        self.blame_gen = self.blame_gen.wrapping_add(1);
        let expected = self.blame_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(280))
                .await;
            let _ = this.update(cx, |ed, cx| {
                if ed.blame_gen == expected {
                    cx.emit(EditorEvent::RequestLineBlame { path, line });
                }
            });
        })
        .detach();
    }

    fn scroll_cursor_into_view(&self) {
        let line = self.buffer.primary_cursor_pos().line;
        if let Some(vis_idx) = self.cached_visible_lines.iter().position(|&l| l == line) {
            self.scroll_handle
                .scroll_to_item(vis_idx, ScrollStrategy::Center);
        }
    }

    /// Merge LSP completions + built-in snippets + local buffer identifiers and rank against prefix.
    fn rebuild_filtered_completions(&mut self, open_if_nonempty: bool) {
        let prefix = self.buffer.current_word_prefix();
        let prefix_lower = prefix.to_ascii_lowercase();
        let mut seen = HashSet::new();
        let mut merged: Vec<(i32, CompletionItem)> = Vec::new();

        // 1. Prioritize live LSP server completions
        for item in &self.lsp_completions {
            let filter_key = item
                .filter_text
                .as_deref()
                .unwrap_or(&item.label)
                .to_ascii_lowercase();
            let score = if prefix_lower.is_empty() {
                200
            } else if filter_key.starts_with(&prefix_lower) {
                300 - (filter_key.len() as i32)
            } else if filter_key.contains(&prefix_lower) {
                180 - (filter_key.len() as i32)
            } else {
                continue;
            };
            if seen.insert(item.label.clone()) {
                merged.push((score, item.clone()));
            }
        }

        // 2. Language snippets matching current prefix
        if !prefix_lower.is_empty() {
            for snip in self.snippets.matching(self.buffer.language(), &prefix_lower) {
                if seen.insert(snip.prefix.clone()) {
                    merged.push((
                        220,
                        CompletionItem {
                            label: snip.prefix.clone(),
                            kind: Some(CompletionItemKind::SNIPPET),
                            detail: Some(snip.description.clone()),
                            insert_text: Some(snip.body.clone()),
                            insert_text_format: Some(InsertTextFormat::SNIPPET),
                            ..Default::default()
                        },
                    ));
                }
            }
        }

        // 3. Local buffer identifiers (instant fallback even when no LSP binary is installed)
        if prefix.len() >= 2 {
            for ident in self.buffer.buffer_identifiers(250) {
                if ident == prefix {
                    continue;
                }
                let lower = ident.to_ascii_lowercase();
                let score = if lower.starts_with(&prefix_lower) {
                    120 - (ident.len() as i32)
                } else if lower.contains(&prefix_lower) {
                    60 - (ident.len() as i32)
                } else {
                    continue;
                };
                if seen.insert(ident.clone()) {
                    merged.push((
                        score,
                        CompletionItem {
                            label: ident,
                            kind: Some(CompletionItemKind::TEXT),
                            detail: Some("buffer".into()),
                            ..Default::default()
                        },
                    ));
                }
            }
        }

        merged.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
        self.completions = merged.into_iter().take(24).map(|(_, it)| it).collect();
        if self.completion_selected >= self.completions.len() {
            self.completion_selected = 0;
        }
        if open_if_nonempty {
            self.show_completions = !self.completions.is_empty();
        } else if self.completions.is_empty() {
            self.show_completions = false;
        }
    }

    /// Schedule debounced auto-IntelliSense after typing trigger characters or identifiers.
    fn schedule_intellisense(&mut self, typed: &str, cx: &mut Context<Self>) {
        let is_sig_trigger = matches!(typed, "(" | ",");
        let is_comp_trigger = matches!(typed, "." | ":" | "/" | "@" | "<");
        let prefix = self.buffer.current_word_prefix();

        if typed == ")" || typed == ";" || typed == " " {
            self.show_completions = false;
            if typed == ")" || typed == ";" {
                self.signature_hint = None;
            }
            return;
        }

        // Immediately show local/snippet completions while LSP responds
        if prefix.len() >= 2 {
            self.rebuild_filtered_completions(true);
        } else if !is_comp_trigger {
            self.show_completions = false;
        }

        if !is_comp_trigger && !is_sig_trigger && prefix.len() < 2 {
            return;
        }

        self.intellisense_gen = self.intellisense_gen.wrapping_add(1);
        let expected_gen = self.intellisense_gen;
        let path = self.buffer.path().map(PathBuf::from);
        let language = self.buffer.language();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(110))
                .await;
            let _ = this.update(cx, |ed, cx| {
                if ed.intellisense_gen != expected_gen {
                    return;
                }
                let Some(path) = path else { return };
                let (line, col) = ed.buffer.byte_to_lsp_pos(ed.buffer.primary_selection().head);
                if is_sig_trigger {
                    cx.emit(EditorEvent::RequestSignatureHelp {
                        path,
                        language,
                        line,
                        col,
                    });
                } else {
                    cx.emit(EditorEvent::RequestCompletion {
                        path,
                        language,
                        line,
                        col,
                    });
                }
            });
        })
        .detach();
    }

    fn accept_completion(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.completions.get(self.completion_selected).cloned() else {
            self.show_completions = false;
            return;
        };
        let raw_insert = item.insert_text.unwrap_or(item.label);
        let head = self.buffer.primary_selection().head;
        let (ws, _) = self.buffer.word_bounds_at(head);

        if item.insert_text_format == Some(InsertTextFormat::SNIPPET)
            || raw_insert.contains("$0")
            || raw_insert.contains("${")
        {
            let pos = self.buffer.byte_to_pos(head);
            let line_text = self.buffer.line_text(pos.line);
            let indent: String = line_text
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let expanded = Snippet {
                prefix: String::new(),
                description: String::new(),
                body: raw_insert,
            }
            .expand(&indent);
            self.buffer.replace_range(ws..head, &expanded.text);
            self.buffer
                .set_selection(oxide_editor::Selection::caret(ws + expanded.cursor_offset));
        } else {
            self.buffer.replace_range(ws..head, &raw_insert);
        }

        self.show_completions = false;
        self.after_buffer_edit(cx);
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;

        // 1. Rename modal input mode
        if self.rename_mode {
            match key {
                "escape" => {
                    self.rename_mode = false;
                    self.rename_input.clear();
                    cx.notify();
                    return;
                }
                "enter" => {
                    let new_name = self.rename_input.trim().to_string();
                    self.rename_mode = false;
                    self.rename_input.clear();
                    if !new_name.is_empty() {
                        if let Some(path) = self.buffer.path() {
                            let (line, col) =
                                self.buffer.byte_to_lsp_pos(self.buffer.primary_selection().head);
                            cx.emit(EditorEvent::RequestRename {
                                path: path.to_path_buf(),
                                language: self.buffer.language(),
                                line,
                                col,
                                new_name,
                            });
                        }
                    }
                    cx.notify();
                    return;
                }
                "backspace" => {
                    self.rename_input.pop();
                    cx.notify();
                    return;
                }
                _ => {
                    if let Some(ch) = &event.keystroke.key_char {
                        if !mods.control && !mods.platform {
                            self.rename_input.push_str(ch);
                            cx.notify();
                            return;
                        }
                    }
                }
            }
            return;
        }

        // 2. Find & Replace bar keyboard input
        if self.find.open
            && (matches!(key, "enter" | "tab" | "backspace" | "escape")
                || (event.keystroke.key_char.is_some() && !mods.control && !mods.platform && !mods.alt))
        {
            if key == "escape" {
                self.find.open = false;
                cx.notify();
                return;
            }
            if key == "tab" {
                self.find_focus_replace = !self.find_focus_replace;
                cx.notify();
                return;
            }
            if key == "enter" {
                if self.find_focus_replace {
                    self.find.replace_current(&mut self.buffer);
                    self.after_buffer_edit(cx);
                } else {
                    self.find.find_next(&mut self.buffer);
                    self.scroll_cursor_into_view();
                    cx.notify();
                }
                return;
            }
            if key == "backspace" {
                if self.find_focus_replace {
                    self.find.replacement.pop();
                } else {
                    self.find.query.pop();
                    self.find.recompute(&self.buffer);
                }
                cx.notify();
                return;
            }
            if let Some(ch) = &event.keystroke.key_char {
                if self.find_focus_replace {
                    self.find.replacement.push_str(ch);
                } else {
                    self.find.query.push_str(ch);
                    self.find.recompute(&self.buffer);
                }
                cx.notify();
                return;
            }
        }

        // 2b. Code Actions / Quick Fix popup navigation
        if self.show_code_actions {
            match key {
                "down" => {
                    if !self.code_actions.is_empty() {
                        self.code_action_selected =
                            (self.code_action_selected + 1) % self.code_actions.len();
                    }
                    cx.notify();
                    return;
                }
                "up" => {
                    if !self.code_actions.is_empty() {
                        self.code_action_selected = self
                            .code_action_selected
                            .checked_sub(1)
                            .unwrap_or(self.code_actions.len() - 1);
                    }
                    cx.notify();
                    return;
                }
                "enter" => {
                    self.apply_selected_code_action(cx);
                    return;
                }
                "escape" => {
                    self.show_code_actions = false;
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        // 3. Completion popup navigation
        if self.show_completions {
            match key {
                "down" => {
                    if !self.completions.is_empty() {
                        self.completion_selected =
                            (self.completion_selected + 1) % self.completions.len();
                    }
                    cx.notify();
                    return;
                }
                "up" => {
                    if !self.completions.is_empty() {
                        self.completion_selected = self
                            .completion_selected
                            .checked_sub(1)
                            .unwrap_or(self.completions.len() - 1);
                    }
                    cx.notify();
                    return;
                }
                "enter" | "tab" => {
                    self.accept_completion(cx);
                    return;
                }
                "escape" => {
                    self.show_completions = false;
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        let shift = mods.shift;
        let word_mod = mods.control || mods.alt;

        // Word-level navigation & deletion (Ctrl+Left, Ctrl+Right, Ctrl+Backspace)
        if word_mod && !mods.platform {
            match key {
                "left" => {
                    self.buffer.move_word_left(shift);
                    self.after_cursor_move(cx);
                    return;
                }
                "right" => {
                    self.buffer.move_word_right(shift);
                    self.after_cursor_move(cx);
                    return;
                }
                "backspace" if mods.control => {
                    self.buffer.delete_word_backward();
                    self.show_completions = false;
                    self.after_buffer_edit(cx);
                    return;
                }
                _ => {}
            }
        }

        // Skip control/platform chords handled by GPUI actions
        if mods.control || mods.platform || mods.alt {
            return;
        }

        match key {
            "left" => {
                self.buffer.move_left(shift);
                self.show_completions = false;
                self.after_cursor_move(cx);
            }
            "right" => {
                self.buffer.move_right(shift);
                self.show_completions = false;
                self.after_cursor_move(cx);
            }
            "up" => {
                self.buffer.move_up(shift);
                self.scroll_cursor_into_view();
                self.after_cursor_move(cx);
            }
            "down" => {
                self.buffer.move_down(shift);
                self.scroll_cursor_into_view();
                self.after_cursor_move(cx);
            }
            "pageup" => {
                self.buffer.page_up(24, shift);
                self.scroll_cursor_into_view();
                self.after_cursor_move(cx);
            }
            "pagedown" => {
                self.buffer.page_down(24, shift);
                self.scroll_cursor_into_view();
                self.after_cursor_move(cx);
            }
            "home" => {
                self.buffer.move_smart_home(shift);
                self.after_cursor_move(cx);
            }
            "end" => {
                self.buffer.move_line_end(shift);
                self.after_cursor_move(cx);
            }
            "backspace" => {
                self.buffer.backspace();
                if self.show_completions {
                    self.rebuild_filtered_completions(false);
                }
                self.after_buffer_edit(cx);
            }
            "delete" => {
                self.buffer.delete_forward();
                self.after_buffer_edit(cx);
            }
            "enter" => {
                self.buffer.insert_newline(self.config.auto_indent);
                self.show_completions = false;
                self.signature_hint = None;
                self.after_buffer_edit(cx);
            }
            "tab" => {
                if shift {
                    self.buffer.outdent_lines();
                } else if !self.buffer.indent_selected_lines() {
                    self.buffer.insert_tab_or_snippet(&self.snippets);
                }
                self.show_completions = false;
                self.after_buffer_edit(cx);
            }
            "escape" => {
                self.buffer.collapse_to_primary();
                self.hover_text = None;
                self.signature_hint = None;
                self.show_completions = false;
                self.show_code_actions = false;
                cx.notify();
            }
            _ => {
                if let Some(ch) = &event.keystroke.key_char {
                    if !ch.is_empty() && !ch.chars().all(|c| c.is_control()) {
                        if self.config.auto_close_pairs {
                            self.buffer.insert_typed_text(ch);
                        } else {
                            self.buffer.insert_text(ch);
                        }
                        self.after_buffer_edit(cx);
                        self.schedule_intellisense(ch, cx);
                    }
                }
            }
        }
    }

    fn build_line_highlights(
        &self,
        line_idx: usize,
        line_text: &str,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let line_len = line_text.len();
        if line_len == 0 {
            return Vec::new();
        }

        // Collect layered spans; GPUI `StyledText::with_highlights` requires strictly
        // sorted, non-overlapping UTF-8 char-boundary ranges.
        let mut syntax_layers: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut bg_layers: Vec<(Range<usize>, Hsla)> = Vec::new();
        let mut underline_layers: Vec<(Range<usize>, Hsla)> = Vec::new();
        let mut caret_ranges: Vec<Range<usize>> = Vec::new();

        // 1. Tree-sitter syntax highlight spans
        if let Some(spans) = self.cached_highlights.get(line_idx) {
            for span in spans {
                let start = span.range.start.min(line_len);
                let end = span.range.end.min(line_len);
                if end > start
                    && line_text.is_char_boundary(start)
                    && line_text.is_char_boundary(end)
                {
                    let is_comment = span.scope == oxide_editor::HighlightScope::Comment;
                    let is_heading = span.scope == oxide_editor::HighlightScope::Heading;
                    syntax_layers.push((
                        start..end,
                        HighlightStyle {
                            color: Some(self.theme.syntax_color(span.scope)),
                            font_weight: if is_heading {
                                Some(FontWeight::BOLD)
                            } else {
                                None
                            },
                            font_style: if is_comment {
                                Some(gpui::FontStyle::Italic)
                            } else {
                                None
                            },
                            ..Default::default()
                        },
                    ));
                }
            }
        }

        let line_byte_range = self.buffer.line_byte_range(line_idx);

        // 2. Wavy diagnostic underlines on exact LSP ranges
        for diag in &self.diagnostics {
            if diag.line as usize == line_idx {
                let s_byte = self.buffer.lsp_pos_to_byte(diag.line, diag.col);
                let e_byte = if diag.end_line == diag.line && diag.end_col > diag.col {
                    self.buffer.lsp_pos_to_byte(diag.end_line, diag.end_col)
                } else {
                    (s_byte + 1).min(line_byte_range.end)
                };
                let s = s_byte.saturating_sub(line_byte_range.start).min(line_len);
                let e = e_byte
                    .saturating_sub(line_byte_range.start)
                    .max(s + 1)
                    .min(line_len);
                if e > s && line_text.is_char_boundary(s) && line_text.is_char_boundary(e) {
                    let color = match diag.severity {
                        DiagnosticSeverity::Error => self.theme.error,
                        DiagnosticSeverity::Warning => self.theme.warning,
                        DiagnosticSeverity::Information => self.theme.info,
                        DiagnosticSeverity::Hint => self.theme.hint,
                    };
                    underline_layers.push((s..e, color));
                }
            }
        }

        // 3. Matching bracket highlights
        if let Some((open_b, close_b)) = self.cached_brackets {
            for b in [open_b, close_b] {
                if b >= line_byte_range.start && b < line_byte_range.end {
                    let rel = (b - line_byte_range.start).min(line_len);
                    let end = (rel + 1).min(line_len);
                    if end > rel
                        && line_text.is_char_boundary(rel)
                        && line_text.is_char_boundary(end)
                    {
                        bg_layers.push((rel..end, self.theme.accent_muted));
                    }
                }
            }
        }

        // 3b. Same-word occurrence highlighting across visible lines
        if let Some(word) = &self.cached_word_under_cursor {
            if !self.find.open && word.len() >= 2 && word.len() <= line_len {
                let mut search_from = 0usize;
                while let Some(pos) = line_text[search_from..].find(word.as_str()) {
                    let s = search_from + pos;
                    let e = s + word.len();
                    let left_ok = s == 0
                        || !line_text[..s]
                            .chars()
                            .next_back()
                            .map(|c| c.is_alphanumeric() || c == '_')
                            .unwrap_or(false);
                    let right_ok = e >= line_len
                        || !line_text[e..]
                            .chars()
                            .next()
                            .map(|c| c.is_alphanumeric() || c == '_')
                            .unwrap_or(false);
                    if left_ok && right_ok && line_text.is_char_boundary(s) && line_text.is_char_boundary(e) {
                        bg_layers.push((s..e, self.theme.hover_bg));
                    }
                    search_from = e;
                    if search_from >= line_len {
                        break;
                    }
                }
            }
        }

        // 4. Find match highlights on this line
        if self.find.open {
            for m in &self.find.matches {
                if m.line == line_idx {
                    let s = m
                        .range
                        .start
                        .saturating_sub(line_byte_range.start)
                        .min(line_len);
                    let e = m
                        .range
                        .end
                        .saturating_sub(line_byte_range.start)
                        .min(line_len);
                    if e > s && line_text.is_char_boundary(s) && line_text.is_char_boundary(e) {
                        bg_layers.push((s..e, self.theme.editor_match_highlight));
                    }
                }
            }
        }

        // 5. Multi-cursor selection backgrounds & carets
        for sel in self.buffer.selections() {
            if !sel.is_empty() {
                let sel_s = sel.start().max(line_byte_range.start);
                let sel_e = sel.end().min(line_byte_range.end);
                if sel_e > sel_s {
                    let s = (sel_s - line_byte_range.start).min(line_len);
                    let e = (sel_e - line_byte_range.start).min(line_len);
                    if e > s && line_text.is_char_boundary(s) && line_text.is_char_boundary(e) {
                        bg_layers.push((s..e, self.theme.editor_selection));
                    }
                }
            }
            if sel.head >= line_byte_range.start && sel.head <= line_byte_range.end {
                let rel = (sel.head - line_byte_range.start).min(line_len);
                if rel < line_len && line_text.is_char_boundary(rel) {
                    let next_ch_len = line_text[rel..]
                        .chars()
                        .next()
                        .map(char::len_utf8)
                        .unwrap_or(1);
                    let end = (rel + next_ch_len).min(line_len);
                    if end > rel && line_text.is_char_boundary(end) {
                        caret_ranges.push(rel..end);
                    }
                }
            }
        }

        // Flatten all layers onto sorted, atomic, non-overlapping boundary intervals.
        let mut points: Vec<usize> = Vec::with_capacity(
            (syntax_layers.len()
                + bg_layers.len()
                + underline_layers.len()
                + caret_ranges.len())
                * 2,
        );
        for (r, _) in &syntax_layers {
            points.push(r.start);
            points.push(r.end);
        }
        for (r, _) in &bg_layers {
            points.push(r.start);
            points.push(r.end);
        }
        for (r, _) in &underline_layers {
            points.push(r.start);
            points.push(r.end);
        }
        for r in &caret_ranges {
            points.push(r.start);
            points.push(r.end);
        }
        points.sort_unstable();
        points.dedup();

        let mut out: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for pair in points.windows(2) {
            let (s, e) = (pair[0], pair[1]);
            if e <= s {
                continue;
            }
            let mut style = HighlightStyle::default();
            let mut has_any = false;

            for (r, st) in &syntax_layers {
                if r.start <= s && e <= r.end {
                    style.color = st.color.or(style.color);
                    style.font_weight = st.font_weight.or(style.font_weight);
                    style.font_style = st.font_style.or(style.font_style);
                    has_any = true;
                }
            }
            for (r, bg) in &bg_layers {
                if r.start <= s && e <= r.end {
                    style.background_color = Some(*bg);
                    has_any = true;
                }
            }
            for (r, ucol) in &underline_layers {
                if r.start <= s && e <= r.end {
                    style.underline = Some(UnderlineStyle {
                        thickness: px(1.5),
                        color: Some(*ucol),
                        wavy: true,
                    });
                    has_any = true;
                }
            }
            for r in &caret_ranges {
                if r.start <= s && e <= r.end {
                    style.background_color = Some(self.theme.cursor);
                    style.color = Some(self.theme.editor_background);
                    has_any = true;
                }
            }

            if has_any {
                out.push((s..e, style));
            }
        }
        out
    }

    fn diagnostic_for_line(&self, line_idx: usize) -> Option<&DiagnosticEntry> {
        self.diagnostics
            .iter()
            .filter(|d| d.line as usize == line_idx)
            .min_by_key(|d| match d.severity {
                DiagnosticSeverity::Error => 0,
                DiagnosticSeverity::Warning => 1,
                DiagnosticSeverity::Information => 2,
                DiagnosticSeverity::Hint => 3,
            })
    }

    fn completion_kind_badge(&self, kind: Option<CompletionItemKind>) -> (&'static str, Hsla) {
        match kind {
            Some(CompletionItemKind::FUNCTION | CompletionItemKind::METHOD | CompletionItemKind::CONSTRUCTOR) => {
                ("ƒ", self.theme.accent)
            }
            Some(CompletionItemKind::STRUCT | CompletionItemKind::CLASS) => {
                ("S", self.theme.warning)
            }
            Some(CompletionItemKind::INTERFACE | CompletionItemKind::TYPE_PARAMETER) => {
                ("I", self.theme.hint)
            }
            Some(CompletionItemKind::ENUM | CompletionItemKind::ENUM_MEMBER) => {
                ("E", self.theme.warning)
            }
            Some(CompletionItemKind::VARIABLE | CompletionItemKind::FIELD | CompletionItemKind::PROPERTY) => {
                ("v", self.theme.info)
            }
            Some(CompletionItemKind::KEYWORD) => ("K", self.theme.error),
            Some(CompletionItemKind::SNIPPET) => ("✂", self.theme.git_added),
            Some(CompletionItemKind::MODULE) => ("M", self.theme.text_muted),
            Some(CompletionItemKind::CONSTANT) => ("C", self.theme.warning),
            _ => ("•", self.theme.text_muted),
        }
    }
}

fn completion_doc_text(item: &CompletionItem) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(detail) = &item.detail {
        if !detail.is_empty() {
            parts.push(detail.clone());
        }
    }
    if let Some(doc) = &item.documentation {
        let s = match doc {
            Documentation::String(s) => s.clone(),
            Documentation::MarkupContent(m) => m.value.clone(),
        };
        if !s.is_empty() {
            parts.push(s);
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("\n\n"))
    }
}

impl EntityInputHandler for EditorView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let start = self.buffer.utf16_to_byte(range_utf16.start);
        let end = self.buffer.utf16_to_byte(range_utf16.end);
        actual_range.replace(range_utf16);
        Some(self.buffer.rope().byte_slice(start..end).to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let sel = self.buffer.primary_selection();
        let start = self.buffer.byte_to_utf16(sel.start());
        let end = self.buffer.byte_to_utf16(sel.end());
        Some(UTF16Selection {
            range: start..end,
            reversed: sel.head < sel.anchor,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range.clone()
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked_range = None;
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(r) = range_utf16 {
            let start = self.buffer.utf16_to_byte(r.start);
            let end = self.buffer.utf16_to_byte(r.end);
            self.buffer.replace_range(start..end, text);
        } else {
            self.buffer.insert_text(text);
        }
        self.marked_range = None;
        self.after_buffer_edit(cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start_byte = range_utf16
            .as_ref()
            .map(|r| self.buffer.utf16_to_byte(r.start))
            .unwrap_or_else(|| self.buffer.primary_selection().start());
        let end_byte = range_utf16
            .as_ref()
            .map(|r| self.buffer.utf16_to_byte(r.end))
            .unwrap_or_else(|| self.buffer.primary_selection().end());
        self.buffer.replace_range(start_byte..end_byte, new_text);
        let mark_start = self.buffer.byte_to_utf16(start_byte);
        let mark_end = self.buffer.byte_to_utf16(start_byte + new_text.len());
        self.marked_range = Some(mark_start..mark_end);
        self.after_buffer_edit(cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for EditorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible_count = self.cached_visible_lines.len().max(1);
        let theme = self.theme.clone();
        let line_height = self.config.line_height;
        let font_size = self.config.font_size;
        let char_width = (font_size * 0.60).max(6.0);
        let gutter_width = if self.config.show_line_numbers {
            64.0
        } else {
            0.0
        };
        let font_family: SharedString = self.config.font_family.clone().into();
        let editor_focus = self.focus_handle.clone();

        let active_cursor = self.buffer.primary_cursor_pos();
        let enclosing_sym = self
            .enclosing_symbol(active_cursor.line)
            .map(|s| format!("{} {}", s.kind.badge(), s.name));

        let breadcrumb_base = self
            .buffer
            .path()
            .map(|p| {
                p.components()
                    .rev()
                    .take(3)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("  ›  ")
            })
            .unwrap_or_else(|| "Untitled".into());
        let breadcrumb = match enclosing_sym {
            Some(sym) => format!("{breadcrumb_base}  ›  {sym}"),
            None => breadcrumb_base,
        };

        // Cursor-anchored popup coordinates (clamped cleanly within editor viewport)
        let cursor_vis_idx = self
            .cached_visible_lines
            .iter()
            .position(|&l| l == active_cursor.line)
            .unwrap_or(0);
        let top_vis = self.top_visible_index.get();
        let rel_row = cursor_vis_idx.saturating_sub(top_vis).min(24);
        let popup_top = (28.0 + (rel_row as f32 + 1.0) * line_height).clamp(48.0, 420.0);
        let popup_left = (gutter_width + 8.0 + active_cursor.col as f32 * char_width).clamp(76.0, 520.0);
        let sig_top = (popup_top - line_height - 46.0).max(28.0);

        let selected_doc = if self.show_completions {
            self.completions
                .get(self.completion_selected)
                .and_then(completion_doc_text)
        } else {
            None
        };

        div()
            .key_context("Editor")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.editor_background)
            .text_color(theme.text)
            .font_family(font_family.clone())
            .text_size(px(font_size))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_action(cx.listener(|this, _: &SaveFile, _, cx| this.save(cx)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| {
                if this.buffer.undo() {
                    this.after_buffer_edit(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Redo, _, cx| {
                if this.buffer.redo() {
                    this.after_buffer_edit(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                let text = this.buffer.selected_text();
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }))
            .on_action(cx.listener(|this, _: &Cut, _, cx| {
                let text = this.buffer.delete_selected_text();
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    this.after_buffer_edit(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(text) = item.text() {
                        this.buffer.insert_text(&text);
                        this.after_buffer_edit(cx);
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.buffer.select_all();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &DuplicateLine, _, cx| {
                this.buffer.duplicate_line();
                this.after_buffer_edit(cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteLine, _, cx| {
                this.buffer.delete_line();
                this.after_buffer_edit(cx);
            }))
            .on_action(cx.listener(|this, _: &InsertLineBelow, _, cx| {
                this.buffer.insert_line_below(this.config.auto_indent);
                this.after_buffer_edit(cx);
            }))
            .on_action(cx.listener(|this, _: &InsertLineAbove, _, cx| {
                this.buffer.insert_line_above();
                this.after_buffer_edit(cx);
            }))
            .on_action(cx.listener(|this, _: &MoveLineUp, _, cx| {
                this.buffer.move_line_up();
                this.after_buffer_edit(cx);
            }))
            .on_action(cx.listener(|this, _: &MoveLineDown, _, cx| {
                this.buffer.move_line_down();
                this.after_buffer_edit(cx);
            }))
            .on_action(cx.listener(|this, _: &AddCursorAbove, _, cx| {
                this.buffer.add_cursor_above();
                this.after_cursor_move(cx);
            }))
            .on_action(cx.listener(|this, _: &AddCursorBelow, _, cx| {
                this.buffer.add_cursor_below();
                this.after_cursor_move(cx);
            }))
            .on_action(cx.listener(|this, _: &SelectNextOccurrence, _, cx| {
                this.buffer.select_next_occurrence();
                this.after_cursor_move(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleComment, _, cx| {
                this.buffer.toggle_line_comment();
                this.after_buffer_edit(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFindBar, _, cx| {
                this.find.open = !this.find.open;
                this.find_focus_replace = false;
                if this.find.open {
                    this.find_anim_gen = this.find_anim_gen.wrapping_add(1);
                    let sel = this.buffer.selected_text();
                    if !sel.is_empty() && !sel.contains('\n') {
                        this.find.query = sel;
                    }
                    this.find.recompute(&this.buffer);
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FindNext, _, cx| {
                this.find.find_next(&mut this.buffer);
                this.scroll_cursor_into_view();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FindPrev, _, cx| {
                this.find.find_prev(&mut this.buffer);
                this.scroll_cursor_into_view();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleFoldAtCursor, _, cx| {
                let line = this.buffer.primary_cursor_pos().line;
                if this.folds.toggle_fold(line) {
                    this.cached_visible_lines = this.folds.visible_lines(this.buffer.len_lines());
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &FoldAll, _, cx| {
                this.folds.fold_all();
                this.cached_visible_lines = this.folds.visible_lines(this.buffer.len_lines());
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &UnfoldAll, _, cx| {
                this.folds.unfold_all();
                this.cached_visible_lines = this.folds.visible_lines(this.buffer.len_lines());
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &TriggerCompletion, _, cx| {
                this.rebuild_filtered_completions(true);
                this.overlay_anim_gen = this.overlay_anim_gen.wrapping_add(1);
                if let Some(path) = this.buffer.path() {
                    let (line, col) =
                        this.buffer.byte_to_lsp_pos(this.buffer.primary_selection().head);
                    cx.emit(EditorEvent::RequestCompletion {
                        path: path.to_path_buf(),
                        language: this.buffer.language(),
                        line,
                        col,
                    });
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &TriggerSignatureHelp, _, cx| {
                if let Some(path) = this.buffer.path() {
                    let (line, col) =
                        this.buffer.byte_to_lsp_pos(this.buffer.primary_selection().head);
                    cx.emit(EditorEvent::RequestSignatureHelp {
                        path: path.to_path_buf(),
                        language: this.buffer.language(),
                        line,
                        col,
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &ShowHover, _, cx| {
                if let Some(path) = this.buffer.path() {
                    let (line, col) =
                        this.buffer.byte_to_lsp_pos(this.buffer.primary_selection().head);
                    cx.emit(EditorEvent::RequestHover {
                        path: path.to_path_buf(),
                        language: this.buffer.language(),
                        line,
                        col,
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &GotoDefinition, _, cx| {
                if let Some(path) = this.buffer.path() {
                    let (line, col) =
                        this.buffer.byte_to_lsp_pos(this.buffer.primary_selection().head);
                    cx.emit(EditorEvent::RequestGotoDefinition {
                        path: path.to_path_buf(),
                        language: this.buffer.language(),
                        line,
                        col,
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &FindReferences, _, cx| {
                if let Some(path) = this.buffer.path() {
                    let (line, col) =
                        this.buffer.byte_to_lsp_pos(this.buffer.primary_selection().head);
                    cx.emit(EditorEvent::RequestReferences {
                        path: path.to_path_buf(),
                        language: this.buffer.language(),
                        line,
                        col,
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &CodeAction, _, cx| {
                if let Some(path) = this.buffer.path() {
                    let (line, col) =
                        this.buffer.byte_to_lsp_pos(this.buffer.primary_selection().head);
                    cx.emit(EditorEvent::RequestCodeActions {
                        path: path.to_path_buf(),
                        language: this.buffer.language(),
                        line,
                        col,
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &FormatDocument, _, cx| {
                if let Some(path) = this.buffer.path() {
                    cx.emit(EditorEvent::RequestFormat {
                        path: path.to_path_buf(),
                        language: this.buffer.language(),
                    });
                }
            }))
            .on_action(cx.listener(|this, _: &RenameSymbol, _, cx| {
                let (ws, we) = this
                    .buffer
                    .word_bounds_at(this.buffer.primary_selection().head);
                this.rename_input = this.buffer.rope().byte_slice(ws..we).to_string();
                this.rename_mode = true;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &DismissOverlay, _, cx| {
                this.find.open = false;
                this.show_completions = false;
                this.show_code_actions = false;
                this.signature_hint = None;
                this.hover_text = None;
                this.rename_mode = false;
                cx.notify();
            }))
            // Breadcrumb header bar
            .child(
                div()
                    .h(px(24.0))
                    .w_full()
                    .px(px(12.0))
                    .bg(theme.editor_background)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child(breadcrumb)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(10.0))
                            .child(format!("{} lines", self.buffer.len_lines()))
                            .child(
                                div()
                                    .text_color(theme.accent)
                                    .child(self.buffer.language().display_name()),
                            ),
                    ),
            )
            // Optional Find & Replace bar
            .when(self.find.open, |el| {
                let match_summary = if self.find.matches.is_empty() {
                    "No results".to_string()
                } else {
                    format!(
                        "{} / {}",
                        self.find.active_index.map(|i| i + 1).unwrap_or(0),
                        self.find.matches.len()
                    )
                };
                let bar = div()
                    .w_full()
                    .px(px(12.0))
                    .py(px(6.0))
                    .bg(theme.elevated_surface)
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .text_size(px(12.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(theme.background)
                            .border_1()
                            .border_color(if !self.find_focus_replace {
                                theme.border_focused
                            } else {
                                theme.border
                            })
                            .min_w(px(180.0))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.find_focus_replace = false;
                                    cx.notify();
                                }),
                            )
                            .child(if self.find.query.is_empty() {
                                "Find…".to_string()
                            } else {
                                self.find.query.clone()
                            }),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(theme.background)
                            .border_1()
                            .border_color(if self.find_focus_replace {
                                theme.border_focused
                            } else {
                                theme.border
                            })
                            .min_w(px(160.0))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.find_focus_replace = true;
                                    cx.notify();
                                }),
                            )
                            .child(if self.find.replacement.is_empty() {
                                "Replace…".to_string()
                            } else {
                                self.find.replacement.clone()
                            }),
                    )
                    .child(div().text_color(theme.text_muted).child(match_summary))
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .bg(if self.find.options.case_sensitive {
                                theme.accent_muted
                            } else {
                                theme.surface
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.find.options.case_sensitive =
                                        !this.find.options.case_sensitive;
                                    this.find.recompute(&this.buffer);
                                    cx.notify();
                                }),
                            )
                            .child("Aa"),
                    )
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .bg(if self.find.options.use_regex {
                                theme.accent_muted
                            } else {
                                theme.surface
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.find.options.use_regex = !this.find.options.use_regex;
                                    this.find.recompute(&this.buffer);
                                    cx.notify();
                                }),
                            )
                            .child(".*"),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(theme.surface)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.find.replace_all(&mut this.buffer);
                                    this.after_buffer_edit(cx);
                                }),
                            )
                            .child("Replace All"),
                    );

                if self.animations_enabled {
                    el.child(
                        div()
                            .w_full()
                            .overflow_hidden()
                            .child(bar)
                            .with_animation(
                                ("find-bar-anim", self.find_anim_gen),
                                quick_slide_anim(),
                                |b, delta| {
                                    b.h(px(38.0 * delta))
                                        .mt(px(-8.0 * (1.0 - delta)))
                                        .opacity(delta)
                                },
                            ),
                    )
                } else {
                    el.child(bar)
                }
            })
            // Virtualized GPU-rendered code lines via GPUI `uniform_list`
            .child(
                div()
                    .relative()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, move |_, window, _| {
                        window.focus(&editor_focus);
                    })
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| {
                            this.is_dragging = false;
                        }),
                    )
                    .child({
                        let origin_cell = self.editor_origin_x.clone();
                        canvas(
                            move |bounds, _, _| {
                                origin_cell.set(bounds.origin.x.into());
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                    })
                    .child(
                        uniform_list(
                            "oxide-editor-lines",
                            visible_count,
                            cx.processor(move |this, range: Range<usize>, _window, cx| {
                                this.top_visible_index.set(range.start);
                                let active_line = this.buffer.primary_cursor_pos().line;
                                let tab_size = this.config.tab_size.max(2);
                                range
                                    .map(|vis_idx| {
                                        let line_idx = this
                                            .cached_visible_lines
                                            .get(vis_idx)
                                            .copied()
                                            .unwrap_or(vis_idx);
                                        let is_active = line_idx == active_line
                                            && this.config.highlight_active_line;
                                        let is_foldable = this.folds.is_foldable(line_idx);
                                        let is_folded = this.folds.is_folded(line_idx);
                                        let fold_hidden = if is_folded {
                                            this.folds
                                                .fold_range_at(line_idx)
                                                .map(|r| r.end_line.saturating_sub(r.start_line))
                                                .unwrap_or(0)
                                        } else {
                                            0
                                        };

                                        let mut line_text = this.buffer.line_text(line_idx);
                                        let leading_spaces = line_text
                                            .chars()
                                            .take_while(|&c| c == ' ' || c == '\t')
                                            .map(|c| if c == '\t' { tab_size } else { 1 })
                                            .sum::<usize>();
                                        let indent_guides = (leading_spaces / tab_size).min(10);
                                        let line_char_len = line_text.chars().count();
                                        // Trailing space lets end-of-line caret render cleanly
                                        line_text.push(' ');
                                        let highlights =
                                            this.build_line_highlights(line_idx, &line_text);
                                        let diag = this.diagnostic_for_line(line_idx).cloned();

                                        let gutter_dot_color =
                                            diag.as_ref().map(|d| match d.severity {
                                                DiagnosticSeverity::Error => this.theme.error,
                                                DiagnosticSeverity::Warning => this.theme.warning,
                                                DiagnosticSeverity::Information => this.theme.info,
                                                DiagnosticSeverity::Hint => this.theme.hint,
                                            });
                                        let git_bar_color = if this.config.git_gutter_diff {
                                            this.git_diffs.get(&line_idx).map(|k| match k {
                                                GitLineDiff::Added => this.theme.git_added,
                                                GitLineDiff::Modified => this.theme.git_modified,
                                                GitLineDiff::Deleted => this.theme.git_deleted,
                                            })
                                        } else {
                                            None
                                        };
                                        let inline_blame = if is_active
                                            && this.config.git_blame_inline
                                            && diag.is_none()
                                        {
                                            this.active_line_blame
                                                .as_ref()
                                                .filter(|(l, _)| *l == line_idx)
                                                .map(|(_, text)| text.clone())
                                        } else {
                                            None
                                        };

                                        div()
                                            .id(("editor-line", line_idx))
                                            .h(px(line_height))
                                            .w_full()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .bg(if is_active {
                                                this.theme.editor_active_line
                                            } else {
                                                this.theme.editor_background
                                            })
                                            // Gutter: active/git diff accent rail + diagnostic dot + line number + fold chevron
                                            .when(this.config.show_line_numbers, |row| {
                                                row.child(
                                                    div()
                                                        .w(px(gutter_width))
                                                        .h_full()
                                                        .pr(px(6.0))
                                                        .border_l_2()
                                                        .border_color(
                                                            git_bar_color.unwrap_or(if is_active {
                                                                this.theme.accent
                                                            } else {
                                                                this.theme.editor_gutter
                                                            }),
                                                        )
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .justify_end()
                                                        .gap(px(4.0))
                                                        .bg(this.theme.editor_gutter)
                                                        .text_color(if is_active {
                                                            this.theme.text
                                                        } else {
                                                            this.theme.text_subtle
                                                        })
                                                        .when_some(gutter_dot_color, |g, col| {
                                                            g.child(
                                                                div()
                                                                    .w(px(5.0))
                                                                    .h(px(5.0))
                                                                    .rounded(px(99.0))
                                                                    .bg(col),
                                                            )
                                                        })
                                                        .child(format!("{}", line_idx + 1))
                                                        .child(
                                                            div()
                                                                .w(px(14.0))
                                                                .cursor_pointer()
                                                                .text_color(this.theme.text_muted)
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            if this
                                                                                .folds
                                                                                .toggle_fold(
                                                                                    line_idx,
                                                                                )
                                                                            {
                                                                                this.cached_visible_lines =
                                                                                    this.folds
                                                                                        .visible_lines(
                                                                                            this.buffer
                                                                                                .len_lines(
                                                                                                ),
                                                                                        );
                                                                                cx.notify();
                                                                            }
                                                                        },
                                                                    ),
                                                                )
                                                                .child(if is_folded {
                                                                    "▸"
                                                                } else if is_foldable {
                                                                    "▾"
                                                                } else {
                                                                    " "
                                                                }),
                                                        ),
                                                )
                                            })
                                            // Highlighted code text with indent guides, drag selection, & Ctrl+Click Go-to-Definition
                                            .child(
                                                div()
                                                    .relative()
                                                    .pl(px(8.0))
                                                    .flex_1()
                                                    .h_full()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .overflow_hidden()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                                            window.focus(&this.focus_handle);
                                                            let click_x: f32 = ev.position.x.into();
                                                            let code_left = this.editor_origin_x.get() + gutter_width + 8.0;
                                                            let approx_col = ((click_x - code_left).max(0.0) / char_width).round() as usize;
                                                            let col = approx_col.min(line_char_len);
                                                            let pos = CursorPos { line: line_idx, col };
                                                            if ev.modifiers.control || ev.modifiers.platform {
                                                                this.buffer.set_cursor_pos(pos);
                                                                this.is_dragging = false;
                                                                if let Some(path) = this.buffer.path() {
                                                                    let (l, c) = this.buffer.byte_to_lsp_pos(
                                                                        this.buffer.primary_selection().head,
                                                                    );
                                                                    cx.emit(EditorEvent::RequestGotoDefinition {
                                                                        path: path.to_path_buf(),
                                                                        language: this.buffer.language(),
                                                                        line: l,
                                                                        col: c,
                                                                    });
                                                                }
                                                            } else if ev.click_count >= 3 {
                                                                this.buffer.select_line_at(line_idx);
                                                                this.is_dragging = false;
                                                            } else if ev.click_count == 2 {
                                                                this.buffer.select_word_at_pos(pos);
                                                                this.is_dragging = false;
                                                            } else if ev.modifiers.shift {
                                                                this.buffer.extend_selection_to_pos(pos);
                                                                this.is_dragging = true;
                                                            } else if ev.modifiers.alt {
                                                                this.buffer.add_cursor_at_pos(pos);
                                                                this.is_dragging = false;
                                                            } else {
                                                                this.buffer.set_cursor_pos(pos);
                                                                this.is_dragging = true;
                                                            }
                                                            this.show_completions = false;
                                                            this.show_code_actions = false;
                                                            this.after_cursor_move(cx);
                                                        }),
                                                    )
                                                    .on_mouse_move(cx.listener(
                                                        move |this, ev: &MouseMoveEvent, _, cx| {
                                                            if !this.is_dragging {
                                                                return;
                                                            }
                                                            if ev.pressed_button != Some(MouseButton::Left) {
                                                                this.is_dragging = false;
                                                                return;
                                                            }
                                                            let move_x: f32 = ev.position.x.into();
                                                            let code_left = this.editor_origin_x.get() + gutter_width + 8.0;
                                                            let approx_col = ((move_x - code_left).max(0.0) / char_width).round() as usize;
                                                            let col = approx_col.min(line_char_len);
                                                            this.buffer.extend_selection_to_pos(CursorPos {
                                                                line: line_idx,
                                                                col,
                                                            });
                                                            cx.notify();
                                                        },
                                                    ))
                                                    // Vertical indent guides
                                                    .children((0..indent_guides).map(|level| {
                                                        let guide_x = 8.0 + (level * tab_size) as f32 * char_width;
                                                        div()
                                                            .absolute()
                                                            .top_0()
                                                            .bottom_0()
                                                            .left(px(guide_x))
                                                            .w(px(1.0))
                                                            .bg(this.theme.border)
                                                            .opacity(0.45)
                                                    }))
                                                    .child(
                                                        StyledText::new(line_text)
                                                            .with_highlights(highlights),
                                                    )
                                                    // Collapsed fold badge
                                                    .when(is_folded, |code| {
                                                        code.child(
                                                            div()
                                                                .ml(px(6.0))
                                                                .px(px(6.0))
                                                                .rounded(px(3.0))
                                                                .bg(this.theme.elevated_surface)
                                                                .text_size(px(11.0))
                                                                .text_color(this.theme.text_muted)
                                                                .child(format!(
                                                                    "… +{fold_hidden} lines"
                                                                )),
                                                        )
                                                    })
                                                    // Inline Error Lens
                                                    .when_some(
                                                        if this.config.inline_error_lens {
                                                            diag
                                                        } else {
                                                            None
                                                        },
                                                        |code, d| {
                                                            let color = match d.severity {
                                                                DiagnosticSeverity::Error => {
                                                                    this.theme.error
                                                                }
                                                                DiagnosticSeverity::Warning => {
                                                                    this.theme.warning
                                                                }
                                                                DiagnosticSeverity::Information => {
                                                                    this.theme.info
                                                                }
                                                                DiagnosticSeverity::Hint => {
                                                                    this.theme.hint
                                                                }
                                                            };
                                                            code.child(
                                                                div()
                                                                    .ml(px(18.0))
                                                                    .text_size(px(11.5))
                                                                    .text_color(color)
                                                                    .child(format!(
                                                                        "● {}",
                                                                        d.message
                                                                    )),
                                                            )
                                                        },
                                                    )
                                                    // Inline Git Blame (GitLens-style subtle annotation on active line)
                                                    .when_some(inline_blame, |code, blame| {
                                                        code.child(
                                                            div()
                                                                .ml(px(22.0))
                                                                .text_size(px(11.0))
                                                                .text_color(this.theme.text_subtle)
                                                                .opacity(0.75)
                                                                .child(format!("⎇ {blame}")),
                                                        )
                                                    }),
                                            )
                                    })
                                    .collect()
                            }),
                        )
                        .size_full()
                        .track_scroll(self.scroll_handle.clone()),
                    )
                    // Interactive GPU Code Minimap rail along the right edge
                    .when(self.config.show_minimap, |viewport| {
                        let total_lines = self.buffer.len_lines().max(1);
                        let samples = total_lines.min(150);
                        let step = (total_lines as f32 / samples as f32).max(1.0);
                        let active_line = active_cursor.line;
                        let top_vis_line = self
                            .cached_visible_lines
                            .get(top_vis)
                            .copied()
                            .unwrap_or(0);
                        let vis_span = 36usize;

                        let diag_map: HashMap<usize, DiagnosticSeverity> = self
                            .diagnostics
                            .iter()
                            .map(|d| (d.line as usize, d.severity))
                            .collect();

                        viewport.child(
                            div()
                                .id("oxide-minimap")
                                .absolute()
                                .top_0()
                                .right_0()
                                .bottom_0()
                                .w(px(68.0))
                                .py(px(4.0))
                                .px(px(5.0))
                                .bg(theme.editor_gutter)
                                .border_l_1()
                                .border_color(theme.border)
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .overflow_hidden()
                                .children((0..samples).map(|slot| {
                                    let line_idx =
                                        ((slot as f32 * step) as usize).min(total_lines - 1);
                                    let text = self.buffer.line_text(line_idx);
                                    let trimmed = text.trim_start();
                                    let indent = text.len().saturating_sub(trimmed.len());
                                    let ml = ((indent as f32 * 0.85).min(24.0)).max(0.0);
                                    let bar_w = if trimmed.is_empty() {
                                        0.0
                                    } else {
                                        (trimmed.len() as f32 * 0.65).clamp(4.0, 54.0 - ml)
                                    };
                                    let is_cursor_band =
                                        line_idx.abs_diff(active_line) <= (step.ceil() as usize);
                                    let in_viewport = line_idx >= top_vis_line
                                        && line_idx <= top_vis_line + vis_span;
                                    let bar_color = if is_cursor_band {
                                        theme.accent
                                    } else if let Some(sev) = diag_map.get(&line_idx) {
                                        match sev {
                                            DiagnosticSeverity::Error => theme.error,
                                            DiagnosticSeverity::Warning => theme.warning,
                                            _ => theme.info,
                                        }
                                    } else if let Some(gdiff) = self.git_diffs.get(&line_idx) {
                                        match gdiff {
                                            GitLineDiff::Added => theme.git_added,
                                            GitLineDiff::Modified => theme.git_modified,
                                            GitLineDiff::Deleted => theme.git_deleted,
                                        }
                                    } else {
                                        theme.text_subtle
                                    };

                                    div()
                                        .id(("mm-row", slot))
                                        .w_full()
                                        .h(px(3.0))
                                        .cursor_pointer()
                                        .bg(if in_viewport {
                                            theme.hover_bg
                                        } else {
                                            theme.editor_gutter
                                        })
                                        .flex()
                                        .items_center()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                window.focus(&this.focus_handle);
                                                this.goto_position(line_idx, 0, cx);
                                            }),
                                        )
                                        .child(
                                            div()
                                                .ml(px(ml))
                                                .w(px(bar_w))
                                                .h(px(2.0))
                                                .rounded(px(1.0))
                                                .bg(bar_color)
                                                .opacity(if is_cursor_band { 1.0 } else { 0.65 }),
                                        )
                                })),
                        )
                    }),
            )
            // Floating LSP Signature Help parameter hint pill (cursor-anchored)
            .when_some(self.signature_hint.clone(), |el, sig| {
                let card = div()
                    .absolute()
                    .top(px(sig_top))
                    .left(px(popup_left))
                    .max_w(px(560.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(theme.elevated_surface)
                    .border_1()
                    .border_color(theme.accent)
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.accent)
                            .child(sig.label),
                    )
                    .when_some(sig.documentation, |c, doc| {
                        c.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_muted)
                                .child(doc.lines().take(3).collect::<Vec<_>>().join("\n")),
                        )
                    });
                el.child(card)
            })
            // Floating LSP Code Actions / Quick Fix menu (Ctrl+.)
            .when(self.show_code_actions, |el| {
                let card = div()
                    .absolute()
                    .top(px(popup_top))
                    .left(px(popup_left))
                    .w(px(360.0))
                    .max_h(px(220.0))
                    .overflow_hidden()
                    .rounded(px(8.0))
                    .bg(theme.elevated_surface)
                    .border_1()
                    .border_color(theme.warning)
                    .p(px(5.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.warning)
                            .child("✦ QUICK FIXES & CODE ACTIONS"),
                    )
                    .children(self.code_actions.iter().take(8).enumerate().map(|(idx, act)| {
                        let selected = idx == self.code_action_selected;
                        div()
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .bg(if selected {
                                theme.accent_muted
                            } else {
                                theme.elevated_surface
                            })
                            .text_size(px(12.0))
                            .text_color(theme.text)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.code_action_selected = idx;
                                    this.apply_selected_code_action(cx);
                                }),
                            )
                            .child(act.title.clone())
                    }));
                el.child(card)
            })
            // Floating LSP Hover card
            .when_some(self.hover_text.clone(), |el, hover| {
                let card = div()
                    .absolute()
                    .top(px(36.0))
                    .right(px(20.0))
                    .max_w(px(460.0))
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(theme.elevated_surface)
                    .border_1()
                    .border_color(theme.border_focused)
                    .text_size(px(12.0))
                    .text_color(theme.text)
                    .child(hover);
                if self.animations_enabled {
                    el.child(card.with_animation(
                        ("hover-card-anim", self.overlay_anim_gen),
                        modal_spring_anim(),
                        |c, delta| {
                            let s = spring_overshoot(delta);
                            c.mt(px(-14.0 * (1.0 - s)))
                                .opacity(delta.clamp(0.0, 1.0))
                        },
                    ))
                } else {
                    el.child(card)
                }
            })
            // Rich LSP IntelliSense Completion popup + Documentation preview pane (cursor-anchored)
            .when(self.show_completions, |el| {
                let animate = self.animations_enabled;
                let ov_gen = self.overlay_anim_gen;
                let popup = div()
                    .absolute()
                    .top(px(popup_top))
                    .left(px(popup_left))
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w(px(360.0))
                            .max_h(px(260.0))
                            .overflow_hidden()
                            .rounded(px(8.0))
                            .bg(theme.elevated_surface)
                            .border_1()
                            .border_color(theme.border_focused)
                            .flex()
                            .flex_col()
                            .p(px(4.0))
                            .children(
                                self.completions
                                    .iter()
                                    .take(10)
                                    .enumerate()
                                    .map(|(idx, item)| {
                                        let selected = idx == self.completion_selected;
                                        let detail = item.detail.clone().unwrap_or_default();
                                        let (kind_icon, kind_color) =
                                            self.completion_kind_badge(item.kind);
                                        let row = div()
                                            .px(px(8.0))
                                            .py(px(4.0))
                                            .rounded(px(4.0))
                                            .bg(if selected {
                                                theme.accent_muted
                                            } else {
                                                theme.elevated_surface
                                            })
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .text_size(px(12.0))
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.completion_selected = idx;
                                                    this.accept_completion(cx);
                                                }),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .w(px(16.0))
                                                            .text_size(px(11.0))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(kind_color)
                                                            .child(kind_icon),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_color(theme.text)
                                                            .child(item.label.clone()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .text_color(theme.text_muted)
                                                    .overflow_hidden()
                                                    .child(detail),
                                            );
                                        if animate {
                                            row.with_animation(
                                                (
                                                    "comp-row",
                                                    ov_gen.wrapping_mul(17).wrapping_add(idx),
                                                ),
                                                Animation::new(Duration::from_millis(240)),
                                                move |r, delta| {
                                                    let p = stagger_progress(delta, idx, 0.045);
                                                    r.ml(px(-10.0 * (1.0 - p))).opacity(p)
                                                },
                                            )
                                            .into_any_element()
                                        } else {
                                            row.into_any_element()
                                        }
                                    }),
                            ),
                    )
                    .when_some(selected_doc, |wrapper, doc| {
                        wrapper.child(
                            div()
                                .w(px(280.0))
                                .max_h(px(220.0))
                                .p(px(10.0))
                                .rounded(px(8.0))
                                .bg(theme.elevated_surface)
                                .border_1()
                                .border_color(theme.border)
                                .overflow_hidden()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child(doc.lines().take(10).collect::<Vec<_>>().join("\n")),
                        )
                    });
                if animate {
                    el.child(popup.with_animation(
                        ("completion-popup-anim", ov_gen),
                        modal_spring_anim(),
                        |p, delta| {
                            let s = spring_overshoot(delta);
                            p.mt(px(-14.0 * (1.0 - s)))
                                .opacity(delta.clamp(0.0, 1.0))
                        },
                    ))
                } else {
                    el.child(popup)
                }
            })
            // Floating Rename Symbol input
            .when(self.rename_mode, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(40.0))
                        .left(px(90.0))
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(theme.elevated_surface)
                        .border_1()
                        .border_color(theme.border_focused)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(12.0))
                        .child(div().text_color(theme.text_muted).child("Rename to:"))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(theme.background)
                                .min_w(px(180.0))
                                .child(self.rename_input.clone()),
                        ),
                )
            })
    }
}
