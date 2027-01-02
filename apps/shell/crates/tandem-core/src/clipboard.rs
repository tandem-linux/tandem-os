//! Wayland clipboard history and persistence helper.
//!
//! Works alongside `tandem-compositor`'s native `ext-data-control-v1` /
//! `zwlr-data-control-v1` protocols so copied text remains accessible even after
//! the originating window closes.

use std::{
    collections::VecDeque,
    io::Write,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const MAX_HISTORY: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardItem {
    pub id: u64,
    pub text: String,
    pub preview: String,
}

#[derive(Clone)]
pub struct ClipboardHistory {
    inner: Arc<Mutex<ClipboardState>>,
}

#[derive(Default)]
struct ClipboardState {
    next_id: u64,
    items: VecDeque<ClipboardItem>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardHistory {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(ClipboardState::default())),
        }
    }

    pub fn push(&self, text: String) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.len() > 64 * 1024 {
            return false;
        }
        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        if guard.items.front().is_some_and(|f| f.text == text) {
            return false;
        }
        guard.items.retain(|item| item.text != text);
        guard.next_id += 1;
        let id = guard.next_id;
        let single_line: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
        let preview = if single_line.chars().count() > 72 {
            let cut: String = single_line.chars().take(71).collect();
            format!("{cut}…")
        } else {
            single_line
        };
        guard.items.push_front(ClipboardItem { id, text, preview });
        while guard.items.len() > MAX_HISTORY {
            guard.items.pop_back();
        }
        true
    }

    pub fn snapshot(&self) -> Vec<ClipboardItem> {
        self.inner
            .lock()
            .map(|g| g.items.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.items.clear();
        }
    }

    /// Background watcher polling `wl-paste --no-newline` if installed.
    /// Keeps clipboard content alive via `wl-copy` when an app exits and drops
    /// its own selection offer.
    pub fn spawn_wayland_watcher(&self) {
        let store = self.clone();
        let _ = thread::Builder::new()
            .name("tandem-clipboard".into())
            .spawn(move || {
                let mut last_seen = String::new();
                loop {
                    if let Some(current) = read_wayland_clipboard() {
                        if !current.is_empty() && current != last_seen {
                            last_seen = current.clone();
                            store.push(current);
                        }
                    } else if !last_seen.is_empty() {
                        // Originating app closed and dropped the Wayland selection:
                        // persist the last copied snippet so paste continues to work.
                        let _ = write_wayland_clipboard(&last_seen);
                    }
                    thread::sleep(Duration::from_millis(1200));
                }
            });
    }
}

pub fn read_wayland_clipboard() -> Option<String> {
    let out = Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/plain"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

pub fn write_wayland_clipboard(text: &str) -> Result<(), String> {
    let mut child = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy 不可用: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("写入剪贴板失败: {e}"))?;
    }
    let _ = child.wait();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_and_bounds_clipboard_history() {
        let hist = ClipboardHistory::new();
        assert!(!hist.push("   ".into()));
        assert!(hist.push("hello world".into()));
        assert!(!hist.push("hello world".into()));
        assert!(hist.push("second\n   line".into()));
        let items = hist.snapshot();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].preview, "second line");
        assert_eq!(items[1].text, "hello world");
    }
}
