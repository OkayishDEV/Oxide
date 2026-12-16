use crate::client::{CodeActionItem, LspClient, ReferenceLocation, SignatureHint, uri_to_path};
use crate::transport::IncomingNotification;
use anyhow::Result;
use lsp_types::{CompletionItem, Location, PublishDiagnosticsParams, TextEdit, WorkspaceEdit};
use oxide_core::{LanguageId, LspServerConfig};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Information,
    Hint,
}

impl From<Option<lsp_types::DiagnosticSeverity>> for DiagnosticSeverity {
    fn from(sev: Option<lsp_types::DiagnosticSeverity>) -> Self {
        match sev {
            Some(lsp_types::DiagnosticSeverity::ERROR) => Self::Error,
            Some(lsp_types::DiagnosticSeverity::WARNING) => Self::Warning,
            Some(lsp_types::DiagnosticSeverity::INFORMATION) => Self::Information,
            _ => Self::Hint,
        }
    }
}

/// Normalized diagnostic surfaced in the Problems panel and Inline Error Lens.
#[derive(Debug, Clone)]
pub struct DiagnosticEntry {
    pub path: PathBuf,
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspServerState {
    Idle,
    Starting(String),
    Ready(String),
    Unavailable(String),
}

#[derive(Debug, Clone)]
pub enum LspEvent {
    DiagnosticsUpdated {
        path: PathBuf,
        diagnostics: Vec<DiagnosticEntry>,
    },
    ServerStateChanged {
        language: LanguageId,
        state: LspServerState,
    },
}

/// Manages language server lifecycles per language and aggregates workspace diagnostics.
pub struct LspManager {
    workspace_root: PathBuf,
    configs: HashMap<LanguageId, LspServerConfig>,
    clients: Arc<RwLock<HashMap<LanguageId, Arc<LspClient>>>>,
    states: Arc<RwLock<HashMap<LanguageId, LspServerState>>>,
    diagnostics: Arc<RwLock<HashMap<PathBuf, Vec<DiagnosticEntry>>>>,
    event_tx: mpsc::UnboundedSender<LspEvent>,
}

impl LspManager {
    pub fn new(
        workspace_root: PathBuf,
        configs: HashMap<LanguageId, LspServerConfig>,
    ) -> (Self, mpsc::UnboundedReceiver<LspEvent>) {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        (
            Self {
                workspace_root,
                configs,
                clients: Arc::new(RwLock::new(HashMap::new())),
                states: Arc::new(RwLock::new(HashMap::new())),
                diagnostics: Arc::new(RwLock::new(HashMap::new())),
                event_tx,
            },
            event_rx,
        )
    }

    pub fn state_for(&self, language: LanguageId) -> LspServerState {
        self.states
            .read()
            .get(&language)
            .cloned()
            .unwrap_or(LspServerState::Idle)
    }

    pub fn diagnostics_for(&self, path: &Path) -> Vec<DiagnosticEntry> {
        self.diagnostics
            .read()
            .get(path)
            .cloned()
            .unwrap_or_default()
    }

