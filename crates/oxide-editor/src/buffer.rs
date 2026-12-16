use anyhow::Result;
use oxide_core::{LanguageId, SnippetRegistry};
use ropey::Rope;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// 0-based line and character-column cursor coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct CursorPos {
    pub line: usize,
    pub col: usize,
}

/// Byte-offset selection (`anchor` = selection start, `head` = active caret).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(offset: usize) -> Self {
        Self {
            anchor: offset,
            head: offset,
        }
    }

    pub fn range(&self) -> Range<usize> {
        if self.anchor <= self.head {
            self.anchor..self.head
        } else {
            self.head..self.anchor
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }
}

#[derive(Debug, Clone)]
struct EditSnapshot {
    text: Rope,
    selections: Vec<Selection>,
}

/// High-performance rope-backed text buffer with multi-cursor, selections, and undo/redo.
pub struct TextBuffer {
    rope: Rope,
    path: Option<PathBuf>,
    language: LanguageId,
    selections: Vec<Selection>,
    undo_stack: Vec<EditSnapshot>,
    redo_stack: Vec<EditSnapshot>,
    dirty: bool,
    version: i32,
    tab_size: usize,
    insert_spaces: bool,
}

impl Default for TextBuffer {
    fn default() -> Self {
        Self::new_empty(LanguageId::PlainText)
    }
}

impl TextBuffer {
    pub fn new_empty(language: LanguageId) -> Self {
        Self {
            rope: Rope::new(),
            path: None,
            language,
            selections: vec![Selection::caret(0)],
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty: false,
            version: 1,
            tab_size: language.default_tab_size(),
            insert_spaces: true,
        }
    }

    pub fn from_text(text: &str, language: LanguageId, path: Option<PathBuf>) -> Self {
        Self {
            rope: Rope::from_str(text),
            path,
            language,
            selections: vec![Selection::caret(0)],
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty: false,
            version: 1,
            tab_size: language.default_tab_size(),
            insert_spaces: true,
        }
    }

    pub fn from_file(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let language = LanguageId::from_path(path);
        Ok(Self::from_text(&content, language, Some(path.to_path_buf())))
    }

