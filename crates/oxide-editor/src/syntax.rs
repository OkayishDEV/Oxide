use oxide_core::LanguageId;
use std::collections::HashMap;
use std::ops::Range;
use tree_sitter::{Language, Parser, Tree};
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

/// Canonical syntax highlight scopes mapped to `oxide_core::SyntaxTheme` colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HighlightScope {
    Keyword,
    Function,
    TypeName,
    String,
    Number,
    Comment,
    Variable,
    Property,
    Operator,
    Punctuation,
    Constant,
    Attribute,
    Tag,
    Heading,
}

const HIGHLIGHT_NAMES: &[&str] = &[
    "attribute",
    "comment",
    "constant",
    "constant.builtin",
    "constructor",
    "embedded",
    "escape",
    "function",
    "function.builtin",
    "function.macro",
    "function.method",
    "keyword",
    "label",
    "module",
    "number",
    "operator",
    "property",
    "punctuation",
    "punctuation.bracket",
    "punctuation.delimiter",
    "punctuation.special",
    "string",
    "string.special",
    "tag",
    "text.title",
    "type",
    "type.builtin",
    "variable",
    "variable.builtin",
    "variable.parameter",
];

fn scope_for_highlight_idx(idx: usize) -> HighlightScope {
    match HIGHLIGHT_NAMES.get(idx).copied().unwrap_or("") {
        "keyword" | "label" => HighlightScope::Keyword,
        "function" | "function.builtin" | "function.macro" | "function.method" => {
            HighlightScope::Function
        }
        "type" | "type.builtin" | "constructor" | "module" => HighlightScope::TypeName,
        "string" | "string.special" | "escape" => HighlightScope::String,
        "number" => HighlightScope::Number,
        "comment" => HighlightScope::Comment,
        "property" => HighlightScope::Property,
        "operator" => HighlightScope::Operator,
        "punctuation"
        | "punctuation.bracket"
        | "punctuation.delimiter"
        | "punctuation.special" => HighlightScope::Punctuation,
        "constant" | "constant.builtin" => HighlightScope::Constant,
        "attribute" => HighlightScope::Attribute,
        "tag" => HighlightScope::Tag,
        "text.title" => HighlightScope::Heading,
        _ => HighlightScope::Variable,
    }
}

/// A highlighted byte span relative to the start of a single line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    pub range: Range<usize>,
    pub scope: HighlightScope,
}

/// Multi-language Tree-sitter parser & highlighter engine.
pub struct SyntaxEngine {
    configs: HashMap<LanguageId, HighlightConfiguration>,
    highlighter: Highlighter,
    parser: Parser,
}

