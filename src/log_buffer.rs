//! In-app log ring buffer. Tee tracing's fmt writer into this + stderr.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing_subscriber::fmt::MakeWriter;

const DEFAULT_CAP: usize = 2000;

#[derive(Clone)]
pub struct LogBuffer {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    lines: VecDeque<String>,
    cap: usize,
    generation: u64,
    file: Option<File>,
    path: Option<PathBuf>,
}

impl LogBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                lines: VecDeque::with_capacity(cap.min(DEFAULT_CAP)),
                cap: cap.max(100),
                generation: 0,
                file: None,
                path: None,
            })),
        }
    }

    fn push_line(&self, line: String) {
        if line.is_empty() {
            return;
        }
        if let Ok(mut g) = self.inner.lock() {
            if g.lines.len() >= g.cap {
                g.lines.pop_front();
            }
            g.lines.push_back(line.clone());
            g.generation = g.generation.wrapping_add(1);
            if let Some(file) = g.file.as_mut() {
                let _ = writeln!(file, "{line}");
                let _ = file.flush();
            }
        }
    }

    /// Append tracing lines to `path` (typically `citadel.log` next to cameras.toml).
    pub fn attach_file(&self, path: impl AsRef<Path>) {
        let path = path.as_ref();
        rotate_log_if_large(path);
        match OpenOptions::new().create(true).append(true).open(path) {
            Ok(file) => {
                if let Ok(mut g) = self.inner.lock() {
                    g.file = Some(file);
                    g.path = Some(path.to_path_buf());
                }
            }
            Err(err) => {
                let _ = writeln!(
                    io::stderr(),
                    "could not open log file {}: {err}",
                    path.display()
                );
            }
        }
    }

    pub fn detach_file(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.file = None;
            g.path = None;
        }
    }

    pub fn file_logging(&self) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|g| g.file.is_some())
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.lines.clear();
            g.generation = g.generation.wrapping_add(1);
        }
    }

    pub fn snapshot(&self) -> (u64, Vec<String>) {
        let Ok(g) = self.inner.lock() else {
            return (0, Vec::new());
        };
        (g.generation, g.lines.iter().cloned().collect())
    }

    pub fn make_writer(&self) -> BufferMakeWriter {
        BufferMakeWriter {
            buffer: self.clone(),
        }
    }
}

#[derive(Clone)]
pub struct BufferMakeWriter {
    buffer: LogBuffer,
}

impl<'a> MakeWriter<'a> for BufferMakeWriter {
    type Writer = BufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        BufferWriter {
            buffer: self.buffer.clone(),
            pending: String::new(),
        }
    }
}

pub struct BufferWriter {
    buffer: LogBuffer,
    pending: String,
}

impl Write for BufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // Keep stderr for terminals / `cargo run`; GUI subsystem hides the console window.
        let _ = io::stderr().write_all(buf);

        let text = String::from_utf8_lossy(buf);
        for ch in text.chars() {
            if ch == '\n' {
                let line = std::mem::take(&mut self.pending);
                self.buffer
                    .push_line(line.trim_end_matches('\r').to_string());
            } else {
                self.pending.push(ch);
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

const LOG_ROTATE_BYTES: u64 = 2 * 1024 * 1024;

fn rotate_log_if_large(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.len() < LOG_ROTATE_BYTES {
        return;
    }
    let backup = path.with_extension("log.1");
    let _ = std::fs::remove_file(&backup);
    let _ = std::fs::rename(path, backup);
}