    pub fn save(&mut self) -> Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Buffer has no associated file path"))?;
        std::fs::write(path, self.text())?;
        self.dirty = false;
        Ok(())
    }

    pub fn save_as(&mut self, path: PathBuf) -> Result<()> {
        self.language = LanguageId::from_path(&path);
        self.path = Some(path);
        self.save()
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| "Untitled".into())
    }

    pub fn language(&self) -> LanguageId {
        self.language
    }

    pub fn set_language(&mut self, language: LanguageId) {
        self.language = language;
    }

    pub fn set_tab_size(&mut self, tab_size: usize) {
        self.tab_size = tab_size.max(1);
    }

    pub fn tab_size(&self) -> usize {
        self.tab_size
    }

    /// Reload file text from disk while clamping cursor positions safely.
    pub fn reload_from_disk(&mut self) -> Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Buffer has no file path"))?;
        let content = std::fs::read_to_string(path)?;
        self.rope = Rope::from_str(&content);
        let max = self.len_bytes();
        self.selections = vec![Selection::caret(
            self.clamp_char_boundary(self.primary_selection().head.min(max)),
        )];
        self.dirty = false;
        self.version += 1;
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn version(&self) -> i32 {
        self.version
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn len_lines(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn line_text(&self, line_idx: usize) -> String {
        if line_idx >= self.rope.len_lines() {
            return String::new();
        }
        let line = self.rope.line(line_idx).to_string();
        line.trim_end_matches(&['\r', '\n'][..]).to_string()
    }

    pub fn line_byte_range(&self, line_idx: usize) -> Range<usize> {
        if line_idx >= self.rope.len_lines() {
            let end = self.rope.len_bytes();
            return end..end;
        }
        let start = self.rope.line_to_byte(line_idx);
        let raw_line = self.rope.line(line_idx);
        let mut len = raw_line.len_bytes();
        let s = raw_line.to_string();
        if s.ends_with("\r\n") {
            len = len.saturating_sub(2);
        } else if s.ends_with('\n') || s.ends_with('\r') {
            len = len.saturating_sub(1);
        }
        start..(start + len)
    }

    pub fn selections(&self) -> &[Selection] {
        &self.selections
    }

    pub fn primary_selection(&self) -> Selection {
        self.selections
            .first()
            .copied()
            .unwrap_or_else(|| Selection::caret(0))
    }

    pub fn primary_cursor_pos(&self) -> CursorPos {
        self.byte_to_pos(self.primary_selection().head)
    }

    pub fn set_cursor_pos(&mut self, pos: CursorPos) {
        let offset = self.pos_to_byte(pos);
        self.selections = vec![Selection::caret(offset)];
    }

    pub fn extend_selection_to_pos(&mut self, pos: CursorPos) {
        let target = self.pos_to_byte(pos);
        let anchor = self.primary_selection().anchor;
        self.selections = vec![Selection {
            anchor,
            head: target,
        }];
    }

    pub fn add_cursor_at_pos(&mut self, pos: CursorPos) {
        let offset = self.pos_to_byte(pos);
        self.selections.push(Selection::caret(offset));
        self.normalize_selections();
    }

    pub fn select_word_at_pos(&mut self, pos: CursorPos) {
        let offset = self.pos_to_byte(pos);
        let (ws, we) = self.word_bounds_at(offset);
        self.selections = vec![Selection {
            anchor: ws,
            head: we,
        }];
    }

    pub fn select_line_at(&mut self, line: usize) {
        let range = self.line_byte_range(line);
        self.selections = vec![Selection {
            anchor: range.start,
            head: range.end,
        }];
    }

    /// Return the identifier prefix immediately before the primary cursor (for IntelliSense filtering).
    pub fn current_word_prefix(&self) -> String {
        let head = self.primary_selection().head;
        let pos = self.byte_to_pos(head);
        let line_range = self.line_byte_range(pos.line);
        let before = self
            .rope
            .byte_slice(line_range.start..head.min(self.len_bytes()))
            .to_string();
        let word_start = before
            .rfind(|c: char| !c.is_alphanumeric() && c != '_')
            .map(|i| i + before[i..].chars().next().map(char::len_utf8).unwrap_or(1))
            .unwrap_or(0);
        before[word_start..].to_string()
    }

    /// Collect unique identifiers in the current buffer for instant local fallback IntelliSense.
    pub fn buffer_identifiers(&self, max_items: usize) -> Vec<String> {
        let text = self.text();
        let mut seen = std::collections::BTreeSet::new();
        let mut cur = String::new();
        for ch in text.chars() {
            if ch.is_alphanumeric() || ch == '_' {
                cur.push(ch);
            } else {
                if cur.len() >= 2 && !cur.chars().next().unwrap().is_ascii_digit() {
                    seen.insert(std::mem::take(&mut cur));
                    if seen.len() >= max_items {
                        break;
                    }
                } else {
                    cur.clear();
                }
            }
        }
        if cur.len() >= 2 && !cur.chars().next().unwrap().is_ascii_digit() {
            seen.insert(cur);
        }
        seen.into_iter().collect()
    }

    /// Find matching bracket pair `((open_byte), (close_byte))` adjacent to the primary cursor.
    pub fn matching_brackets(&self) -> Option<(usize, usize)> {
        let text = self.text();
        if text.is_empty() {
            return None;
        }
        let head = self.primary_selection().head.min(text.len());
        let bytes = text.as_bytes();

        let probe = |idx: usize| -> Option<(usize, u8)> {
            let b = *bytes.get(idx)?;
            if matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}') {
                Some((idx, b))
            } else {
                None
            }
        };

        let (pos, ch) = probe(head).or_else(|| head.checked_sub(1).and_then(probe))?;
        let (target, forward) = match ch {
            b'(' => (b')', true),
            b'[' => (b']', true),
            b'{' => (b'}', true),
            b')' => (b'(', false),
            b']' => (b'[', false),
            b'}' => (b'{', false),
            _ => return None,
        };

        let mut depth = 0i32;
        if forward {
            for (i, &b) in bytes.iter().enumerate().skip(pos) {
                if b == ch {
                    depth += 1;
                } else if b == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some((pos, i));
                    }
                }
            }
        } else {
            for i in (0..=pos).rev() {
                let b = bytes[i];
                if b == ch {
                    depth += 1;
                } else if b == target {
                    depth -= 1;
                    if depth == 0 {
                        return Some((i, pos));
                    }
                }
            }
        }
        None
    }

    pub fn set_selection(&mut self, sel: Selection) {
        let max = self.len_bytes();
        self.selections = vec![Selection {
            anchor: self.clamp_char_boundary(sel.anchor.min(max)),
            head: self.clamp_char_boundary(sel.head.min(max)),
        }];
    }

    pub fn byte_to_pos(&self, byte_offset: usize) -> CursorPos {
        let clamped = self.clamp_char_boundary(byte_offset.min(self.len_bytes()));
        let line = self.rope.byte_to_line(clamped);
        let line_start_char = self.rope.line_to_char(line);
        let char_idx = self.rope.byte_to_char(clamped);
        CursorPos {
            line,
            col: char_idx.saturating_sub(line_start_char),
        }
    }

    pub fn pos_to_byte(&self, pos: CursorPos) -> usize {
        if self.rope.len_bytes() == 0 {
            return 0;
        }
        let line = pos.line.min(self.rope.len_lines().saturating_sub(1));
        let line_text = self.line_text(line);
        let col_chars = pos.col.min(line_text.chars().count());
        let char_idx = self.rope.line_to_char(line) + col_chars;
        self.rope.char_to_byte(char_idx.min(self.rope.len_chars()))
    }

    /// Convert a byte offset into a UTF-16 code unit offset (for GPUI IME & LSP).
    pub fn byte_to_utf16(&self, byte_offset: usize) -> usize {
        let clamped = self.clamp_char_boundary(byte_offset.min(self.len_bytes()));
        let char_idx = self.rope.byte_to_char(clamped);
        self.rope.char_to_utf16_cu(char_idx)
    }

    /// Convert a UTF-16 code unit offset back to a byte offset.
    pub fn utf16_to_byte(&self, utf16_offset: usize) -> usize {
        let clamped = utf16_offset.min(self.rope.len_utf16_cu());
        let char_idx = self.rope.utf16_cu_to_char(clamped);
        self.rope.char_to_byte(char_idx)
    }

    /// Convert an LSP (line, UTF-16 character) position to a byte offset.
    pub fn lsp_pos_to_byte(&self, line: u32, utf16_col: u32) -> usize {
        let line_idx = (line as usize).min(self.rope.len_lines().saturating_sub(1));
        let line_start_utf16 = self.rope.char_to_utf16_cu(self.rope.line_to_char(line_idx));
        let line_end_byte = self.line_byte_range(line_idx).end;
        let line_end_utf16 = self.byte_to_utf16(line_end_byte);
        let target_utf16 = (line_start_utf16 + utf16_col as usize).min(line_end_utf16);
        self.utf16_to_byte(target_utf16)
    }

    /// Convert a byte offset to LSP (line, UTF-16 character).
    pub fn byte_to_lsp_pos(&self, byte_offset: usize) -> (u32, u32) {
        let clamped = self.clamp_char_boundary(byte_offset.min(self.len_bytes()));
        let line = self.rope.byte_to_line(clamped);
        let line_start_utf16 = self.rope.char_to_utf16_cu(self.rope.line_to_char(line));
        let offset_utf16 = self.byte_to_utf16(clamped);
        (line as u32, offset_utf16.saturating_sub(line_start_utf16) as u32)
    }

    fn clamp_char_boundary(&self, byte_offset: usize) -> usize {
        let max = self.rope.len_bytes();
        if byte_offset >= max {
            return max;
        }
        let char_idx = self.rope.byte_to_char(byte_offset);
        self.rope.char_to_byte(char_idx)
    }

    fn push_undo(&mut self) {
        self.undo_stack.push(EditSnapshot {
            text: self.rope.clone(),
            selections: self.selections.clone(),
        });
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn mark_modified(&mut self) {
        self.dirty = true;
        self.version += 1;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(EditSnapshot {
            text: self.rope.clone(),
            selections: self.selections.clone(),
        });
        self.rope = prev.text;
        self.selections = prev.selections;
        self.mark_modified();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(EditSnapshot {
            text: self.rope.clone(),
            selections: self.selections.clone(),
        });
        self.rope = next.text;
        self.selections = next.selections;
        self.mark_modified();
        true
    }

    /// Sort and merge overlapping selections (multi-cursor invariant).
    fn normalize_selections(&mut self) {
        if self.selections.is_empty() {
            self.selections.push(Selection::caret(0));
            return;
        }
        self.selections.sort_by_key(|s| (s.start(), s.end()));
        let mut merged: Vec<Selection> = Vec::with_capacity(self.selections.len());
        for sel in self.selections.drain(..) {
            if let Some(last) = merged.last_mut() {
                if sel.start() <= last.end() && (!sel.is_empty() || !last.is_empty() || sel.start() == last.start()) {
                    let start = last.start().min(sel.start());
                    let end = last.end().max(sel.end());
                    *last = if last.head >= last.anchor {
                        Selection { anchor: start, head: end }
                    } else {
                        Selection { anchor: end, head: start }
                    };
                    continue;
                }
            }
            merged.push(sel);
        }
        self.selections = merged;
    }

    /// Insert text simultaneously at every cursor (replacing any active selections).
    pub fn insert_text(&mut self, text: &str) {
        self.push_undo();
        self.normalize_selections();

        // Apply edits from back to front so earlier byte offsets stay valid.
        let mut updated = Vec::with_capacity(self.selections.len());
        let mut deltas: Vec<(usize, isize)> = Vec::new();

        for sel in self.selections.iter().rev() {
            let start = sel.start();
            let end = sel.end();
            let start_char = self.rope.byte_to_char(start);
            let end_char = self.rope.byte_to_char(end);
            if end_char > start_char {
                self.rope.remove(start_char..end_char);
            }
            self.rope.insert(start_char, text);
            let delta = text.len() as isize - (end - start) as isize;
            deltas.push((start, delta));
            updated.push(Selection::caret(start + text.len()));
        }

        updated.reverse();
        // Shift later cursors by cumulative deltas of earlier edits.
        deltas.reverse();
        let mut cumulative: isize = 0;
        for (idx, sel) in updated.iter_mut().enumerate() {
            if idx > 0 {
                let shifted = (sel.head as isize + cumulative).max(0) as usize;
                *sel = Selection::caret(shifted.min(self.len_bytes()));
            }
            cumulative += deltas[idx].1;
        }

        self.selections = updated;
        self.normalize_selections();
        self.mark_modified();
    }

    /// Replace a specific byte range directly (used by IME, LSP formatting, and find/replace).
    pub fn replace_range(&mut self, range: Range<usize>, text: &str) {
        self.push_undo();
        let start = self.clamp_char_boundary(range.start.min(self.len_bytes()));
        let end = self.clamp_char_boundary(range.end.min(self.len_bytes())).max(start);
        let start_char = self.rope.byte_to_char(start);
        let end_char = self.rope.byte_to_char(end);
        if end_char > start_char {
            self.rope.remove(start_char..end_char);
        }
        self.rope.insert(start_char, text);
        self.selections = vec![Selection::caret(start + text.len())];
        self.mark_modified();
    }

    /// Replace entire buffer content cleanly (e.g. LSP document formatting).
    pub fn replace_all(&mut self, new_text: &str) {
        self.push_undo();
        self.rope = Rope::from_str(new_text);
        let clamped = self.primary_selection().head.min(self.len_bytes());
        self.selections = vec![Selection::caret(self.clamp_char_boundary(clamped))];
        self.mark_modified();
    }

    pub fn insert_newline(&mut self, auto_indent: bool) {
        if !auto_indent || self.selections.len() > 1 {
            self.insert_text("\n");
            return;
        }
        let pos = self.primary_cursor_pos();
        let line = self.line_text(pos.line);
        let indent: String = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let trimmed = line.trim_end();
        let extra = if trimmed.ends_with('{') || trimmed.ends_with(':') || trimmed.ends_with('(') {
            if self.insert_spaces {
                " ".repeat(self.tab_size)
            } else {
                "\t".to_string()
            }
        } else {
            String::new()
        };
        self.insert_text(&format!("\n{indent}{extra}"));
    }

    /// Insert indentation or expand a matching snippet prefix at the primary cursor.
    pub fn insert_tab_or_snippet(&mut self, snippets: &SnippetRegistry) -> bool {
        if self.selections.len() == 1 && self.primary_selection().is_empty() {
            if self.try_expand_snippet(snippets) {
                return true;
            }
        }
        if self.insert_spaces {
            let spaces = " ".repeat(self.tab_size);
            self.insert_text(&spaces);
        } else {
            self.insert_text("\t");
        }
        false
    }

    pub fn try_expand_snippet(&mut self, snippets: &SnippetRegistry) -> bool {
        let head = self.primary_selection().head;
        let pos = self.byte_to_pos(head);
        let line_range = self.line_byte_range(pos.line);
        let before = self
            .rope
            .byte_slice(line_range.start..head)
            .to_string();
        let word_start_rel = before
            .rfind(|c: char| !c.is_alphanumeric() && c != '_')
            .map(|i| i + 1)
            .unwrap_or(0);
        let prefix = &before[word_start_rel..];
        if prefix.is_empty() {
            return false;
        }
        let Some(snippet) = snippets.find_exact(self.language, prefix) else {
            return false;
        };
        let indent: String = before
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let expanded = snippet.expand(&indent);
        let replace_start = line_range.start + word_start_rel;
        self.replace_range(replace_start..head, &expanded.text);
        self.selections = vec![Selection::caret(replace_start + expanded.cursor_offset)];
        true
    }

    /// Insert text with smart auto-closing pairs `( )`, `[ ]`, `{ }`, `" "`, `' '`.
    pub fn insert_typed_text(&mut self, text: &str) {
        if text.len() == 1 && self.selections.len() == 1 && self.primary_selection().is_empty() {
            let ch = text.chars().next().unwrap();
            let head = self.primary_selection().head;
            let next_char = if head < self.len_bytes() {
                self.rope
                    .byte_slice(head..self.len_bytes())
                    .chars()
                    .next()
            } else {
                None
            };

            // Skip over existing closing delimiter instead of doubling it
            if matches!(ch, ')' | ']' | '}' | '"' | '\'') && next_char == Some(ch) {
                self.move_right(false);
                return;
            }

            let closing = match ch {
                '(' => Some(')'),
                '[' => Some(']'),
                '{' => Some('}'),
                '"' => Some('"'),
                '\'' if self.language != LanguageId::Rust => Some('\''),
                _ => None,
            };

            if let Some(close) = closing {
                let should_pair = next_char
                    .map(|c| c.is_whitespace() || matches!(c, ')' | ']' | '}' | ',' | ';'))
                    .unwrap_or(true);
                if should_pair {
                    let pair = format!("{ch}{close}");
                    self.insert_text(&pair);
                    self.selections = vec![Selection::caret(head + ch.len_utf8())];
                    return;
                }
            }
        }
        self.insert_text(text);
    }

    pub fn backspace(&mut self) {
        // Smart pair delete: deleting between `()`, `[]`, `{}`, `""`, `''` removes both.
        if self.selections.len() == 1 && self.primary_selection().is_empty() {
            let head = self.primary_selection().head;
            if head > 0 && head < self.len_bytes() {
                let ci = self.rope.byte_to_char(head);
                let prev = self.rope.char(ci - 1);
                let next = self.rope.char(ci);
                if matches!(
                    (prev, next),
                    ('(', ')') | ('[', ']') | ('{', '}') | ('"', '"') | ('\'', '\'')
                ) {
                    let start = self.rope.char_to_byte(ci - 1);
                    let end = self.rope.char_to_byte(ci + 1);
                    self.replace_range(start..end, "");
                    return;
                }
            }
        }

        self.push_undo();
        self.normalize_selections();

        let mut new_sels = Vec::with_capacity(self.selections.len());
        let mut edits: Vec<(usize, usize)> = Vec::new();
        for sel in &self.selections {
            if !sel.is_empty() {
                edits.push((sel.start(), sel.end()));
            } else if sel.head > 0 {
                let char_idx = self.rope.byte_to_char(sel.head);
                let prev_byte = self.rope.char_to_byte(char_idx - 1);
                edits.push((prev_byte, sel.head));
            } else {
                edits.push((0, 0));
            }
        }

        let mut removed_before = 0usize;
        for (start, end) in &edits {
            new_sels.push(Selection::caret(start.saturating_sub(removed_before)));
            removed_before += end - start;
        }

        for (start, end) in edits.into_iter().rev() {
            if end > start {
                let sc = self.rope.byte_to_char(start);
                let ec = self.rope.byte_to_char(end);
                self.rope.remove(sc..ec);
            }
        }

        self.selections = new_sels;
        self.normalize_selections();
        self.mark_modified();
    }

    pub fn delete_forward(&mut self) {
        self.push_undo();
        self.normalize_selections();

        let mut edits: Vec<(usize, usize)> = Vec::new();
        for sel in &self.selections {
            if !sel.is_empty() {
                edits.push((sel.start(), sel.end()));
            } else if sel.head < self.len_bytes() {
                let char_idx = self.rope.byte_to_char(sel.head);
                let next_byte = self.rope.char_to_byte((char_idx + 1).min(self.rope.len_chars()));
                edits.push((sel.head, next_byte));
            } else {
                edits.push((sel.head, sel.head));
            }
        }

        let mut new_sels = Vec::with_capacity(edits.len());
        let mut removed_before = 0usize;
        for (start, end) in &edits {
            new_sels.push(Selection::caret(start.saturating_sub(removed_before)));
            removed_before += end - start;
        }

        for (start, end) in edits.into_iter().rev() {
            if end > start {
                let sc = self.rope.byte_to_char(start);
                let ec = self.rope.byte_to_char(end);
                self.rope.remove(sc..ec);
            }
        }

        self.selections = new_sels;
        self.normalize_selections();
        self.mark_modified();
    }

    pub fn selected_text(&self) -> String {
        self.selections
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| self.rope.byte_slice(s.range()).to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn select_all(&mut self) {
        self.selections = vec![Selection {
            anchor: 0,
            head: self.len_bytes(),
        }];
    }

    pub fn collapse_to_primary(&mut self) {
        let p = self.primary_selection();
        self.selections = vec![Selection::caret(p.head)];
    }

    /// Add a new cursor on the line directly above the topmost cursor.
    pub fn add_cursor_above(&mut self) {
        self.normalize_selections();
        let top = self.selections[0];
        let pos = self.byte_to_pos(top.head);
        if pos.line > 0 {
            let new_byte = self.pos_to_byte(CursorPos {
                line: pos.line - 1,
                col: pos.col,
            });
            self.selections.push(Selection::caret(new_byte));
            self.normalize_selections();
        }
    }

    /// Add a new cursor on the line directly below the bottommost cursor.
    pub fn add_cursor_below(&mut self) {
        self.normalize_selections();
        let bottom = *self.selections.last().unwrap();
        let pos = self.byte_to_pos(bottom.head);
        if pos.line + 1 < self.len_lines() {
            let new_byte = self.pos_to_byte(CursorPos {
                line: pos.line + 1,
                col: pos.col,
            });
            self.selections.push(Selection::caret(new_byte));
            self.normalize_selections();
        }
    }

    /// Select the word under cursor or add the next occurrence (Ctrl/Cmd+D).
    pub fn select_next_occurrence(&mut self) {
        self.normalize_selections();
        let primary = self.primary_selection();
        if primary.is_empty() {
            let (ws, we) = self.word_bounds_at(primary.head);
            if we > ws {
                self.selections[0] = Selection {
                    anchor: ws,
                    head: we,
                };
            }
            return;
        }
        let needle = self.rope.byte_slice(primary.range()).to_string();
        if needle.is_empty() {
            return;
        }
        let full = self.text();
        let search_from = self.selections.last().map(|s| s.end()).unwrap_or(0);
        if let Some(rel) = full[search_from..].find(&needle) {
            let start = search_from + rel;
            self.selections.push(Selection {
                anchor: start,
                head: start + needle.len(),
            });
            self.normalize_selections();
        } else if let Some(start) = full[..primary.start()].find(&needle) {
            self.selections.push(Selection {
                anchor: start,
                head: start + needle.len(),
            });
            self.normalize_selections();
        }
    }

    pub fn word_bounds_at(&self, byte_offset: usize) -> (usize, usize) {
        let text = self.text();
        let clamped = self.clamp_char_boundary(byte_offset.min(text.len()));
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let start = text[..clamped]
            .rfind(|c: char| !is_word(c))
            .map(|i| i + text[i..].chars().next().map(char::len_utf8).unwrap_or(1))
            .unwrap_or(0);
        let end = text[clamped..]
            .find(|c: char| !is_word(c))
            .map(|i| clamped + i)
            .unwrap_or(text.len());
        (start, end)
    }

    pub fn toggle_line_comment(&mut self) {
        let Some(token) = self.language.line_comment() else {
            return;
        };
        let pos = self.primary_cursor_pos();
        let range = self.line_byte_range(pos.line);
        let line = self.line_text(pos.line);
        let trimmed = line.trim_start();
        let leading_ws = line.len() - trimmed.len();
        let with_space = format!("{token} ");

        if let Some(rest) = trimmed.strip_prefix(&with_space) {
            let replacement = format!("{}{rest}", &line[..leading_ws]);
            self.replace_range(range, &replacement);
        } else if let Some(rest) = trimmed.strip_prefix(token) {
            let replacement = format!("{}{rest}", &line[..leading_ws]);
            self.replace_range(range, &replacement);
        } else {
            let replacement = format!("{}{token} {trimmed}", &line[..leading_ws]);
            self.replace_range(range, &replacement);
        }
    }

    pub fn move_left(&mut self, extend_selection: bool) {
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let target = if !extend_selection && !sel.is_empty() {
                sel.start()
            } else if sel.head > 0 {
                let ci = self.rope.byte_to_char(sel.head);
                self.rope.char_to_byte(ci - 1)
            } else {
                0
            };
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn move_right(&mut self, extend_selection: bool) {
        let max = self.len_bytes();
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let target = if !extend_selection && !sel.is_empty() {
                sel.end()
            } else if sel.head < max {
                let ci = self.rope.byte_to_char(sel.head);
                self.rope.char_to_byte((ci + 1).min(self.rope.len_chars()))
            } else {
                max
            };
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn move_up(&mut self, extend_selection: bool) {
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let pos = self.byte_to_pos(sel.head);
            let target = if pos.line > 0 {
                self.pos_to_byte(CursorPos {
                    line: pos.line - 1,
                    col: pos.col,
                })
            } else {
                0
            };
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn move_down(&mut self, extend_selection: bool) {
        let last_line = self.len_lines().saturating_sub(1);
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let pos = self.byte_to_pos(sel.head);
            let target = if pos.line < last_line {
                self.pos_to_byte(CursorPos {
                    line: pos.line + 1,
                    col: pos.col,
                })
            } else {
                self.len_bytes()
            };
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn move_line_start(&mut self, extend_selection: bool) {
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let pos = self.byte_to_pos(sel.head);
            let target = self.line_byte_range(pos.line).start;
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn move_line_end(&mut self, extend_selection: bool) {
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let pos = self.byte_to_pos(sel.head);
            let target = self.line_byte_range(pos.line).end;
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn move_word_left(&mut self, extend_selection: bool) {
        let text = self.text();
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let mut idx = self.clamp_char_boundary(sel.head);
            let before = &text[..idx];
            let mut rev = before.char_indices().rev().peekable();
            while let Some(&(_, c)) = rev.peek() {
                if c.is_whitespace() {
                    rev.next();
                } else {
                    break;
                }
            }
            if let Some(&(i, first)) = rev.peek() {
                let want_word = first.is_alphanumeric() || first == '_';
                idx = i;
                for (ci, c) in rev {
                    let is_word = c.is_alphanumeric() || c == '_';
                    if is_word == want_word {
                        idx = ci;
                    } else {
                        break;
                    }
                }
            } else {
                idx = 0;
            }
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { idx },
                head: idx,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn move_word_right(&mut self, extend_selection: bool) {
        let text = self.text();
        let max = text.len();
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let start = self.clamp_char_boundary(sel.head);
            let after = &text[start..];
            let mut iter = after.char_indices().peekable();
            let mut rel = 0usize;
            if let Some(&(_, first)) = iter.peek() {
                let want_word = first.is_alphanumeric() || first == '_';
                let want_ws = first.is_whitespace();
                for (ci, c) in iter {
                    let is_word = c.is_alphanumeric() || c == '_';
                    let is_ws = c.is_whitespace();
                    if (want_ws && is_ws)
                        || (!want_ws && want_word && is_word)
                        || (!want_ws && !want_word && !is_word && !is_ws)
                    {
                        rel = ci + c.len_utf8();
                    } else {
                        break;
                    }
                }
            }
            let target = (start + rel).min(max);
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn delete_word_backward(&mut self) {
        if self.selections.iter().all(|s| s.is_empty()) {
            self.move_word_left(true);
        }
        self.backspace();
    }

    pub fn page_up(&mut self, lines: usize, extend_selection: bool) {
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let pos = self.byte_to_pos(sel.head);
            let target = self.pos_to_byte(CursorPos {
                line: pos.line.saturating_sub(lines),
                col: pos.col,
            });
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn page_down(&mut self, lines: usize, extend_selection: bool) {
        let max_line = self.len_lines().saturating_sub(1);
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let pos = self.byte_to_pos(sel.head);
            let target = self.pos_to_byte(CursorPos {
                line: (pos.line + lines).min(max_line),
                col: pos.col,
            });
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    pub fn duplicate_line(&mut self) {
        let pos = self.primary_cursor_pos();
        let range = self.line_byte_range(pos.line);
        let line = self.line_text(pos.line);
        let insert_text = format!("\n{line}");
        self.replace_range(range.end..range.end, &insert_text);
        self.set_cursor_pos(CursorPos {
            line: pos.line + 1,
            col: pos.col,
        });
    }

    pub fn move_line_up(&mut self) {
        let pos = self.primary_cursor_pos();
        if pos.line == 0 {
            return;
        }
        let prev_range = self.line_byte_range(pos.line - 1);
        let cur_range = self.line_byte_range(pos.line);
        let prev_text = self.line_text(pos.line - 1);
        let cur_text = self.line_text(pos.line);
        self.replace_range(prev_range.start..cur_range.end, &format!("{cur_text}\n{prev_text}"));
        self.set_cursor_pos(CursorPos {
            line: pos.line - 1,
            col: pos.col,
        });
    }

    pub fn move_line_down(&mut self) {
        let pos = self.primary_cursor_pos();
        if pos.line + 1 >= self.len_lines() {
            return;
        }
        let cur_range = self.line_byte_range(pos.line);
        let next_range = self.line_byte_range(pos.line + 1);
        let cur_text = self.line_text(pos.line);
        let next_text = self.line_text(pos.line + 1);
        self.replace_range(cur_range.start..next_range.end, &format!("{next_text}\n{cur_text}"));
        self.set_cursor_pos(CursorPos {
            line: pos.line + 1,
            col: pos.col,
        });
    }

    pub fn delete_selected_text(&mut self) -> String {
        let text = self.selected_text();
        if !text.is_empty() {
            self.backspace();
        }
        text
    }

    /// Return the identifier under the primary caret (for same-word occurrence highlighting).
    pub fn word_under_cursor(&self) -> Option<String> {
        let primary = self.primary_selection();
        if !primary.is_empty() {
            let sel = self.rope.byte_slice(primary.range()).to_string();
            if sel.len() >= 2 && sel.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Some(sel);
            }
            return None;
        }
        let (ws, we) = self.word_bounds_at(primary.head);
        if we > ws {
            let w = self.rope.byte_slice(ws..we).to_string();
            if w.len() >= 2 && !w.chars().next().unwrap().is_ascii_digit() {
                return Some(w);
            }
        }
        None
    }

    /// Smart Home: toggles between first non-whitespace character and column 0.
    pub fn move_smart_home(&mut self, extend_selection: bool) {
        let mut next = Vec::with_capacity(self.selections.len());
        for sel in &self.selections {
            let pos = self.byte_to_pos(sel.head);
            let line = self.line_text(pos.line);
            let first_non_ws_col = line
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .count();
            let target_col = if pos.col == first_non_ws_col || first_non_ws_col == line.chars().count() {
                0
            } else {
                first_non_ws_col
            };
            let target = self.pos_to_byte(CursorPos {
                line: pos.line,
                col: target_col,
            });
            next.push(Selection {
                anchor: if extend_selection { sel.anchor } else { target },
                head: target,
            });
        }
        self.selections = next;
        self.normalize_selections();
    }

    /// Indent every line touched by the primary selection (VS Code Tab on multi-line selection).
    pub fn indent_selected_lines(&mut self) -> bool {
        let sel = self.primary_selection();
        if sel.is_empty() {
            return false;
        }
        let start_line = self.byte_to_pos(sel.start()).line;
        let end_line = self.byte_to_pos(sel.end()).line;
        if start_line == end_line {
            return false;
        }
        self.push_undo();
        let pad = if self.insert_spaces {
            " ".repeat(self.tab_size)
        } else {
            "\t".to_string()
        };
        for l in (start_line..=end_line).rev() {
            let line_start = self.line_byte_range(l).start;
            let ci = self.rope.byte_to_char(line_start);
            self.rope.insert(ci, &pad);
        }
        let new_start = self.line_byte_range(start_line).start;
        let new_end = self.line_byte_range(end_line).end;
        self.selections = vec![Selection {
            anchor: new_start,
            head: new_end,
        }];
        self.mark_modified();
        true
    }

    /// Outdent the current line or all selected lines (`Shift+Tab`).
    pub fn outdent_lines(&mut self) {
        let sel = self.primary_selection();
        let start_line = self.byte_to_pos(sel.start()).line;
        let end_line = self.byte_to_pos(sel.end()).line;
        self.push_undo();
        let mut changed = false;
        for l in (start_line..=end_line).rev() {
            let text = self.line_text(l);
            let remove_bytes = if text.starts_with('\t') {
                1
            } else {
                text.bytes().take(self.tab_size).take_while(|&b| b == b' ').count()
            };
            if remove_bytes > 0 {
                let ls = self.line_byte_range(l).start;
                let sc = self.rope.byte_to_char(ls);
                let ec = self.rope.byte_to_char(ls + remove_bytes);
                self.rope.remove(sc..ec);
                changed = true;
            }
        }
        if changed {
            if sel.is_empty() {
                let p = self.byte_to_pos(sel.head.min(self.len_bytes()));
                self.set_cursor_pos(CursorPos {
                    line: start_line,
                    col: p.col.saturating_sub(self.tab_size),
                });
            } else {
                let new_start = self.line_byte_range(start_line).start;
                let new_end = self.line_byte_range(end_line).end;
                self.selections = vec![Selection {
                    anchor: new_start,
                    head: new_end,
                }];
            }
            self.mark_modified();
        }
    }

    /// Delete the entire line at the primary cursor (`Ctrl+Shift+K`).
    pub fn delete_line(&mut self) {
        let pos = self.primary_cursor_pos();
        let line_count = self.rope.len_lines();
        if line_count == 0 {
            return;
        }
        let start = self.rope.line_to_byte(pos.line);
        let end = if pos.line + 1 < line_count {
            self.rope.line_to_byte(pos.line + 1)
        } else {
            self.len_bytes()
        };
        let del_start = if pos.line + 1 >= line_count && start > 0 {
            start - 1
        } else {
            start
        };
        self.replace_range(del_start..end, "");
        let target_line = pos.line.min(self.len_lines().saturating_sub(1));
        self.set_cursor_pos(CursorPos {
            line: target_line,
            col: 0,
        });
    }

    /// Insert a new indented line directly below the current line (`Ctrl+Enter`).
    pub fn insert_line_below(&mut self, auto_indent: bool) {
        let pos = self.primary_cursor_pos();
        let end = self.line_byte_range(pos.line).end;
        self.selections = vec![Selection::caret(end)];
        self.insert_newline(auto_indent);
    }

    /// Insert a new line directly above the current line (`Ctrl+Shift+Enter`).
    pub fn insert_line_above(&mut self) {
        let pos = self.primary_cursor_pos();
        let line = self.line_text(pos.line);
        let indent: String = line
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let start = self.line_byte_range(pos.line).start;
        self.replace_range(start..start, &format!("{indent}\n"));
        self.selections = vec![Selection::caret(start + indent.len())];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_cursor_insert_and_undo() {
        let mut buf = TextBuffer::from_text("foo\nfoo\nbar", LanguageId::PlainText, None);
        buf.select_next_occurrence(); // selects first "foo"
        buf.select_next_occurrence(); // adds second "foo"
        assert_eq!(buf.selections().len(), 2);
        buf.insert_text("baz");
        assert_eq!(buf.text(), "baz\nbaz\nbar");
        assert!(buf.undo());
        assert_eq!(buf.text(), "foo\nfoo\nbar");
    }

    #[test]
    fn snippet_expansion_rust() {
        let snippets = SnippetRegistry::default();
        let mut buf = TextBuffer::from_text("    fn", LanguageId::Rust, None);
        buf.set_cursor_pos(CursorPos { line: 0, col: 6 });
        assert!(buf.insert_tab_or_snippet(&snippets));
        assert!(buf.text().contains("fn name("));
    }

    #[test]
    fn smart_home_and_block_indent_outdent() {
        let mut buf = TextBuffer::from_text("    hello\n    world", LanguageId::Rust, None);
        buf.set_cursor_pos(CursorPos { line: 0, col: 9 });
        buf.move_smart_home(false);
        assert_eq!(buf.primary_cursor_pos().col, 4);
        buf.move_smart_home(false);
        assert_eq!(buf.primary_cursor_pos().col, 0);

        buf.select_all();
        assert!(buf.indent_selected_lines());
        assert_eq!(buf.text(), "        hello\n        world");
        buf.outdent_lines();
        assert_eq!(buf.text(), "    hello\n    world");
        buf.set_cursor_pos(CursorPos { line: 0, col: 0 });
        buf.delete_line();
        assert_eq!(buf.text(), "    world");
    }
}
