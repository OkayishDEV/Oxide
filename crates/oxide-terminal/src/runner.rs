use anyhow::{Context, Result};
use oxide_core::TaskConfig;
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStream {
    Info,
    Stdout,
    Stderr,
}

#[derive(Debug, Clone)]
pub struct TaskOutputLine {
    pub stream: TaskStream,
    pub text: String,
}

/// Spawn a configured workspace task and stream stdout/stderr lines asynchronously.
pub fn run_task(
    task: TaskConfig,
    workspace_root: &Path,
) -> Result<mpsc::UnboundedReceiver<TaskOutputLine>> {
    let (tx, rx) = mpsc::unbounded_channel();
    let cwd = task
        .cwd
        .clone()
        .unwrap_or_else(|| workspace_root.to_path_buf());

    let mut cmd = Command::new(&task.command);
    cmd.args(&task.args)
        .current_dir(&cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in &task.env {
        cmd.env(k, v);
    }

    let _ = tx.send(TaskOutputLine {
        stream: TaskStream::Info,
        text: format!("$ {} {}", task.command, task.args.join(" ")),
    });

    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to start task `{}`", task.label))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx_out.send(TaskOutputLine {
                    stream: TaskStream::Stdout,
                    text: line,
                });
            }
        });
    }

    if let Some(err) = stderr {
        let tx_err = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx_err.send(TaskOutputLine {
                    stream: TaskStream::Stderr,
                    text: line,
                });
            }
        });
    }

    tokio::spawn(async move {
        match child.wait().await {
            Ok(status) => {
                let _ = tx.send(TaskOutputLine {
                    stream: TaskStream::Info,
                    text: format!("[Process exited with {}]", status),
                });
            }
            Err(err) => {
                let _ = tx.send(TaskOutputLine {
                    stream: TaskStream::Stderr,
                    text: format!("[Task error: {err}]"),
                });
            }
        }
    });

    Ok(rx)
}
