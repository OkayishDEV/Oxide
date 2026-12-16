use oxide_core::LanguageId;
use tree_sitter::{Node, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    Function,
    Method,
    Struct,
    Enum,
    Trait,
    Impl,
    Class,
    Interface,
    Constant,
    Module,
    Heading,
}

impl SymbolKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Function => "ƒ",
            Self::Method => "m",
            Self::Struct => "S",
            Self::Enum => "E",
            Self::Trait => "T",
            Self::Impl => "I",
            Self::Class => "C",
            Self::Interface => "I",
            Self::Constant => "K",
            Self::Module => "M",
            Self::Heading => "#",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Function => "fn",
            Self::Method => "method",
            Self::Struct => "struct",
            Self::Enum => "enum",
            Self::Trait => "trait",
            Self::Impl => "impl",
            Self::Class => "class",
            Self::Interface => "interface",
            Self::Constant => "const",
            Self::Module => "mod",
            Self::Heading => "heading",
        }
    }
}

/// Structural code symbol extracted from a Tree-sitter AST (or Markdown headings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSymbolEntry {
    pub name: String,
    pub kind: SymbolKind,
    pub line: usize,
    pub col: usize,
    pub depth: usize,
}

/// Extract structural outline symbols from a parsed Tree-sitter syntax tree.
pub fn extract_document_symbols(
    language: LanguageId,
    source: &str,
    tree: Option<&Tree>,
) -> Vec<DocumentSymbolEntry> {
    if language == LanguageId::Markdown {
        return extract_markdown_headings(source);
    }
    let Some(tree) = tree else {
        return Vec::new();
    };
    let mut out = Vec::new();
    walk_node(tree.root_node(), source.as_bytes(), 0, &mut out);
    out
}

fn extract_markdown_headings(source: &str) -> Vec<DocumentSymbolEntry> {
    let mut out = Vec::new();
    for (idx, line) in source.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|&c| c == '#').count();
            let title = trimmed[level..].trim();
            if !title.is_empty() && level <= 6 {
                out.push(DocumentSymbolEntry {
                    name: title.to_string(),
                    kind: SymbolKind::Heading,
                    line: idx,
                    col: 0,
                    depth: level.saturating_sub(1),
                });
            }
        }
    }
    out
}

fn walk_node(node: Node<'_>, src: &[u8], depth: usize, out: &mut Vec<DocumentSymbolEntry>) {
    let kind_str = node.kind();
    let matched = match kind_str {
        // Rust
        "function_item" => Some((
            if depth > 0 {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            },
            field_text(node, "name", src),
        )),
        "struct_item" => Some((SymbolKind::Struct, field_text(node, "name", src))),
        "enum_item" => Some((SymbolKind::Enum, field_text(node, "name", src))),
        "trait_item" => Some((SymbolKind::Trait, field_text(node, "name", src))),
        "mod_item" => Some((SymbolKind::Module, field_text(node, "name", src))),
        "const_item" | "static_item" => Some((SymbolKind::Constant, field_text(node, "name", src))),
        "impl_item" => {
            let ty = field_text(node, "type", src).unwrap_or_else(|| "impl".into());
            let tr = field_text(node, "trait", src);
            let name = match tr {
                Some(t) => format!("{t} for {ty}"),
                None => ty,
            };
            Some((SymbolKind::Impl, Some(name)))
        }
        // JS / TS / TSX
        "function_declaration" | "generator_function_declaration" => {
            Some((SymbolKind::Function, field_text(node, "name", src)))
        }
        "method_definition" => Some((SymbolKind::Method, field_text(node, "name", src))),
        "class_declaration" => Some((SymbolKind::Class, field_text(node, "name", src))),
        "interface_declaration" => Some((SymbolKind::Interface, field_text(node, "name", src))),
        "type_alias_declaration" => Some((SymbolKind::Struct, field_text(node, "name", src))),
        "enum_declaration" => Some((SymbolKind::Enum, field_text(node, "name", src))),
        // Python
        "function_definition" => Some((
            if depth > 0 {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            },
            field_text(node, "name", src),
        )),
        "class_definition" => Some((SymbolKind::Class, field_text(node, "name", src))),
        // Go
        "method_declaration" => Some((SymbolKind::Method, field_text(node, "name", src))),
        "type_spec" => Some((SymbolKind::Struct, field_text(node, "name", src))),
        _ => None,
    };

    let next_depth = if let Some((sym_kind, Some(name))) = matched {
        let start = node.start_position();
        out.push(DocumentSymbolEntry {
            name,
            kind: sym_kind,
            line: start.row,
            col: start.column,
            depth,
        });
        depth + 1
    } else {
        depth
    };

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.is_named() {
            walk_node(child, src, next_depth, out);
        }
    }
}

fn field_text(node: Node<'_>, field: &str, src: &[u8]) -> Option<String> {
    let child = node.child_by_field_name(field)?;
    let text = child.utf8_text(src).ok()?.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SyntaxEngine;

    #[test]
    fn extracts_rust_symbols() {
        let code = r#"
pub struct Foo { x: i32 }
impl Foo {
    pub fn bar(&self) {}
}
fn main() {}
"#;
        let mut engine = SyntaxEngine::new();
        let tree = engine.parse(LanguageId::Rust, code);
        let syms = extract_document_symbols(LanguageId::Rust, code, tree.as_ref());
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"Foo"));
        assert!(names.contains(&"bar"));
        assert!(names.contains(&"main"));
    }
}
