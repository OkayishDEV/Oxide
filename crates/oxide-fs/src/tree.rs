use anyhow::Result;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A single node in the lazily-loaded workspace file tree.
#[derive(Debug, Clone)]
pub struct FileNode {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub expanded: bool,
    pub loaded: bool,
    pub children: Vec<FileNode>,
}

/// Flattened row representation for virtualized rendering in GPUI `uniform_list`.
#[derive(Debug, Clone)]
pub struct FlatTreeEntry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".DS_Store",
    "__pycache__",
    ".next",
    "dist",
    "build",
];

impl FileNode {
    pub fn from_path(path: PathBuf) -> Result<Self> {
        let meta = std::fs::metadata(&path)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| path.display().to_string());
        Ok(Self {
            path,
            name,
            is_dir: meta.is_dir(),
            expanded: false,
            loaded: false,
            children: Vec::new(),
        })
    }

    /// Lazily load immediate directory children (directories first, then files alphabetically).
    pub fn load_children(&mut self) -> Result<()> {
        if !self.is_dir {
            return Ok(());
        }
        let mut dirs = Vec::new();
        let mut files = Vec::new();

        for entry in std::fs::read_dir(&self.path)? {
            let Ok(entry) = entry else { continue };
            let child_path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if IGNORED_DIRS.contains(&name.as_str()) {
                continue;
            }
            let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let node = FileNode {
                path: child_path,
                name,
                is_dir,
                expanded: false,
                loaded: false,
                children: Vec::new(),
            };
            if is_dir {
                dirs.push(node);
            } else {
                files.push(node);
            }
        }

        dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        files.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        dirs.extend(files);
        self.children = dirs;
        self.loaded = true;
        Ok(())
    }

    fn toggle_path(&mut self, target: &Path) -> Result<bool> {
        if self.path == target {
            if !self.is_dir {
                return Ok(false);
            }
            if !self.loaded {
                self.load_children()?;
            }
            self.expanded = !self.expanded;
            return Ok(true);
        }
        if target.starts_with(&self.path) {
            for child in &mut self.children {
                if child.toggle_path(target)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn refresh_dir(&mut self, dir: &Path, expanded_set: &HashSet<PathBuf>) -> Result<bool> {
        if self.path == dir && self.is_dir {
            self.load_children()?;
            self.restore_expanded(expanded_set)?;
            return Ok(true);
        }
        if dir.starts_with(&self.path) {
            for child in &mut self.children {
                if child.refresh_dir(dir, expanded_set)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn collect_expanded(&self, out: &mut HashSet<PathBuf>) {
        if self.is_dir && self.expanded {
            out.insert(self.path.clone());
            for child in &self.children {
                child.collect_expanded(out);
            }
        }
    }

    fn restore_expanded(&mut self, expanded_set: &HashSet<PathBuf>) -> Result<()> {
        if self.is_dir && expanded_set.contains(&self.path) {
            self.expanded = true;
            if !self.loaded {
                self.load_children()?;
            }
            for child in &mut self.children {
                child.restore_expanded(expanded_set)?;
            }
        }
        Ok(())
    }

    fn flatten_into(&self, depth: usize, out: &mut Vec<FlatTreeEntry>) {
        out.push(FlatTreeEntry {
            path: self.path.clone(),
            name: self.name.clone(),
            depth,
            is_dir: self.is_dir,
            expanded: self.expanded,
        });
        if self.is_dir && self.expanded {
            for child in &self.children {
                child.flatten_into(depth + 1, out);
            }
        }
    }
}

/// Workspace file tree with cached flattened view for fast virtualized scrolling.
#[derive(Debug, Clone)]
pub struct FileTree {
    pub root: FileNode,
    flat: Vec<FlatTreeEntry>,
}

impl FileTree {
    pub fn open(root_path: PathBuf) -> Result<Self> {
        let mut root = FileNode::from_path(root_path)?;
        root.expanded = true;
        root.load_children()?;
        let mut tree = Self {
            root,
            flat: Vec::new(),
        };
        tree.rebuild_flat();
        Ok(tree)
    }

    pub fn root_path(&self) -> &Path {
        &self.root.path
    }

    pub fn entries(&self) -> &[FlatTreeEntry] {
        &self.flat
    }

    /// Toggle expansion of a directory node (lazily loading its children on first expand).
    pub fn toggle_dir(&mut self, path: &Path) -> Result<bool> {
        let changed = self.root.toggle_path(path)?;
        if changed {
            self.rebuild_flat();
        }
        Ok(changed)
    }

    /// Refresh a specific directory (or the root) while preserving currently expanded folders.
    pub fn refresh_directory(&mut self, dir: &Path) -> Result<()> {
        let mut expanded = HashSet::new();
        self.root.collect_expanded(&mut expanded);
        if !self.root.refresh_dir(dir, &expanded)? {
            self.root.load_children()?;
            self.root.restore_expanded(&expanded)?;
        }
        self.rebuild_flat();
        Ok(())
    }

    fn rebuild_flat(&mut self) {
        self.flat.clear();
        for child in &self.root.children {
            child.flatten_into(0, &mut self.flat);
        }
    }

    /// Create a new empty file at `path` (creating parent directories if needed) and refresh tree.
    pub fn create_file(&mut self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.path.clone());
        self.refresh_directory(&dir)
    }

    /// Create a new directory at `path` and refresh tree.
    pub fn create_dir(&mut self, path: &Path) -> Result<()> {
        std::fs::create_dir_all(path)?;
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.path.clone());
        self.refresh_directory(&dir)
    }

    /// Rename a file or directory and refresh its parent directory.
    pub fn rename_entry(&mut self, from: &Path, to: &Path) -> Result<()> {
        std::fs::rename(from, to)?;
        let dir = from
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.path.clone());
        self.refresh_directory(&dir)
    }

    /// Delete a file or directory recursively and refresh its parent directory.
    pub fn delete_entry(&mut self, path: &Path) -> Result<()> {
        if path.is_dir() {
            std::fs::remove_dir_all(path)?;
        } else if path.exists() {
            std::fs::remove_file(path)?;
        }
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.root.path.clone());
        self.refresh_directory(&dir)
    }
}
