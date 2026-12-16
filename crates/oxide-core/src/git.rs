use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::process::Command;

/// Per-line Git gutter diff marker relative to HEAD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitLineDiff {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitStatusKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflict,
}

impl GitStatusKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Added => "A",
            Self::Modified => "M",
            Self::Deleted => "D",
            Self::Renamed => "R",
            Self::Untracked => "U",
            Self::Conflict => "!",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GitFileStatus {
    pub path: PathBuf,
    pub staged: bool,
    pub kind: GitStatusKind,
}

#[derive(Debug, Clone, Default)]
pub struct GitRepoStatus {
    pub is_repo: bool,
    pub branch: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<GitFileStatus>,
}

/// Inspect repository branch and working-tree status asynchronously via `git`.
pub async fn repo_status(workspace_root: &Path) -> GitRepoStatus {
    let output = Command::new("git")
        .args(["status", "--porcelain=v1", "-b"])
        .current_dir(workspace_root)
        .output()
        .await;

    let Ok(output) = output else {
        return GitRepoStatus::default();
    };
    if !output.status.success() {
        return GitRepoStatus::default();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut status = GitRepoStatus {
        is_repo: true,
        ..Default::default()
    };

    for (idx, line) in stdout.lines().enumerate() {
        if idx == 0 && line.starts_with("## ") {
            let header = &line[3..];
            let branch_part = header.split("...").next().unwrap_or(header);
            status.branch = Some(branch_part.trim().to_string());
            if let Some(bracket_start) = header.find('[') {
                let meta = &header[bracket_start + 1..header.len().saturating_sub(1)];
                for part in meta.split(',') {
                    let trimmed = part.trim();
                    if let Some(n) = trimmed.strip_prefix("ahead ") {
                        status.ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = trimmed.strip_prefix("behind ") {
                        status.behind = n.parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }

        if line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        let path_str = line[3..].trim();
        let path = PathBuf::from(path_str);

        if x == '?' && y == '?' {
            status.files.push(GitFileStatus {
                path,
                staged: false,
                kind: GitStatusKind::Untracked,
            });
            continue;
        }

        if x != ' ' {
            let kind = char_to_kind(x);
            status.files.push(GitFileStatus {
                path: path.clone(),
                staged: true,
                kind,
            });
        }
        if y != ' ' {
            let kind = char_to_kind(y);
            status.files.push(GitFileStatus {
                path,
                staged: false,
                kind,
            });
        }
    }

    status
}

fn char_to_kind(ch: char) -> GitStatusKind {
    match ch {
        'A' => GitStatusKind::Added,
        'D' => GitStatusKind::Deleted,
        'R' => GitStatusKind::Renamed,
        'U' => GitStatusKind::Conflict,
        _ => GitStatusKind::Modified,
    }
}

/// Return unified diff for a specific file (staged or unstaged).
pub async fn file_diff(workspace_root: &Path, relative_path: &Path, staged: bool) -> Result<String> {
    let mut cmd = Command::new("git");
    cmd.arg("diff");
    if staged {
        cmd.arg("--cached");
    }
    cmd.arg("--").arg(relative_path).current_dir(workspace_root);
    let output = cmd.output().await.context("failed to execute git diff")?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn stage_file(workspace_root: &Path, relative_path: &Path) -> Result<()> {
    let status = Command::new("git")
        .arg("add")
        .arg("--")
        .arg(relative_path)
        .current_dir(workspace_root)
        .status()
        .await
        .context("failed to execute git add")?;
    anyhow::ensure!(status.success(), "git add failed");
    Ok(())
}

pub async fn unstage_file(workspace_root: &Path, relative_path: &Path) -> Result<()> {
    let status = Command::new("git")
        .args(["restore", "--staged", "--"])
        .arg(relative_path)
        .current_dir(workspace_root)
        .status()
        .await
        .context("failed to execute git restore --staged")?;
    anyhow::ensure!(status.success(), "git restore --staged failed");
    Ok(())
}

pub async fn commit(workspace_root: &Path, message: &str) -> Result<String> {
    let output = Command::new("git")
        .args(["commit", "-m", message])
        .current_dir(workspace_root)
        .output()
        .await
        .context("failed to execute git commit")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("git commit failed: {}", stderr.trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

pub async fn stage_all(workspace_root: &Path) -> Result<()> {
    let status = Command::new("git")
        .args(["add", "-A"])
        .current_dir(workspace_root)
        .status()
        .await
        .context("failed to execute git add -A")?;
    anyhow::ensure!(status.success(), "git add -A failed");
    Ok(())
}

pub async fn unstage_all(workspace_root: &Path) -> Result<()> {
    let status = Command::new("git")
        .args(["reset"])
        .current_dir(workspace_root)
        .status()
        .await
        .context("failed to execute git reset")?;
    anyhow::ensure!(status.success(), "git reset failed");
    Ok(())
}

pub async fn discard_file(workspace_root: &Path, relative_path: &Path) -> Result<()> {
    let status = Command::new("git")
        .args(["checkout", "--"])
        .arg(relative_path)
        .current_dir(workspace_root)
        .status()
        .await
        .context("failed to execute git checkout --")?;
    anyhow::ensure!(status.success(), "git checkout -- failed");
    Ok(())
}

/// Compute 0-based line diff markers against `HEAD` for editor gutter rendering.
pub async fn file_line_diffs(
    workspace_root: &Path,
    file_path: &Path,
) -> HashMap<usize, GitLineDiff> {
    let mut map = HashMap::new();
    let rel = file_path.strip_prefix(workspace_root).unwrap_or(file_path);
    let output = Command::new("git")
        .args(["diff", "--unified=0", "HEAD", "--"])
        .arg(rel)
        .current_dir(workspace_root)
        .output()
        .await;
    let Ok(output) = output else {
        return map;
    };
    if !output.status.success() {
        return map;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("@@ ") {
            if let Some(header) = rest.split(" @@").next() {
                let mut parts = header.split_whitespace();
                let old_part = parts.next().unwrap_or("-0,0").trim_start_matches('-');
                let new_part = parts.next().unwrap_or("+0,0").trim_start_matches('+');
                let old_count = parse_hunk_count(old_part);
                let (new_start, new_count) = parse_hunk_range(new_part);
                if new_count == 0 {
                    let target = new_start.saturating_sub(1);
                    map.insert(target, GitLineDiff::Deleted);
                } else {
                    let kind = if old_count == 0 {
                        GitLineDiff::Added
                    } else {
                        GitLineDiff::Modified
                    };
                    let start0 = new_start.saturating_sub(1);
                    for l in start0..(start0 + new_count) {
                        map.insert(l, kind);
                    }
                }
            }
        }
    }
    map
}

fn parse_hunk_range(spec: &str) -> (usize, usize) {
    if let Some((s, c)) = spec.split_once(',') {
        (s.parse().unwrap_or(1), c.parse().unwrap_or(1))
    } else {
        (spec.parse().unwrap_or(1), 1)
    }
}

fn parse_hunk_count(spec: &str) -> usize {
    parse_hunk_range(spec).1
}

/// Fetch concise single-line inline Git blame annotation for a 0-based line index.
pub async fn line_blame(workspace_root: &Path, file_path: &Path, line_zero_based: usize) -> Option<String> {
    let rel = file_path.strip_prefix(workspace_root).unwrap_or(file_path);
    let line_1 = line_zero_based + 1;
    let range = format!("{line_1},{line_1}");
    let output = Command::new("git")
        .args(["blame", "-L", &range, "--porcelain", "--"])
        .arg(rel)
        .current_dir(workspace_root)
        .output()
        .await
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut author = None::<String>;
    let mut summary = None::<String>;
    let mut is_uncommitted = false;

    for (idx, line) in stdout.lines().enumerate() {
        if idx == 0 && line.starts_with("0000000000000000000000000000000000000000") {
            is_uncommitted = true;
        }
        if let Some(a) = line.strip_prefix("author ") {
            author = Some(a.trim().to_string());
        } else if let Some(s) = line.strip_prefix("summary ") {
            summary = Some(s.trim().to_string());
        }
    }

    if is_uncommitted {
        return Some("You • Uncommitted changes".into());
    }
    match (author, summary) {
        (Some(a), Some(s)) if !s.is_empty() => {
            let short_sum: String = s.chars().take(52).collect();
            Some(format!("{a} • {short_sum}"))
        }
        (Some(a), _) => Some(a),
        _ => None,
    }
}
