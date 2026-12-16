//! Parallel directory discovery with `fd` semantics, built on the `ignore`
//! crate (the walker behind `fd` and `ripgrep`).
//!
//! Results are streamed in batches over a `crossbeam-channel` so the UI can
//! show directories while the scan is still running.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};
use ignore::{DirEntry, ParallelVisitor, ParallelVisitorBuilder, WalkBuilder, WalkState};

const BATCH_SIZE: usize = 512;

/// Messages produced by a running scan.
#[derive(Debug)]
pub enum WalkEvent {
    /// Directories relative to the root, `/`-separated.
    Batch(Vec<String>),
    /// The scan finished without being cancelled.
    Done,
}

/// Handle to a background scan. Dropping it cancels the scan.
pub struct Scan {
    pub rx: Receiver<WalkEvent>,
    cancel: Arc<AtomicBool>,
}

impl Scan {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Start scanning `root` on background threads.
pub fn spawn(root: PathBuf, all: bool) -> Scan {
    let (tx, rx) = unbounded();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancel);
    thread::Builder::new()
        .name("vv-walker".into())
        .spawn(move || {
            walk(&root, all, &tx, &flag);
            if !flag.load(Ordering::Relaxed) {
                let _ = tx.send(WalkEvent::Done);
            }
        })
        .expect("failed to spawn walker thread");
    Scan { rx, cancel }
}

/// Scan `root` synchronously and return every directory, sorted.
pub fn scan(root: &Path, all: bool) -> Vec<String> {
    let (tx, rx) = unbounded();
    walk(root, all, &tx, &AtomicBool::new(false));
    drop(tx);
    let mut dirs: Vec<String> = rx
        .into_iter()
        .flat_map(|ev| match ev {
            WalkEvent::Batch(b) => b,
            WalkEvent::Done => Vec::new(),
        })
        .collect();
    sort_dirs(&mut dirs);
    dirs
}

/// Canonical display order: shallow directories first, then alphabetical.
pub fn sort_dirs(dirs: &mut [String]) {
    dirs.sort_unstable_by(|a, b| {
        let da = a.bytes().filter(|&c| c == b'/').count();
        let db = b.bytes().filter(|&c| c == b'/').count();
        da.cmp(&db).then_with(|| a.cmp(b))
    });
}

fn builder(root: &Path, all: bool) -> WalkBuilder {
    let mut b = WalkBuilder::new(root);
    let threads = thread::available_parallelism().map_or(4, |n| n.get().min(12));
    b.threads(threads)
        .follow_links(false)
        .same_file_system(false)
        .hidden(!all)
        .ignore(!all)
        .git_ignore(!all)
        .git_global(!all)
        .git_exclude(!all)
        .parents(!all);
    if !all {
        b.add_custom_ignore_filename(".fdignore");
    }
    b
}

fn walk(root: &Path, all: bool, tx: &Sender<WalkEvent>, cancel: &AtomicBool) {
    let mut visitors = Builder { root, tx, cancel };
    builder(root, all).build_parallel().visit(&mut visitors);
}

struct Builder<'a> {
    root: &'a Path,
    tx: &'a Sender<WalkEvent>,
    cancel: &'a AtomicBool,
}

impl<'s> ParallelVisitorBuilder<'s> for Builder<'s> {
    fn build(&mut self) -> Box<dyn ParallelVisitor + 's> {
        Box::new(Visitor {
            root: self.root,
            tx: self.tx.clone(),
            cancel: self.cancel,
            batch: Vec::with_capacity(BATCH_SIZE),
        })
    }
}

struct Visitor<'a> {
    root: &'a Path,
    tx: Sender<WalkEvent>,
    cancel: &'a AtomicBool,
    batch: Vec<String>,
}

impl Visitor<'_> {
    fn flush(&mut self) -> bool {
        if self.batch.is_empty() {
            return true;
        }
        let batch = std::mem::replace(&mut self.batch, Vec::with_capacity(BATCH_SIZE));
        self.tx.send(WalkEvent::Batch(batch)).is_ok()
    }
}

impl ParallelVisitor for Visitor<'_> {
    fn visit(&mut self, entry: Result<DirEntry, ignore::Error>) -> WalkState {
        if self.cancel.load(Ordering::Relaxed) {
            return WalkState::Quit;
        }
        let Ok(entry) = entry else {
            return WalkState::Continue;
        };
        if entry.depth() == 0 || !entry.file_type().is_some_and(|t| t.is_dir()) {
            return WalkState::Continue;
        }
        let Ok(rel) = entry.path().strip_prefix(self.root) else {
            return WalkState::Continue;
        };
        // Non-UTF-8 paths cannot be matched or printed reliably; skip them.
        if let Some(rel) = rel.to_str() {
            self.batch.push(rel.to_owned());
            if self.batch.len() >= BATCH_SIZE && !self.flush() {
                return WalkState::Quit;
            }
        }
        WalkState::Continue
    }
}

impl Drop for Visitor<'_> {
    fn drop(&mut self) {
        if !self.cancel.load(Ordering::Relaxed) {
            self.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_puts_shallow_dirs_first() {
        let mut v = vec!["b/c".to_string(), "z".into(), "a/b/c".into(), "a".into()];
        sort_dirs(&mut v);
        assert_eq!(v, ["a", "z", "b/c", "a/b/c"]);
    }

    #[test]
    fn streaming_scan_reports_done() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("x/y")).unwrap();
        let scan = spawn(dir.path().to_path_buf(), false);
        let mut seen = Vec::new();
        let mut done = false;
        for ev in scan.rx.iter() {
            match ev {
                WalkEvent::Batch(b) => seen.extend(b),
                WalkEvent::Done => {
                    done = true;
                    break;
                }
            }
        }
        sort_dirs(&mut seen);
        assert!(done);
        assert_eq!(seen, ["x", "x/y"]);
    }
}
