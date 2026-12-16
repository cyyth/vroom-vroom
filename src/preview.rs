//! Folder previews, loaded on a background thread.
//!
//! The UI sends the highlighted directory on every selection change; the
//! worker always skips to the most recent request, so rapid scrolling never
//! queues up stale `read_dir` calls.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};

/// Maximum entries listed per preview (the total count is still exact).
pub const MAX_ENTRIES: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preview {
    pub path: PathBuf,
    /// Sub-directory names, sorted.
    pub dirs: Vec<String>,
    /// File (and other non-directory) names, sorted.
    pub files: Vec<String>,
    pub total_dirs: usize,
    pub total_files: usize,
    pub error: Option<String>,
}

/// Read the immediate contents of `path`: directories first, then files,
/// each sorted case-insensitively.
pub fn read_preview(path: &Path) -> Preview {
    let mut p = Preview {
        path: path.to_path_buf(),
        ..Preview::default()
    };
    let entries = match fs::read_dir(path) {
        Ok(e) => e,
        Err(e) => {
            p.error = Some(e.to_string());
            return p;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // `metadata` follows symlinks, so links to directories count as dirs.
        let is_dir = entry
            .file_type()
            .map(|t| t.is_dir() || (t.is_symlink() && entry.path().is_dir()))
            .unwrap_or(false);
        if is_dir {
            p.total_dirs += 1;
            if p.dirs.len() < MAX_ENTRIES {
                p.dirs.push(name);
            }
        } else {
            p.total_files += 1;
            if p.files.len() < MAX_ENTRIES {
                p.files.push(name);
            }
        }
    }
    let by_name = |a: &String, b: &String| {
        a.to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b))
    };
    p.dirs.sort_by(by_name);
    p.files.sort_by(by_name);
    p
}

/// Handle to the background preview loader.
pub struct PreviewWorker {
    tx: Sender<PathBuf>,
    pub rx: Receiver<Preview>,
}

impl PreviewWorker {
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = unbounded::<PathBuf>();
        let (res_tx, res_rx) = unbounded();
        thread::Builder::new()
            .name("vv-preview".into())
            .spawn(move || {
                while let Ok(mut path) = req_rx.recv() {
                    // Coalesce: only the latest pending request matters.
                    while let Ok(newer) = req_rx.try_recv() {
                        path = newer;
                    }
                    if res_tx.send(read_preview(&path)).is_err() {
                        break;
                    }
                }
            })
            .expect("failed to spawn preview thread");
        Self {
            tx: req_tx,
            rx: res_rx,
        }
    }

    pub fn request(&self, path: PathBuf) {
        let _ = self.tx.send(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirs_first_sorted() {
        let d = tempfile::tempdir().unwrap();
        for dir in ["beta", "Alpha"] {
            fs::create_dir(d.path().join(dir)).unwrap();
        }
        for file in ["zeta.txt", "a.txt"] {
            fs::write(d.path().join(file), "").unwrap();
        }
        let p = read_preview(d.path());
        assert_eq!(p.dirs, ["Alpha", "beta"]);
        assert_eq!(p.files, ["a.txt", "zeta.txt"]);
        assert_eq!((p.total_dirs, p.total_files), (2, 2));
        assert!(p.error.is_none());
    }

    #[test]
    fn missing_dir_reports_error() {
        let p = read_preview(Path::new("/definitely/not/here"));
        assert!(p.error.is_some());
    }

    #[test]
    fn worker_returns_latest() {
        let d = tempfile::tempdir().unwrap();
        let w = PreviewWorker::spawn();
        w.request(d.path().to_path_buf());
        let p =
            w.rx.recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        assert_eq!(p.path, d.path());
    }
}
