use crate::transport::{IncomingNotification, JsonRpcTransport};
use anyhow::{Context, Result};
use lsp_types::{
    ClientCapabilities, CodeActionContext, CodeActionOrCommand, CodeActionParams,
    CompletionClientCapabilities, CompletionItem, CompletionItemCapability, CompletionParams,
    CompletionResponse, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, DidSaveTextDocumentParams, DocumentFormattingParams,
    FormattingOptions, GotoDefinitionParams, GotoDefinitionResponse, Hover,
    HoverClientCapabilities, HoverParams, InitializeParams, InitializeResult, InitializedParams,
    Location, MarkupKind, Position, PublishDiagnosticsClientCapabilities, Range as LspRange,
    ReferenceContext, ReferenceParams, RenameParams, SignatureHelp,
    SignatureHelpClientCapabilities, SignatureHelpParams, SignatureInformationSettings,
    TextDocumentClientCapabilities, TextDocumentContentChangeEvent, TextDocumentIdentifier,
    TextDocumentItem, TextDocumentPositionParams, TextEdit, Uri, VersionedTextDocumentIdentifier,
    WorkspaceEdit, WorkspaceFolder,
};
use oxide_core::{LanguageId, LspServerConfig};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::str::FromStr;
use tokio::process::Command;
use tokio::sync::mpsc;

/// Convert a local filesystem path into an `lsp_types::Uri` (via `url::Url` for cross-platform safety).
pub fn path_to_uri(path: &Path) -> Result<Uri> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let url = url::Url::from_file_path(&abs)
        .map_err(|_| anyhow::anyhow!("Cannot convert path to file URI: {}", abs.display()))?;
    Uri::from_str(url.as_str()).context("failed to parse lsp_types::Uri")
}

/// Convert an `lsp_types::Uri` back to a local filesystem path.
pub fn uri_to_path(uri: &Uri) -> Result<PathBuf> {
    let parsed = url::Url::parse(uri.as_str())?;
    parsed
        .to_file_path()
        .map_err(|_| anyhow::anyhow!("URI is not a file path: {}", uri.as_str()))
}

/// Normalized signature help hint displayed while typing function arguments.
#[derive(Debug, Clone)]
pub struct SignatureHint {
    pub label: String,
    pub documentation: Option<String>,
}

/// Normalized LSP Code Action / Quick Fix item.
#[derive(Debug, Clone)]
pub struct CodeActionItem {
    pub title: String,
    pub kind: Option<String>,
    pub edit: Option<WorkspaceEdit>,
}

/// Normalized Reference location returned by `textDocument/references`.
#[derive(Debug, Clone)]
pub struct ReferenceLocation {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
}

/// Generic asynchronous Language Server Protocol client for a single language server process.
pub struct LspClient {
    language: LanguageId,
    transport: JsonRpcTransport,
    pub server_capabilities: lsp_types::ServerCapabilities,
}

