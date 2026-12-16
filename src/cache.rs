//! On-disk directory cache (postcard-encoded), keyed by root path and the
//! `--all` flag. Writes are atomic: data goes to a temporary file in the
//! same directory which is then renamed over the old cache.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Bump whenever the on-disk layout changes; old files are then ignored.
const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct CacheFile {
    version: u32,
    root: String,
    all: bool,
    dirs: Vec<String>,
}

/// A cache directory (normally `$XDG_CACHE_HOME/vroom-vroom`).
#[derive(Debug, Clone)]
pub struct Cache {
    dir: PathBuf,
}

impl Cache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The platform cache directory for vroom-vroom, if one can be determined.
    pub fn default_location() -> Option<Self> {
        directories::ProjectDirs::from("", "", "vroom-vroom").map(|p| Self::new(p.cache_dir()))
    }

    /// File that stores the directory list for `(root, all)`.
    pub fn path_for(&self, root: &Path, all: bool) -> PathBuf {
        self.dir.join(format!("{:016x}.bin", key(root, all)))
    }

    /// Load cached directories for `(root, all)`. Missing, corrupt or
    /// mismatched files all yield `None`.
    pub fn load(&self, root: &Path, all: bool) -> Option<Vec<String>> {
        let bytes = fs::read(self.path_for(root, all)).ok()?;
        let file: CacheFile = postcard::from_bytes(&bytes).ok()?;
        (file.version == FORMAT_VERSION && file.all == all && file.root == root_str(root))
            .then_some(file.dirs)
    }

    /// Atomically replace the cached directories for `(root, all)`.
    pub fn store(&self, root: &Path, all: bool, dirs: &[String]) -> Result<()> {
        fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating cache dir {}", self.dir.display()))?;
        let file = CacheFile {
            version: FORMAT_VERSION,
            root: root_str(root),
            all,
            dirs: dirs.to_vec(),
        };
        let bytes = postcard::to_stdvec(&file).context("encoding cache")?;
        let target = self.path_for(root, all);
        let tmp = target.with_extension(format!("tmp.{}", std::process::id()));
        let result = (|| -> Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            fs::rename(&tmp, &target)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result.with_context(|| format!("writing cache {}", target.display()))
    }
}

fn root_str(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

/// Stable 64-bit FNV-1a hash of `(root, all)`; unlike `DefaultHasher` this
/// never changes between Rust releases.
fn key(root: &Path, all: bool) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let bytes = root.as_os_str().as_encoded_bytes().iter();
    for &b in bytes.chain(&[0, u8::from(all)]) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_depends_on_root_and_flag() {
        let a = Path::new("/a");
        assert_eq!(key(a, false), key(a, false));
        assert_ne!(key(a, false), key(a, true));
        assert_ne!(key(a, false), key(Path::new("/b"), false));
    }

    #[test]
    fn corrupt_file_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path());
        let root = Path::new("/some/root");
        fs::write(cache.path_for(root, false), b"\xff\xff garbage").unwrap();
        assert_eq!(cache.load(root, false), None);
    }
}
