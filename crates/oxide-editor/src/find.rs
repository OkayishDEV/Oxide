use crate::buffer::{Selection, TextBuffer};
use regex::{Regex, RegexBuilder};
use std::ops::Range;

#[derive(Debug, Clone, Default)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub use_regex: bool,
    pub whole_word: bool,
}

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub range: Range<usize>,
    pub line: usize,
}

/// Find & Replace controller for an active editor buffer.
#[derive(Debug, Clone, Default)]
pub struct FindReplaceState {
    pub open: bool,
    pub query: String,
    pub replacement: String,
    pub options: FindOptions,
    pub matches: Vec<SearchMatch>,
    pub active_index: Option<usize>,
    pub error: Option<String>,
}

impl FindReplaceState {
    pub fn recompute(&mut self, buffer: &TextBuffer) {
        self.matches.clear();
        self.error = None;
        if self.query.is_empty() {
            self.active_index = None;
            return;
        }

        let pattern = if self.options.use_regex {
            self.query.clone()
        } else {
            regex::escape(&self.query)
        };
        let pattern = if self.options.whole_word {
            format!(r"\b(?:{pattern})\b")
        } else {
            pattern
        };

        let re: Regex = match RegexBuilder::new(&pattern)
            .case_insensitive(!self.options.case_sensitive)
            .build()
        {
            Ok(r) => r,
            Err(err) => {
                self.error = Some(err.to_string());
                self.active_index = None;
                return;
            }
        };

        let text = buffer.text();
        for m in re.find_iter(&text) {
            let line = buffer.byte_to_pos(m.start()).line;
            self.matches.push(SearchMatch {
                range: m.start()..m.end(),
                line,
            });
        }

        if self.matches.is_empty() {
            self.active_index = None;
        } else if self.active_index.map(|i| i >= self.matches.len()).unwrap_or(true) {
            self.active_index = Some(0);
        }
    }

    pub fn find_next(&mut self, buffer: &mut TextBuffer) -> Option<SearchMatch> {
        if self.matches.is_empty() {
            return None;
        }
        let cursor = buffer.primary_selection().end();
        let next_idx = self
            .matches
            .iter()
            .position(|m| m.range.start >= cursor)
            .unwrap_or(0);
        self.active_index = Some(next_idx);
        let m = self.matches[next_idx].clone();
        buffer.set_selection(Selection {
            anchor: m.range.start,
            head: m.range.end,
        });
        Some(m)
    }

    pub fn find_prev(&mut self, buffer: &mut TextBuffer) -> Option<SearchMatch> {
        if self.matches.is_empty() {
            return None;
        }
        let cursor = buffer.primary_selection().start();
        let prev_idx = self
            .matches
            .iter()
            .rposition(|m| m.range.end <= cursor)
            .unwrap_or(self.matches.len() - 1);
        self.active_index = Some(prev_idx);
        let m = self.matches[prev_idx].clone();
        buffer.set_selection(Selection {
            anchor: m.range.start,
            head: m.range.end,
        });
        Some(m)
    }

    pub fn replace_current(&mut self, buffer: &mut TextBuffer) -> bool {
        let Some(idx) = self.active_index else {
            return false;
        };
        let Some(m) = self.matches.get(idx).cloned() else {
            return false;
        };
        buffer.replace_range(m.range, &self.replacement);
        self.recompute(buffer);
        self.find_next(buffer);
        true
    }

    pub fn replace_all(&mut self, buffer: &mut TextBuffer) -> usize {
        if self.matches.is_empty() {
            return 0;
        }
        let count = self.matches.len();
        let mut text = buffer.text();
        for m in self.matches.iter().rev() {
            text.replace_range(m.range.clone(), &self.replacement);
        }
        buffer.replace_all(&text);
        self.recompute(buffer);
        count
    }
}
