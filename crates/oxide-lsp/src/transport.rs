use anyhow::{Context, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Serialize)]
struct RpcRequest<'a> {
    jsonrpc: &'static str,
    id: i64,
    method: &'a str,
    params: Value,
}

#[derive(Debug, Serialize)]
struct RpcNotification<'a> {
    jsonrpc: &'static str,
    method: &'a str,
    params: Value,
}

#[derive(Debug, Deserialize)]
struct RpcMessage {
    id: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
    result: Option<Value>,
    error: Option<RpcError>,
}

#[derive(Debug, Deserialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct IncomingNotification {
    pub method: String,
    pub params: Value,
}

/// Async JSON-RPC 2.0 transport framed with `Content-Length` headers over stdio.
pub struct JsonRpcTransport {
    next_id: AtomicI64,
    outbound_tx: mpsc::UnboundedSender<String>,
    pending: Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value>>>>>,
    _child: Arc<tokio::sync::Mutex<Child>>,
}

impl JsonRpcTransport {
    pub fn start(
        mut child: Child,
        notification_tx: mpsc::UnboundedSender<IncomingNotification>,
    ) -> Result<Self> {
        let stdin = child
            .stdin
            .take()
            .context("language server stdin unavailable")?;
        let stdout = child
            .stdout
            .take()
            .context("language server stdout unavailable")?;

        let (outbound_tx, outbound_rx) = mpsc::unbounded_channel::<String>();
        let pending: Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value>>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        tokio::spawn(writer_loop(stdin, outbound_rx));
        tokio::spawn(reader_loop(
            stdout,
            Arc::clone(&pending),
            outbound_tx.clone(),
            notification_tx,
        ));

        Ok(Self {
            next_id: AtomicI64::new(1),
            outbound_tx,
            pending,
            _child: Arc::new(tokio::sync::Mutex::new(child)),
        })
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = RpcRequest {
            jsonrpc: "2.0",
            id,
            method,
            params,
        };
        let body = serde_json::to_string(&req)?;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        self.outbound_tx
            .send(body)
            .map_err(|_| anyhow::anyhow!("LSP writer task closed"))?;
        rx.await
            .map_err(|_| anyhow::anyhow!("LSP server closed before responding to {method}"))?
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<()> {
        let notif = RpcNotification {
            jsonrpc: "2.0",
            method,
            params,
        };
        let body = serde_json::to_string(&notif)?;
        self.outbound_tx
            .send(body)
            .map_err(|_| anyhow::anyhow!("LSP writer task closed"))?;
        Ok(())
    }
}

async fn writer_loop(mut stdin: ChildStdin, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(body) = rx.recv().await {
        let header = format!("Content-Length: {}\r\n\r\n", body.len());
        if stdin.write_all(header.as_bytes()).await.is_err() {
            break;
        }
        if stdin.write_all(body.as_bytes()).await.is_err() {
            break;
        }
        if stdin.flush().await.is_err() {
            break;
        }
    }
}

async fn reader_loop(
    stdout: ChildStdout,
    pending: Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value>>>>>,
    outbound_tx: mpsc::UnboundedSender<String>,
    notification_tx: mpsc::UnboundedSender<IncomingNotification>,
) {
    let mut reader = BufReader::new(stdout);
    let mut header_line = String::new();

    loop {
        let mut content_length: Option<usize> = None;
        loop {
            header_line.clear();
            match reader.read_line(&mut header_line).await {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let trimmed = header_line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some(val) = trimmed.strip_prefix("Content-Length:") {
                content_length = val.trim().parse::<usize>().ok();
            }
        }

        let Some(len) = content_length else {
            continue;
        };
        let mut buf = vec![0u8; len];
        if reader.read_exact(&mut buf).await.is_err() {
            return;
        }

        let Ok(msg) = serde_json::from_slice::<RpcMessage>(&buf) else {
            continue;
        };

        // Server-to-client request: acknowledge with null result so server never blocks.
        if let (Some(id), Some(method)) = (&msg.id, &msg.method) {
            tracing::debug!("LSP server request: {method}");
            let ack = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": Value::Null
            });
            let _ = outbound_tx.send(ack.to_string());
            continue;
        }

        // Response to a client request
        if let Some(id_val) = msg.id {
            if let Some(id) = id_val.as_i64() {
                if let Some(tx) = pending.lock().remove(&id) {
                    if let Some(err) = msg.error {
                        let _ = tx.send(Err(anyhow::anyhow!(
                            "LSP error {}: {}",
                            err.code,
                            err.message
                        )));
                    } else {
                        let _ = tx.send(Ok(msg.result.unwrap_or(Value::Null)));
                    }
                }
            }
            continue;
        }

        // Server notification (e.g. textDocument/publishDiagnostics)
        if let Some(method) = msg.method {
            let _ = notification_tx.send(IncomingNotification {
                method,
                params: msg.params.unwrap_or(Value::Null),
            });
        }
    }
}
