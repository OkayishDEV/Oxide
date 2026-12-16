use crate::screen::TerminalScreen;
use anyhow::{Context, Result};
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::watch;

/// Interactive cross-platform PTY session backed by `portable-pty` and `vte`.
pub struct TerminalSession {
    pub screen: Arc<Mutex<TerminalScreen>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Arc<Mutex<Box<dyn MasterPty + Send>>>,
    pub revision_rx: watch::Receiver<u64>,
}

impl TerminalSession {
    pub fn spawn(
        cwd: &Path,
        shell_override: Option<&str>,
        rows: u16,
        cols: u16,
        scrollback: usize,
    ) -> Result<Self> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("failed to open native PTY")?;

        let shell = shell_override
            .map(ToOwned::to_owned)
            .unwrap_or_else(default_shell);

        let mut cmd = CommandBuilder::new(&shell);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");

        let _child = pair
            .slave
            .spawn_command(cmd)
            .with_context(|| format!("failed to spawn shell `{shell}`"))?;

        let mut reader = pair
            .master
            .try_clone_reader()
            .context("failed to clone PTY reader")?;
        let writer = pair
            .master
            .take_writer()
            .context("failed to take PTY writer")?;

        let screen = Arc::new(Mutex::new(TerminalScreen::new(
            rows as usize,
            cols as usize,
            scrollback,
        )));
        let (rev_tx, rev_rx) = watch::channel(0u64);

        let screen_bg = Arc::clone(&screen);
        std::thread::Builder::new()
            .name("oxide-pty-reader".into())
            .spawn(move || {
                let mut parser = vte::Parser::new();
                let mut buf = [0u8; 4096];
                let mut rev = 0u64;
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            {
                                let mut guard = screen_bg.lock();
                                parser.advance(&mut *guard, &buf[..n]);
                            }
                            rev = rev.wrapping_add(1);
                            let _ = rev_tx.send(rev);
                        }
                    }
                }
            })?;

        Ok(Self {
            screen,
            writer: Arc::new(Mutex::new(writer)),
            master: Arc::new(Mutex::new(pair.master)),
            revision_rx: rev_rx,
        })
    }

    pub fn write_bytes(&self, data: &[u8]) -> Result<()> {
        let mut writer = self.writer.lock();
        writer.write_all(data)?;
        writer.flush()?;
        Ok(())
    }

    pub fn write_str(&self, text: &str) -> Result<()> {
        self.write_bytes(text.as_bytes())
    }

    pub fn resize(&self, rows: u16, cols: u16) -> Result<()> {
        self.master.lock().resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })?;
        self.screen.lock().resize(rows as usize, cols as usize);
        Ok(())
    }
}

fn default_shell() -> String {
    #[cfg(target_os = "windows")]
    {
        std::env::var("COMSPEC").unwrap_or_else(|_| "powershell.exe".into())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
    }
}
