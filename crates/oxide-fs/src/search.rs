use ignore::WalkBuilder;
use regex::RegexBuilder;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct FileMatch {
    pub path: PathBuf,
    pub relative: String,
    pub score: i32,
}

#[derive(Debug, Clone)]
pub struct ContentMatch {
    pub path: PathBuf,
    pub relative: String,
    pub line: usize,
    pub col: usize,
    pub line_text: String,
    pub match_start: usize,
    pub match_end: usize,
}

/// Fast `.gitignore`-aware workspace full-text search (literal or regex, skipping binary/large files).
pub fn search_workspace_content(
    root: &Path,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
    max_results: usize,
) -> Vec<ContentMatch> {
    if query.is_empty() || max_results == 0 {
        return Vec::new();
    }

    let pattern = if use_regex {
        query.to_string()
    } else {
        regex::escape(query)
    };

    let Ok(re) = RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .build()
    else {
        return Vec::new();
    };

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != ".git"
                && name != "target"
                && name != "node_modules"
                && name != "__pycache__"
                && name != "dist"
                && name != "build"
        })
        .build();

    let mut results = Vec::new();
    'walk: for entry in walker.flatten() {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.into_path();
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let Ok(content) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        for (line_idx, raw_line) in content.lines().enumerate() {
            if let Some(m) = re.find(raw_line) {
                let col = raw_line[..m.start()].chars().count();
                let trimmed = raw_line.trim_start();
                let leading_bytes = raw_line.len() - trimmed.len();
                let display_line = if trimmed.len() > 140 {
                    let mut end = 140;
                    while !trimmed.is_char_boundary(end) && end > 0 {
                        end -= 1;
                    }
                    trimmed[..end].to_string()
                } else {
                    trimmed.to_string()
                };
                let match_start = m.start().saturating_sub(leading_bytes).min(display_line.len());
                let match_end = m.end().saturating_sub(leading_bytes).min(display_line.len());

                results.push(ContentMatch {
                    path: path.clone(),
                    relative: relative.clone(),
                    line: line_idx,
                    col,
                    line_text: display_line,
                    match_start,
                    match_end,
                });
                if results.len() >= max_results {
                    break 'walk;
                }
            }
        }
    }

    results
}

#[derive(Debug, Clone)]
pub struct WorkspaceReplaceSummary {
    pub files_modified: Vec<PathBuf>,
    pub total_replacements: usize,
}

/// Replace all occurrences across `.gitignore`-filtered workspace files (skipping binary/large files).
pub fn replace_in_workspace(
    root: &Path,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> WorkspaceReplaceSummary {
    let mut summary = WorkspaceReplaceSummary {
        files_modified: Vec::new(),
        total_replacements: 0,
    };
    if query.is_empty() {
        return summary;
    }

    let pattern = if use_regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let Ok(re) = RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .build()
    else {
        return summary;
    };

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != ".git"
                && name != "target"
                && name != "node_modules"
                && name != "__pycache__"
                && name != "dist"
                && name != "build"
        })
        .build();

    for entry in walker.flatten() {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.into_path();
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > 2 * 1024 * 1024 {
                continue;
            }
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let Ok(content) = std::str::from_utf8(&bytes) else {
            continue;
        };
        let count = re.find_iter(content).count();
        if count == 0 {
            continue;
        }
        let replaced = if use_regex {
            re.replace_all(content, replacement).into_owned()
        } else {
            re.replace_all(content, regex::NoExpand(replacement))
                .into_owned()
        };
        if std::fs::write(&path, replaced).is_ok() {
            summary.files_modified.push(path);
            summary.total_replacements += count;
        }
    }

    summary
}

/// Fast `.gitignore`-aware workspace file search with fuzzy subsequence scoring.
pub fn search_workspace_files(root: &Path, query: &str, max_results: usize) -> Vec<FileMatch> {
    let query_lower = query.to_ascii_lowercase();
    let mut matches = Vec::new();

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            name != ".git" && name != "target" && name != "node_modules"
        })
        .build();

    for entry in walker.flatten() {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.into_path();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        if query_lower.is_empty() {
            matches.push(FileMatch {
                path,
                relative,
                score: 0,
            });
            if matches.len() >= max_results {
                break;
            }
            continue;
        }

        if let Some(score) = fuzzy_score(&relative.to_ascii_lowercase(), &query_lower) {
            matches.push(FileMatch {
                path,
                relative,
                score,
            });
        }
    }

    matches.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.relative.cmp(&b.relative)));
    matches.truncate(max_results);
    matches
}

/// Simple, fast subsequence fuzzy scorer prioritizing basename & consecutive matches.
pub fn fuzzy_score(candidate: &str, query: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let mut score = 0i32;
    let mut q_chars = query.chars().peekable();
    let mut consecutive = 0i32;
    let last_slash = candidate.rfind('/');

    for (idx, ch) in candidate.chars().enumerate() {
        if let Some(&q) = q_chars.peek() {
            if ch == q {
                q_chars.next();
                consecutive += 1;
                score += 10 + consecutive * 6;
                if last_slash.map(|s| idx > s).unwrap_or(true) {
                    score += 5;
                }
                if idx == 0 || last_slash == Some(idx.saturating_sub(1)) {
                    score += 12;
                }
            } else {
                consecutive = 0;
                score -= 1;
            }
        }
    }

    if q_chars.peek().is_none() {
        Some(score)
    } else {
        None
    }
}
