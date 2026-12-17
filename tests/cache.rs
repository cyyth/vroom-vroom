use std::path::Path;

use vroom_vroom::cache::Cache;

fn dirs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = Cache::new(tmp.path().join("nested/cache"));
    let root = Path::new("/home/user/code");
    let data = dirs(&["a", "a/b", "c d/é"]);

    assert_eq!(cache.load(root, false), None);
    cache.store(root, false, &data).unwrap();
    assert_eq!(cache.load(root, false), Some(data));
}

#[test]
fn keyed_by_root_and_all_flag() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = Cache::new(tmp.path());
    let root = Path::new("/r");
    cache.store(root, false, &dirs(&["visible"])).unwrap();
    cache
        .store(root, true, &dirs(&["visible", ".hidden"]))
        .unwrap();

    assert_eq!(cache.load(root, false), Some(dirs(&["visible"])));
    assert_eq!(cache.load(root, true), Some(dirs(&["visible", ".hidden"])));
    assert_eq!(cache.load(Path::new("/other"), false), None);
    assert_ne!(cache.path_for(root, false), cache.path_for(root, true));
}

#[test]
fn overwrite_is_atomic_and_leaves_no_temp_files() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = Cache::new(tmp.path());
    let root = Path::new("/r");
    cache.store(root, false, &dirs(&["one"])).unwrap();
    cache.store(root, false, &dirs(&["two", "three"])).unwrap();

    assert_eq!(cache.load(root, false), Some(dirs(&["two", "three"])));
    let files: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().collect();
    assert_eq!(files.len(), 1, "temporary files left behind: {files:?}");
}