    pub fn all_diagnostics(&self) -> Vec<DiagnosticEntry> {
        let guard = self.diagnostics.read();
        let mut all: Vec<DiagnosticEntry> = guard.values().flatten().cloned().collect();
        all.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then_with(|| a.line.cmp(&b.line))
                .then_with(|| a.col.cmp(&b.col))
        });
        all
    }

    pub fn diagnostic_counts(&self) -> (usize, usize) {
        let guard = self.diagnostics.read();
        let mut errors = 0;
        let mut warnings = 0;
        for d in guard.values().flatten() {
            match d.severity {
                DiagnosticSeverity::Error => errors += 1,
                DiagnosticSeverity::Warning => warnings += 1,
                _ => {}
            }
        }
        (errors, warnings)
    }

    /// Lazily spawn and initialize the configured language server for `language`.
    pub async fn ensure_server(&self, language: LanguageId) -> Option<Arc<LspClient>> {
        if let Some(existing) = self.clients.read().get(&language).cloned() {
            return Some(existing);
        }

        let config = self.configs.get(&language)?.clone();
        if !config.enabled {
            return None;
        }

        self.set_state(language, LspServerState::Starting(config.command.clone()));

        let (notif_tx, mut notif_rx) = mpsc::unbounded_channel::<IncomingNotification>();
        match LspClient::spawn(language, &config, &self.workspace_root, notif_tx).await {
            Ok(client) => {
                let client = Arc::new(client);
                self.clients.write().insert(language, Arc::clone(&client));
                self.set_state(language, LspServerState::Ready(config.command.clone()));

                let diagnostics_map = Arc::clone(&self.diagnostics);
                let event_tx = self.event_tx.clone();
                tokio::spawn(async move {
                    while let Some(notif) = notif_rx.recv().await {
                        if notif.method == "textDocument/publishDiagnostics" {
                            if let Ok(params) =
                                serde_json::from_value::<PublishDiagnosticsParams>(notif.params)
                            {
                                if let Ok(path) = uri_to_path(&params.uri) {
                                    let entries: Vec<DiagnosticEntry> = params
                                        .diagnostics
                                        .into_iter()
                                        .map(|d| DiagnosticEntry {
                                            path: path.clone(),
                                            line: d.range.start.line,
                                            col: d.range.start.character,
                                            end_line: d.range.end.line,
                                            end_col: d.range.end.character,
                                            severity: DiagnosticSeverity::from(d.severity),
                                            message: d.message,
                                            source: d.source,
                                        })
                                        .collect();
                                    diagnostics_map.write().insert(path.clone(), entries.clone());
                                    let _ = event_tx.send(LspEvent::DiagnosticsUpdated {
                                        path,
                                        diagnostics: entries,
                                    });
                                }
                            }
                        }
                    }
                });

                Some(client)
            }
            Err(err) => {
                tracing::warn!("LSP server `{}` unavailable: {err}", config.command);
                self.set_state(
                    language,
                    LspServerState::Unavailable(format!("{} not found", config.command)),
                );
                None
            }
        }
    }

    fn set_state(&self, language: LanguageId, state: LspServerState) {
        self.states.write().insert(language, state.clone());
        let _ = self
            .event_tx
            .send(LspEvent::ServerStateChanged { language, state });
    }

    pub async fn notify_did_open(&self, language: LanguageId, path: &Path, version: i32, text: String) {
        if let Some(client) = self.ensure_server(language).await {
            let _ = client.did_open(path, version, text);
        }
    }

    pub async fn notify_did_change(&self, language: LanguageId, path: &Path, version: i32, text: String) {
        if let Some(client) = self.clients.read().get(&language).cloned() {
            let _ = client.did_change(path, version, text);
        }
    }

    pub async fn notify_did_save(&self, language: LanguageId, path: &Path, text: String) {
        if let Some(client) = self.clients.read().get(&language).cloned() {
            let _ = client.did_save(path, Some(text));
        }
    }

    pub async fn completion(
        &self,
        language: LanguageId,
        path: &Path,
        line: u32,
        col: u32,
    ) -> Result<Vec<CompletionItem>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(Vec::new());
        };
        client.completion(path, line, col).await
    }

    pub async fn hover(
        &self,
        language: LanguageId,
        path: &Path,
        line: u32,
        col: u32,
    ) -> Result<Option<String>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(None);
        };
        client.hover(path, line, col).await
    }

    pub async fn signature_help(
        &self,
        language: LanguageId,
        path: &Path,
        line: u32,
        col: u32,
    ) -> Result<Option<SignatureHint>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(None);
        };
        client.signature_help(path, line, col).await
    }

    pub async fn goto_definition(
        &self,
        language: LanguageId,
        path: &Path,
        line: u32,
        col: u32,
    ) -> Result<Vec<Location>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(Vec::new());
        };
        client.goto_definition(path, line, col).await
    }

    pub async fn rename(
        &self,
        language: LanguageId,
        path: &Path,
        line: u32,
        col: u32,
        new_name: String,
    ) -> Result<Option<WorkspaceEdit>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(None);
        };
        client.rename(path, line, col, new_name).await
    }

    pub async fn format_document(
        &self,
        language: LanguageId,
        path: &Path,
        tab_size: u32,
        insert_spaces: bool,
    ) -> Result<Vec<TextEdit>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(Vec::new());
        };
        client.format_document(path, tab_size, insert_spaces).await
    }

    pub async fn references(
        &self,
        language: LanguageId,
        path: &Path,
        line: u32,
        col: u32,
    ) -> Result<Vec<ReferenceLocation>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(Vec::new());
        };
        client.references(path, line, col).await
    }

    pub async fn code_actions(
        &self,
        language: LanguageId,
        path: &Path,
        line: u32,
        col: u32,
    ) -> Result<Vec<CodeActionItem>> {
        let Some(client) = self.ensure_server(language).await else {
            return Ok(Vec::new());
        };
        client.code_actions(path, line, col).await
    }
}
