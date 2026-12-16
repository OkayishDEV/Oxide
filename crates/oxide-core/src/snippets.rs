use crate::language::LanguageId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A reusable code snippet triggered by prefix expansion.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snippet {
    pub prefix: String,
    pub description: String,
    pub body: String,
}

/// Expanded snippet output with final text and relative cursor offset (`$0` / `$1`).
#[derive(Debug, Clone)]
pub struct ExpandedSnippet {
    pub text: String,
    pub cursor_offset: usize,
}

impl Snippet {
    /// Expand placeholders like `${1:name}`, `$1`, `$0` into text and initial cursor position.
    pub fn expand(&self, base_indent: &str) -> ExpandedSnippet {
        let mut out = String::with_capacity(self.body.len());
        let mut first_stop: Option<usize> = None;
        let mut final_stop: Option<usize> = None;
        let bytes = self.body.as_bytes();
        let mut i = 0;

        while i < bytes.len() {
            if bytes[i] == b'\n' {
                out.push('\n');
                out.push_str(base_indent);
                i += 1;
                continue;
            }
            if bytes[i] == b'$' && i + 1 < bytes.len() {
                if bytes[i + 1] == b'{' {
                    if let Some(close) = self.body[i + 2..].find('}') {
                        let inner = &self.body[i + 2..i + 2 + close];
                        let (index_str, default_val) = inner
                            .split_once(':')
                            .map(|(a, b)| (a, Some(b)))
                            .unwrap_or((inner, None));
                        if let Ok(idx) = index_str.parse::<usize>() {
                            if idx == 0 {
                                final_stop = Some(out.len());
                            } else if first_stop.is_none() {
                                first_stop = Some(out.len());
                            }
                            if let Some(val) = default_val {
                                out.push_str(val);
                            }
                            i = i + 2 + close + 1;
                            continue;
                        }
                    }
                } else if bytes[i + 1].is_ascii_digit() {
                    let start_digit = i + 1;
                    let mut end_digit = start_digit;
                    while end_digit < bytes.len() && bytes[end_digit].is_ascii_digit() {
                        end_digit += 1;
                    }
                    if let Ok(idx) = self.body[start_digit..end_digit].parse::<usize>() {
                        if idx == 0 {
                            final_stop = Some(out.len());
                        } else if first_stop.is_none() {
                            first_stop = Some(out.len());
                        }
                        i = end_digit;
                        continue;
                    }
                }
            }

            let ch = self.body[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }

        let cursor_offset = first_stop.or(final_stop).unwrap_or(out.len());
        ExpandedSnippet {
            text: out,
            cursor_offset,
        }
    }
}

/// Built-in and user-defined snippets per language.
#[derive(Debug, Clone)]
pub struct SnippetRegistry {
    by_lang: HashMap<LanguageId, Vec<Snippet>>,
}

impl Default for SnippetRegistry {
    fn default() -> Self {
        let mut by_lang: HashMap<LanguageId, Vec<Snippet>> = HashMap::new();

        by_lang.insert(
            LanguageId::Rust,
            vec![
                Snippet {
                    prefix: "fn".into(),
                    description: "Function definition".into(),
                    body: "fn ${1:name}(${2}) {\n    $0\n}".into(),
                },
                Snippet {
                    prefix: "pfn".into(),
                    description: "Public function definition".into(),
                    body: "pub fn ${1:name}(${2}) -> ${3:()} {\n    $0\n}".into(),
                },
                Snippet {
                    prefix: "test".into(),
                    description: "Unit test function".into(),
                    body: "#[test]\nfn ${1:test_name}() {\n    $0\n}".into(),
                },
                Snippet {
                    prefix: "struct".into(),
                    description: "Struct with Debug derive".into(),
                    body: "#[derive(Debug, Clone)]\npub struct ${1:Name} {\n    $0\n}".into(),
                },
            ],
        );

        let js_snippets = vec![
            Snippet {
                prefix: "fn".into(),
                description: "Function declaration".into(),
                body: "function ${1:name}(${2}) {\n  $0\n}".into(),
            },
            Snippet {
                prefix: "afn".into(),
                description: "Async arrow function".into(),
                body: "const ${1:name} = async (${2}) => {\n  $0\n};".into(),
            },
            Snippet {
                prefix: "log".into(),
                description: "console.log".into(),
                body: "console.log($0);".into(),
            },
        ];
        by_lang.insert(LanguageId::JavaScript, js_snippets.clone());
        by_lang.insert(LanguageId::TypeScript, js_snippets.clone());
        by_lang.insert(LanguageId::Tsx, js_snippets);

        by_lang.insert(
            LanguageId::Python,
            vec![
                Snippet {
                    prefix: "def".into(),
                    description: "Function definition".into(),
                    body: "def ${1:name}(${2}):\n    $0".into(),
                },
                Snippet {
                    prefix: "main".into(),
                    description: "Main entry guard".into(),
                    body: "if __name__ == \"__main__\":\n    $0".into(),
                },
            ],
        );

        by_lang.insert(
            LanguageId::Go,
            vec![
                Snippet {
                    prefix: "func".into(),
                    description: "Function definition".into(),
                    body: "func ${1:name}(${2}) {\n\t$0\n}".into(),
                },
                Snippet {
                    prefix: "iferr".into(),
                    description: "Error check block".into(),
                    body: "if err != nil {\n\treturn ${1:err}\n}$0".into(),
                },
            ],
        );

        Self { by_lang }
    }
}

impl SnippetRegistry {
    pub fn find_exact(&self, lang: LanguageId, prefix: &str) -> Option<&Snippet> {
        self.by_lang
            .get(&lang)?
            .iter()
            .find(|s| s.prefix == prefix)
    }

    pub fn matching(&self, lang: LanguageId, prefix: &str) -> Vec<&Snippet> {
        self.by_lang
            .get(&lang)
            .map(|list| {
                list.iter()
                    .filter(|s| s.prefix.starts_with(prefix))
                    .collect()
            })
            .unwrap_or_default()
    }
}
