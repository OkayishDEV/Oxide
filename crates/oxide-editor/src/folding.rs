use std::collections::{BTreeMap, HashSet};
use tree_sitter::{Node, Tree};

/// A foldable multi-line region (inclusive start/end 0-based line indices).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoldRange {
    pub start_line: usize,
    pub end_line: usize,
}

/// Manages AST-derived foldable blocks and collapsed line mappings for virtualized rendering.
#[derive(Debug, Clone, Default)]
pub struct FoldManager {
    /// Map from `start_line` -> `FoldRange`.
    ranges: BTreeMap<usize, FoldRange>,
    /// Set of `start_line`s currently collapsed by the user.
    folded: HashSet<usize>,
}

const FOLDABLE_NODE_KINDS: &[&str] = &[
    "block",
    "function_item",
    "impl_item",
    "struct_item",
    "enum_item",
    "trait_item",
    "mod_item",
    "match_block",
    "function_declaration",
    "class_declaration",
    "class_body",
    "method_definition",
    "statement_block",
    "interface_declaration",
    "function_definition",
    "class_definition",
    "func_literal",
    "type_declaration",
    "object",
    "array",
    "section",
    "fenced_code_block",
];

impl FoldManager {
    /// Recompute foldable ranges from a Tree-sitter syntax tree.
    pub fn update_from_tree(&mut self, tree: Option<&Tree>) {
        self.ranges.clear();
        let Some(tree) = tree else {
            self.folded.clear();
            return;
        };
        collect_fold_ranges(tree.root_node(), &mut self.ranges);
        // Drop any collapsed folds whose start lines no longer exist.
        self.folded.retain(|line| self.ranges.contains_key(line));
    }

    pub fn fold_range_at(&self, line: usize) -> Option<FoldRange> {
        self.ranges.get(&line).copied()
    }

    pub fn is_foldable(&self, line: usize) -> bool {
        self.ranges.contains_key(&line)
    }

    pub fn is_folded(&self, line: usize) -> bool {
        self.folded.contains(&line)
    }

    pub fn toggle_fold(&mut self, line: usize) -> bool {
        if !self.ranges.contains_key(&line) {
            return false;
        }
        if !self.folded.remove(&line) {
            self.folded.insert(line);
        }
        true
    }

    pub fn fold_all(&mut self) {
        self.folded = self.ranges.keys().copied().collect();
    }

    pub fn unfold_all(&mut self) {
        self.folded.clear();
    }

    /// Build the ordered list of visible buffer line indices, skipping lines hidden inside folds.
    pub fn visible_lines(&self, total_lines: usize) -> Vec<usize> {
        let mut visible = Vec::with_capacity(total_lines);
        let mut line = 0;
        while line < total_lines {
            visible.push(line);
            if self.folded.contains(&line) {
                if let Some(range) = self.ranges.get(&line) {
                    line = range.end_line + 1;
                    continue;
                }
            }
            line += 1;
        }
        visible
    }
}

fn collect_fold_ranges(node: Node<'_>, out: &mut BTreeMap<usize, FoldRange>) {
    let start_line = node.start_position().row;
    let end_line = node.end_position().row;
    if end_line > start_line && FOLDABLE_NODE_KINDS.contains(&node.kind()) {
        out.entry(start_line)
            .and_modify(|existing| {
                if end_line > existing.end_line {
                    existing.end_line = end_line;
                }
            })
            .or_insert(FoldRange {
                start_line,
                end_line,
            });
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_fold_ranges(child, out);
    }
}
