use anyhow::Result;
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub enum FsChangeEvent {
    Created(PathBuf),
    Modified(PathBuf),
    Removed(PathBuf),
}

const SKIP_WATCH_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "__pycache__",
    ".next",
    "dist",
    "build",
];

/// Cross-platform workspace file watcher backed by `notify`.
/// Explicitly skips build/VCS trees (`target`, `.git`, `node_modules`) and ignores
/// `Access`/metadata events so reading files or running `git status` never creates
/// an inotify feedback loop or exhausts Linux inotify watches.
pub struct WorkspaceWatcher {
    _watcher: RecommendedWatcher,
    pub rx: mpsc::UnboundedReceiver<FsChangeEvent>,
}

impl WorkspaceWatcher {
    pub fn watch(root: &Path) -> Result<Self> {
        let (tx, rx) = mpsc::unbounded_channel();

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(event) = res else { return };

            // Only react to genuine filesystem mutations (never Access/Open/Close/Metadata).
            let kind = match event.kind {
                EventKind::Create(_) => 0u8,
                EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Name(_) | ModifyKind::Any) => {
                    1u8
                }
                EventKind::Remove(_) => 2u8,
                _ => return,
            };

            for path in event.paths {
                if path.components().any(|c| {
                    c.as_os_str()
                        .to_str()
                        .map(|s| SKIP_WATCH_DIRS.contains(&s))
                        .unwrap_or(false)
                }) {
                    continue;
                }
                let change = match kind {
                    0 => FsChangeEvent::Created(path),
                    1 => FsChangeEvent::Modified(path),
                    _ => FsChangeEvent::Removed(path),
                };
                let _ = tx.send(change);
            }
        })?;

        // Watch non-ignored directories explicitly so huge folders like `target/` or
        // `node_modules/` are never traversed or added to inotify.
        let mut stack = vec![root.to_path_buf()];
        let mut watched = 0usize;
        const MAX_WATCHED_DIRS: usize = 512;

        while let Some(dir) = stack.pop() {
            if watched >= MAX_WATCHED_DIRS {
                break;
            }
            if watcher.watch(&dir, RecursiveMode::NonRecursive).is_ok() {
                watched += 1;
            }
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if let Ok(ft) = entry.file_type() {
                        if ft.is_dir() {
                            let name = entry.file_name();
                            if name
                                .to_str()
                                .map(|s| SKIP_WATCH_DIRS.contains(&s))
                                .unwrap_or(false)
                            {
                                continue;
                            }
                            stack.push(entry.path());
                        }
                    }
                }
            }
        }

        Ok(Self {
            _watcher: watcher,
            rx,
        })
    }
}
