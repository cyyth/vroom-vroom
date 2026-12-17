use std::fs;
use std::path::Path;

use vroom_vroom::walker::scan;

fn mkdirs(root: &Path, dirs: &[&str]) {
    for d in dirs {
        fs::create_dir_all(root.join(d)).unwrap();
    }
}

/// A tree with hidden dirs plus `.gitignore`, `.ignore` and `.fdignore`
/// rules, inside a git repository (so `.gitignore` applies, as in `fd`).
fn fixture() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    mkdirs(
        r,
        &[
            ".git/objects",
            ".config/app",
            "src/module",
            "target/debug",
            "notes",
            "build/out",
            "docs/api",
        ],
    );
    fs::write(r.join(".gitignore"), "target/\n").unwrap();
    fs::write(r.join(".ignore"), "build/\n").unwrap();
    fs::write(r.join(".fdignore"), "notes/\n").unwrap();
    fs::write(r.join("src/file.txt"), "not a dir").unwrap();
    tmp
}

#[test]
fn default_skips_hidden_and_ignored() {
    let tmp = fixture();
    assert_eq!(
        scan(tmp.path(), false),
        ["docs", "src", "docs/api", "src/module"]
    );
}

#[test]
fn all_includes_hidden_and_ignored() {
    let tmp = fixture();
    let found = scan(tmp.path(), true);
    for expected in [
        ".git",
        ".git/objects",
        ".config",
        ".config/app",
        "target",
        "target/debug",
        "notes",
        "build",
        "build/out",
        "docs/api",
        "src/module",
    ] {
        assert!(
            found.iter().any(|d| d == expected),
            "missing {expected}: {found:?}"
        );
    }
}

#[test]
fn only_directories_are_returned() {
    let tmp = fixture();
    assert!(scan(tmp.path(), true).iter().all(|d| !d.ends_with(".txt")));
}

#[test]
fn gitignore_needs_a_repository_like_fd() {
    let tmp = tempfile::tempdir().unwrap();
    mkdirs(tmp.path(), &["target/debug", "src"]);
    fs::write(tmp.path().join(".gitignore"), "target/\n").unwrap();
    let found = scan(tmp.path(), false);
    assert!(found.contains(&"target".to_string()), "{found:?}");
}