impl LspClient {
    pub async fn spawn(
        language: LanguageId,
        config: &LspServerConfig,
        workspace_root: &Path,
        notification_tx: mpsc::UnboundedSender<IncomingNotification>,
    ) -> Result<Self> {
        let mut cmd = Command::new(&config.command);
        cmd.args(&config.args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (k, v) in &config.env {
            cmd.env(k, v);
        }

        let child = cmd
            .spawn()
            .with_context(|| format!("failed to spawn LSP server `{}`", config.command))?;
        let transport = JsonRpcTransport::start(child, notification_tx)?;

        let root_uri = path_to_uri(workspace_root)?;
        let folder_name = workspace_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace")
            .to_string();

        #[allow(deprecated)]
        let init_params = InitializeParams {
            process_id: Some(std::process::id()),
            workspace_folders: Some(vec![WorkspaceFolder {
                uri: root_uri,
                name: folder_name,
            }]),
            capabilities: ClientCapabilities {
                text_document: Some(TextDocumentClientCapabilities {
                    completion: Some(CompletionClientCapabilities {
                        completion_item: Some(CompletionItemCapability {
                            snippet_support: Some(true),
                            documentation_format: Some(vec![
                                MarkupKind::PlainText,
                                MarkupKind::Markdown,
                            ]),
                            deprecated_support: Some(true),
                            preselect_support: Some(true),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    hover: Some(HoverClientCapabilities {
                        content_format: Some(vec![MarkupKind::PlainText, MarkupKind::Markdown]),
                        ..Default::default()
                    }),
                    signature_help: Some(SignatureHelpClientCapabilities {
                        signature_information: Some(SignatureInformationSettings {
                            documentation_format: Some(vec![
                                MarkupKind::PlainText,
                                MarkupKind::Markdown,
                            ]),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    publish_diagnostics: Some(PublishDiagnosticsClientCapabilities {
                        related_information: Some(true),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            },
            initialization_options: config.initialization_options.clone(),
            ..Default::default()
        };

        let raw_result = transport
            .request("initialize", serde_json::to_value(init_params)?)
            .await?;
        let init_result: InitializeResult = serde_json::from_value(raw_result)?;
        transport.notify(
            "initialized",
            serde_json::to_value(InitializedParams {})?,
        )?;

        Ok(Self {
            language,
            transport,
            server_capabilities: init_result.capabilities,
        })
    }

    pub fn language(&self) -> LanguageId {
        self.language
    }

    pub fn did_open(&self, path: &Path, version: i32, text: String) -> Result<()> {
        let params = DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: path_to_uri(path)?,
                language_id: self.language.lsp_id().to_string(),
                version,
                text,
            },
        };
        self.transport
            .notify("textDocument/didOpen", serde_json::to_value(params)?)
    }

    pub fn did_change(&self, path: &Path, version: i32, full_text: String) -> Result<()> {
        let params = DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                uri: path_to_uri(path)?,
                version,
            },
            content_changes: vec![TextDocumentContentChangeEvent {
                range: None,
                range_length: None,
                text: full_text,
            }],
        };
        self.transport
            .notify("textDocument/didChange", serde_json::to_value(params)?)
    }

    pub fn did_save(&self, path: &Path, text: Option<String>) -> Result<()> {
        let params = DidSaveTextDocumentParams {
            text_document: TextDocumentIdentifier {
                uri: path_to_uri(path)?,
            },
            text,
        };
        self.transport
            .notify("textDocument/didSave", serde_json::to_value(params)?)
    }

    pub fn did_close(&self, path: &Path) -> Result<()> {
        let params = DidCloseTextDocumentParams {
            text_document: TextDocumentIdentifier {
                uri: path_to_uri(path)?,
            },
        };
        self.transport
            .notify("textDocument/didClose", serde_json::to_value(params)?)
    }

    pub async fn completion(&self, path: &Path, line: u32, character: u32) -> Result<Vec<CompletionItem>> {
        let params = CompletionParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: path_to_uri(path)?,
                },
                position: Position { line, character },
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        };
        let val = self
            .transport
            .request("textDocument/completion", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        let response: CompletionResponse = serde_json::from_value(val)?;
        Ok(match response {
            CompletionResponse::Array(items) => items,
            CompletionResponse::List(list) => list.items,
        })
    }

    pub async fn hover(&self, path: &Path, line: u32, character: u32) -> Result<Option<String>> {
        let params = HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: path_to_uri(path)?,
                },
                position: Position { line, character },
            },
            work_done_progress_params: Default::default(),
        };
        let val = self
            .transport
            .request("textDocument/hover", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(None);
        }
        let hover: Hover = serde_json::from_value(val)?;
        Ok(Some(extract_hover_text(&hover)))
    }

    pub async fn signature_help(
        &self,
        path: &Path,
        line: u32,
        character: u32,
    ) -> Result<Option<SignatureHint>> {
        let params = SignatureHelpParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: path_to_uri(path)?,
                },
                position: Position { line, character },
            },
            work_done_progress_params: Default::default(),
            context: None,
        };
        let val = self
            .transport
            .request("textDocument/signatureHelp", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(None);
        }
        let help: SignatureHelp = serde_json::from_value(val)?;
        let active_idx = help.active_signature.unwrap_or(0) as usize;
        let Some(sig) = help
            .signatures
            .get(active_idx)
            .or_else(|| help.signatures.first())
        else {
            return Ok(None);
        };
        let documentation = sig.documentation.as_ref().map(|doc| match doc {
            lsp_types::Documentation::String(s) => s.clone(),
            lsp_types::Documentation::MarkupContent(m) => m.value.clone(),
        });
        Ok(Some(SignatureHint {
            label: sig.label.clone(),
            documentation,
        }))
    }

    pub async fn goto_definition(
        &self,
        path: &Path,
        line: u32,
        character: u32,
    ) -> Result<Vec<Location>> {
        let params = GotoDefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: path_to_uri(path)?,
                },
                position: Position { line, character },
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let val = self
            .transport
            .request("textDocument/definition", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        let resp: GotoDefinitionResponse = serde_json::from_value(val)?;
        Ok(match resp {
            GotoDefinitionResponse::Scalar(loc) => vec![loc],
            GotoDefinitionResponse::Array(locs) => locs,
            GotoDefinitionResponse::Link(links) => links
                .into_iter()
                .map(|l| Location {
                    uri: l.target_uri,
                    range: l.target_selection_range,
                })
                .collect(),
        })
    }

    pub async fn rename(
        &self,
        path: &Path,
        line: u32,
        character: u32,
        new_name: String,
    ) -> Result<Option<WorkspaceEdit>> {
        let params = RenameParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: path_to_uri(path)?,
                },
                position: Position { line, character },
            },
            new_name,
            work_done_progress_params: Default::default(),
        };
        let val = self
            .transport
            .request("textDocument/rename", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_value(val)?))
    }

    pub async fn format_document(
        &self,
        path: &Path,
        tab_size: u32,
        insert_spaces: bool,
    ) -> Result<Vec<TextEdit>> {
        let params = DocumentFormattingParams {
            text_document: TextDocumentIdentifier {
                uri: path_to_uri(path)?,
            },
            options: FormattingOptions {
                tab_size,
                insert_spaces,
                ..Default::default()
            },
            work_done_progress_params: Default::default(),
        };
        let val = self
            .transport
            .request("textDocument/formatting", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_value(val)?)
    }

    pub async fn references(
        &self,
        path: &Path,
        line: u32,
        character: u32,
    ) -> Result<Vec<ReferenceLocation>> {
        let params = ReferenceParams {
            text_document_position: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier {
                    uri: path_to_uri(path)?,
                },
                position: Position { line, character },
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        };
        let val = self
            .transport
            .request("textDocument/references", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        let locs: Vec<Location> = serde_json::from_value(val)?;
        Ok(locs
            .into_iter()
            .filter_map(|loc| {
                let p = uri_to_path(&loc.uri).ok()?;
                Some(ReferenceLocation {
                    path: p,
                    line: loc.range.start.line as usize,
                    col: loc.range.start.character as usize,
                })
            })
            .collect())
    }

    pub async fn code_actions(
        &self,
        path: &Path,
        line: u32,
        character: u32,
    ) -> Result<Vec<CodeActionItem>> {
        let pos = Position { line, character };
        let params = CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: path_to_uri(path)?,
            },
            range: LspRange {
                start: pos,
                end: pos,
            },
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: None,
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        };
        let val = self
            .transport
            .request("textDocument/codeAction", serde_json::to_value(params)?)
            .await?;
        if val.is_null() {
            return Ok(Vec::new());
        }
        let raw: Vec<CodeActionOrCommand> = serde_json::from_value(val)?;
        Ok(raw
            .into_iter()
            .filter_map(|entry| match entry {
                CodeActionOrCommand::CodeAction(ca) => Some(CodeActionItem {
                    title: ca.title,
                    kind: ca.kind.map(|k| k.as_str().to_string()),
                    edit: ca.edit,
                }),
                CodeActionOrCommand::Command(cmd) => Some(CodeActionItem {
                    title: cmd.title,
                    kind: Some("command".into()),
                    edit: None,
                }),
            })
            .collect())
    }

    pub async fn shutdown(&self) -> Result<()> {
        let _ = self.transport.request("shutdown", serde_json::Value::Null).await;
        let _ = self.transport.notify("exit", serde_json::Value::Null);
        Ok(())
    }
}

fn extract_hover_text(hover: &Hover) -> String {
    match &hover.contents {
        lsp_types::HoverContents::Scalar(ms) => marked_string_text(ms),
        lsp_types::HoverContents::Array(arr) => arr
            .iter()
            .map(marked_string_text)
            .collect::<Vec<_>>()
            .join("\n\n"),
        lsp_types::HoverContents::Markup(m) => m.value.clone(),
    }
}

fn marked_string_text(ms: &lsp_types::MarkedString) -> String {
    match ms {
        lsp_types::MarkedString::String(s) => s.clone(),
        lsp_types::MarkedString::LanguageString(ls) => ls.value.clone(),
    }
}
