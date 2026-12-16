use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A build, test, or run task configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskConfig {
    pub label: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub cwd: Option<PathBuf>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub group: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct TasksFile {
    #[serde(default)]
    tasks: Vec<TaskConfig>,
}

/// Discovers tasks from `.oxide/tasks.json` and common workspace manifests.
#[derive(Debug, Clone, Default)]
pub struct TaskRegistry {
    pub tasks: Vec<TaskConfig>,
}

impl TaskRegistry {
    pub fn discover(workspace_root: &Path) -> Self {
        let mut tasks = Vec::new();

        // 1. User-defined `.oxide/tasks.json`
        let tasks_json = workspace_root.join(".oxide").join("tasks.json");
        if let Ok(raw) = std::fs::read_to_string(&tasks_json) {
            if let Ok(parsed) = serde_json::from_str::<TasksFile>(&raw) {
                tasks.extend(parsed.tasks);
            }
        }

        // 2. Auto-detect Cargo tasks
        if workspace_root.join("Cargo.toml").exists() {
            tasks.push(TaskConfig {
                label: "cargo: check".into(),
                command: "cargo".into(),
                args: vec!["check".into()],
                cwd: Some(workspace_root.to_path_buf()),
                env: HashMap::new(),
                group: Some("build".into()),
            });
            tasks.push(TaskConfig {
                label: "cargo: build".into(),
                command: "cargo".into(),
                args: vec!["build".into()],
                cwd: Some(workspace_root.to_path_buf()),
                env: HashMap::new(),
                group: Some("build".into()),
            });
            tasks.push(TaskConfig {
                label: "cargo: test".into(),
                command: "cargo".into(),
                args: vec!["test".into()],
                cwd: Some(workspace_root.to_path_buf()),
                env: HashMap::new(),
                group: Some("test".into()),
            });
            tasks.push(TaskConfig {
                label: "cargo: run".into(),
                command: "cargo".into(),
                args: vec!["run".into()],
                cwd: Some(workspace_root.to_path_buf()),
                env: HashMap::new(),
                group: Some("run".into()),
            });
        }

        // 3. Auto-detect Node / package.json scripts
        let package_json = workspace_root.join("package.json");
        if let Ok(raw) = std::fs::read_to_string(&package_json) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(scripts) = val.get("scripts").and_then(|s| s.as_object()) {
                    for name in scripts.keys() {
                        tasks.push(TaskConfig {
                            label: format!("npm: {name}"),
                            command: "npm".into(),
                            args: vec!["run".into(), name.clone()],
                            cwd: Some(workspace_root.to_path_buf()),
                            env: HashMap::new(),
                            group: Some("npm".into()),
                        });
                    }
                }
            }
        }

        // 4. Auto-detect Go tasks
        if workspace_root.join("go.mod").exists() {
            tasks.push(TaskConfig {
                label: "go: build".into(),
                command: "go".into(),
                args: vec!["build".into(), "./...".into()],
                cwd: Some(workspace_root.to_path_buf()),
                env: HashMap::new(),
                group: Some("build".into()),
            });
            tasks.push(TaskConfig {
                label: "go: test".into(),
                command: "go".into(),
                args: vec!["test".into(), "./...".into()],
                cwd: Some(workspace_root.to_path_buf()),
                env: HashMap::new(),
                group: Some("test".into()),
            });
        }

        // 5. Auto-detect Python pytest
        if workspace_root.join("pyproject.toml").exists()
            || workspace_root.join("requirements.txt").exists()
        {
            tasks.push(TaskConfig {
                label: "python: pytest".into(),
                command: "pytest".into(),
                args: vec![],
                cwd: Some(workspace_root.to_path_buf()),
                env: HashMap::new(),
                group: Some("test".into()),
            });
        }

        Self { tasks }
    }
}
