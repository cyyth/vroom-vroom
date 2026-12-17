use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_vroom-vroom"))
}

#[test]
fn init_prints_wrappers_for_each_shell() {
    for shell in ["bash", "zsh", "fish"] {
        let out = bin().args(["init", shell]).output().unwrap();
        assert!(out.status.success(), "{shell}: {out:?}");
        let script = String::from_utf8(out.stdout).unwrap();
        assert!(script.contains("command vroom-vroom"), "{shell}");
        assert!(script.contains("vv"), "{shell}");
        assert!(out.stderr.is_empty(), "{shell}");
    }
}

#[test]
fn init_bash_is_valid_bash() {
    let script = bin().args(["init", "bash"]).output().unwrap().stdout;
    let check = Command::new("bash")
        .args(["-n", "-c", &String::from_utf8(script).unwrap()])
        .status();
    if let Ok(status) = check {
        assert!(status.success());
    }
}

#[test]
fn init_rejects_unknown_shell() {
    let out = bin().args(["init", "tcsh"]).output().unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
}

#[test]
fn missing_directory_fails_without_stdout() {
    let out = bin().arg("/definitely/not/a/dir").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot access"));
}

#[test]
fn version_flag() {
    let out = bin().arg("--version").output().unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("vroom-vroom "));
}