impl Default for SyntaxEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl SyntaxEngine {
    pub fn new() -> Self {
        let mut configs = HashMap::new();

        // Rust
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_rust::LANGUAGE.into(),
            "rust",
            tree_sitter_rust::HIGHLIGHTS_QUERY,
            tree_sitter_rust::INJECTIONS_QUERY,
            "",
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::Rust, cfg);
        }

        // JavaScript
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_javascript::LANGUAGE.into(),
            "javascript",
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::INJECTIONS_QUERY,
            tree_sitter_javascript::LOCALS_QUERY,
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::JavaScript, cfg);
        }

        // TypeScript (combines JS base queries + TS extensions)
        let ts_query = format!(
            "{}\n{}",
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_typescript::HIGHLIGHTS_QUERY
        );
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            "typescript",
            &ts_query,
            "",
            tree_sitter_typescript::LOCALS_QUERY,
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::TypeScript, cfg);
        }

        // TSX
        let tsx_query = format!(
            "{}\n{}\n{}",
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
            tree_sitter_typescript::HIGHLIGHTS_QUERY
        );
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_typescript::LANGUAGE_TSX.into(),
            "tsx",
            &tsx_query,
            "",
            tree_sitter_typescript::LOCALS_QUERY,
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::Tsx, cfg);
        }

        // Python
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_python::LANGUAGE.into(),
            "python",
            tree_sitter_python::HIGHLIGHTS_QUERY,
            "",
            "",
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::Python, cfg);
        }

        // Go
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_go::LANGUAGE.into(),
            "go",
            tree_sitter_go::HIGHLIGHTS_QUERY,
            "",
            "",
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::Go, cfg);
        }

        // JSON
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_json::LANGUAGE.into(),
            "json",
            tree_sitter_json::HIGHLIGHTS_QUERY,
            "",
            "",
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::Json, cfg);
        }

        // Markdown
        if let Ok(mut cfg) = HighlightConfiguration::new(
            tree_sitter_md::LANGUAGE.into(),
            "markdown",
            tree_sitter_md::HIGHLIGHT_QUERY_BLOCK,
            "",
            "",
        ) {
            cfg.configure(HIGHLIGHT_NAMES);
            configs.insert(LanguageId::Markdown, cfg);
        }

        Self {
            configs,
            highlighter: Highlighter::new(),
            parser: Parser::new(),
        }
    }

    pub fn language_for(lang: LanguageId) -> Option<Language> {
        match lang {
            LanguageId::Rust => Some(tree_sitter_rust::LANGUAGE.into()),
            LanguageId::JavaScript => Some(tree_sitter_javascript::LANGUAGE.into()),
            LanguageId::TypeScript => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
            LanguageId::Tsx => Some(tree_sitter_typescript::LANGUAGE_TSX.into()),
            LanguageId::Python => Some(tree_sitter_python::LANGUAGE.into()),
            LanguageId::Go => Some(tree_sitter_go::LANGUAGE.into()),
            LanguageId::Json => Some(tree_sitter_json::LANGUAGE.into()),
            LanguageId::Markdown => Some(tree_sitter_md::LANGUAGE.into()),
            LanguageId::PlainText => None,
        }
    }

    /// Parse source code into a Tree-sitter AST (used for code folding and structural navigation).
    pub fn parse(&mut self, language: LanguageId, source: &str) -> Option<Tree> {
        let ts_lang = Self::language_for(language)?;
        self.parser.set_language(&ts_lang).ok()?;
        self.parser.parse(source, None)
    }

    /// Produce per-line highlight spans for the entire document, ready for virtualized GPU rendering.
    pub fn highlight_lines(&mut self, language: LanguageId, source: &str) -> Vec<Vec<HighlightSpan>> {
        let line_starts = compute_line_starts(source);
        let line_count = line_starts.len();
        let mut per_line = vec![Vec::new(); line_count];

        let Some(config) = self.configs.get(&language) else {
            return per_line;
        };

        let Ok(events) = self
            .highlighter
            .highlight(config, source.as_bytes(), None, |_| None)
        else {
            return per_line;
        };

        let mut scope_stack: Vec<HighlightScope> = Vec::new();
        for event in events.flatten() {
            match event {
                HighlightEvent::HighlightStart(h) => {
                    scope_stack.push(scope_for_highlight_idx(h.0));
                }
                HighlightEvent::HighlightEnd => {
                    scope_stack.pop();
                }
                HighlightEvent::Source { start, end } => {
                    let Some(&scope) = scope_stack.last() else {
                        continue;
                    };
                    if start >= end {
                        continue;
                    }
                    distribute_span(&line_starts, source.len(), start, end, scope, &mut per_line);
                }
            }
        }

        per_line
    }
}

fn compute_line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (idx, b) in source.bytes().enumerate() {
        if b == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

fn distribute_span(
    line_starts: &[usize],
    total_len: usize,
    start: usize,
    end: usize,
    scope: HighlightScope,
    per_line: &mut [Vec<HighlightSpan>],
) {
    let mut line_idx = match line_starts.binary_search(&start) {
        Ok(i) => i,
        Err(i) => i.saturating_sub(1),
    };

    while line_idx < line_starts.len() {
        let line_start = line_starts[line_idx];
        let next_line_start = line_starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(total_len);
        let line_end = if line_idx + 1 < line_starts.len() {
            next_line_start.saturating_sub(1)
        } else {
            next_line_start
        };

        if line_start >= end {
            break;
        }
        let seg_start = start.max(line_start);
        let seg_end = end.min(line_end);
        if seg_end > seg_start {
            per_line[line_idx].push(HighlightSpan {
                range: (seg_start - line_start)..(seg_end - line_start),
                scope,
            });
        }
        line_idx += 1;
    }
}
