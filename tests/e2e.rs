//! End-to-end tests: drive the real binary through a pseudo-terminal, the
//! way a user would, including the shell `cd` integration.
//!
//! Shells that are not installed are skipped, unless
//! `VV_E2E_REQUIRE_SHELLS=1` is set (as in CI), in which case they fail.
//! Set `VV_E2E_BIN` to test an installed binary (e.g. from the RPM) instead
//! of the one Cargo just built.
#![cfg(target_os = "linux")]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn bin() -> PathBuf {
    std::env::var_os("VV_E2E_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_vroom-vroom")))
}
const TIMEOUT: Duration = Duration::from_secs(15);
const READY: &str = "type to search";

/// A process attached to a fresh pseudo-terminal as its controlling tty.
struct Pty {
    child: Child,
    master: File,
    screen: Arc<Mutex<Vec<u8>>>,
}

impl Pty {
    /// Spawn `cmd` with stdin/stderr (and stdout unless `capture_stdout`)
    /// connected to a new pty.
    fn spawn(mut cmd: Command, capture_stdout: bool) -> Self {
        let (mut master, mut slave) = (0, 0);
        let size = libc::winsize {
            ws_row: 30,
            ws_col: 120,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: valid out-pointers; name/termios may be null.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                &size,
            )
        };
        assert_eq!(rc, 0, "openpty failed");
        // SAFETY: openpty returned two fresh descriptors that we now own.
        let (master, slave) = unsafe { (File::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };

        cmd.stdin(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave.try_clone().unwrap()))
            .env("TERM", "xterm-256color");
        if capture_stdout {
            cmd.stdout(Stdio::piped());
        } else {
            cmd.stdout(Stdio::from(slave.try_clone().unwrap()));
        }
        // SAFETY: only async-signal-safe libc calls between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn().expect("spawn under pty");
        drop(cmd);
        drop(slave);

        let screen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&screen);
        let mut reader = master.try_clone().unwrap();
        let mut replier = master.try_clone().unwrap();
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let chunk = &buf[..n];
                // Answer "primary device attributes" queries like a real
                // terminal; interactive shells (fish 4) wait for the reply.
                if contains(chunk, b"\x1b[c") || contains(chunk, b"\x1b[0c") {
                    let _ = replier.write_all(b"\x1b[?62;22c");
                }
                sink.lock().unwrap().extend_from_slice(chunk);
            }
        });
        Self {
            child,
            master,
            screen,
        }
    }

    fn screen(&self) -> String {
        String::from_utf8_lossy(&self.screen.lock().unwrap()).into_owned()
    }

    fn wait_for(&self, needle: &str) {
        let start = Instant::now();
        while !self.screen().contains(needle) {
            assert!(
                start.elapsed() < TIMEOUT,
                "timed out waiting for {needle:?}; screen:\n{}",
                self.screen()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait for the UI, then let the initial scan of the small fixture finish.
    fn ready(&self) {
        self.wait_for(READY);
        thread::sleep(Duration::from_millis(600));
    }

    fn keys(&mut self, keys: &str) {
        for b in keys.bytes() {
            self.master.write_all(&[b]).unwrap();
            // A lone ESC must not be merged with the next key into an
            // escape sequence.
            thread::sleep(Duration::from_millis(if b == 0x1b { 150 } else { 15 }));
        }
    }

    fn finish(mut self) -> (ExitStatus, String) {
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if start.elapsed() > TIMEOUT {
                let _ = self.child.kill();
                panic!("process did not exit; screen:\n{}", self.screen());
            }
            thread::sleep(Duration::from_millis(20));
        };
        let mut stdout = String::new();
        if let Some(mut out) = self.child.stdout.take() {
            out.read_to_string(&mut stdout).unwrap();
        }
        (status, stdout)
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// A small directory tree plus an isolated cache directory.
struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    cache: PathBuf,
    home: PathBuf,
    out: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = base.join("tree");
        for d in [
            "alpha/beta/gamma",
            "src/components",
            "docs",
            ".hidden/secret",
        ] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("src/main.rs"), "").unwrap();
        let home = base.join("home");
        fs::create_dir_all(&home).unwrap();
        Self {
            root,
            home,
            cache: base.join("cache"),
            out: base.join("out.txt"),
            _tmp: tmp,
        }
    }

    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut cmd = Command::new(program);
        let bin = bin();
        let bin_dir = bin.parent().unwrap();
        let path = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap());
        // Never touch the real user's dotfiles or state.
        cmd.env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_STATE_HOME", self.home.join(".local/state"))
            .env("XDG_DATA_HOME", self.home.join(".local/share"))
            .env_remove("ZDOTDIR")
            .env("SHELL", "/bin/sh")
            .env("XDG_CACHE_HOME", &self.cache)
            .env("PATH", path)
            .env("ROOT", &self.root)
            .env("OUT", &self.out)
            .current_dir(self.root.parent().unwrap());
        cmd
    }

    fn vv(&self, args: &[&str]) -> Command {
        let mut cmd = self.command(bin());
        cmd.args(args).arg(&self.root);
        cmd
    }

    fn out(&self) -> String {
        fs::read_to_string(&self.out)
            .unwrap_or_default()
            .trim()
            .to_owned()
    }

    fn path(&self, rel: &str) -> String {
        self.root.join(rel).display().to_string()
    }
}

/// Run `vv` with stdout captured, type `keys`, return (exit code, stdout).
fn pick(fx: &Fixture, args: &[&str], keys: &str) -> (Option<i32>, String) {
    let mut pty = Pty::spawn(fx.vv(args), true);
    pty.ready();
    pty.keys(keys);
    let (status, stdout) = pty.finish();
    (status.code(), stdout)
}

#[test]
fn enter_prints_selected_path() {
    let fx = Fixture::new();
    let (code, out) = pick(&fx, &[], "gamma\r");
    assert_eq!(code, Some(0));
    assert_eq!(out, format!("{}\n", fx.path("alpha/beta/gamma")));
}

#[test]
fn ctrl_c_cancels_with_130() {
    let fx = Fixture::new();
    assert_eq!(pick(&fx, &[], "src\x03"), (Some(130), String::new()));
}

#[test]
fn esc_then_q_cancels_with_130() {
    let fx = Fixture::new();
    assert_eq!(pick(&fx, &[], "\x1bq"), (Some(130), String::new()));
}

#[test]
fn vim_normal_mode_navigation() {
    let fx = Fixture::new();
    // Sorted: alpha, docs, src, alpha/beta, src/components, ...
    let (code, out) = pick(&fx, &[], "\x1bjj\r");
    assert_eq!((code, out.trim()), (Some(0), fx.path("src").as_str()));
    let (_, out) = pick(&fx, &[], "\x1bjjjkgg\r");
    assert_eq!(out.trim(), fx.path("alpha"));
}

#[test]
fn hidden_dirs_need_all_flag() {
    let fx = Fixture::new();
    // Without --all nothing matches, so Enter does nothing.
    assert_eq!(pick(&fx, &[], "secret\r\x03"), (Some(130), String::new()));
    let (code, out) = pick(&fx, &["--all"], "secret\r");
    assert_eq!(
        (code, out.trim()),
        (Some(0), fx.path(".hidden/secret").as_str())
    );
}

#[test]
fn no_preview_still_selects() {
    let fx = Fixture::new();
    let (code, out) = pick(&fx, &["--no-preview"], "comp\r");
    assert_eq!(
        (code, out.trim()),
        (Some(0), fx.path("src/components").as_str())
    );
}

#[test]
fn cache_is_written_after_scan() {
    let fx = Fixture::new();
    pick(&fx, &[], "\x03");
    let files: Vec<_> = fs::read_dir(fx.cache.join("vroom-vroom"))
        .expect("cache dir created")
        .collect();
    assert_eq!(files.len(), 1);
    // A second run starts from the cache and still works.
    let (code, out) = pick(&fx, &[], "gamma\r");
    assert_eq!(
        (code, out.trim()),
        (Some(0), fx.path("alpha/beta/gamma").as_str())
    );
}

#[test]
fn direct_run_opens_shell_in_selection() {
    let fx = Fixture::new();
    let fake_shell = fx.root.parent().unwrap().join("fake-shell");
    fs::write(&fake_shell, "#!/bin/sh\npwd > \"$OUT\"\n").unwrap();
    fs::set_permissions(&fake_shell, fs::Permissions::from_mode(0o755)).unwrap();

    let mut cmd = fx.vv(&[]);
    cmd.env("SHELL", &fake_shell);
    let mut pty = Pty::spawn(cmd, false);
    pty.ready();
    pty.keys("comp\r");
    let (status, _) = pty.finish();
    assert!(status.success());
    assert_eq!(fx.out(), fx.path("src/components"));
}

#[test]
fn print_flag_prints_even_on_a_terminal() {
    let fx = Fixture::new();
    let mut cmd = fx.vv(&["--print"]);
    cmd.env("SHELL", "/bin/false");
    let mut pty = Pty::spawn(cmd, false);
    pty.ready();
    pty.keys("gamma\r");
    let screen_path = fx.path("alpha/beta/gamma");
    pty.wait_for(&screen_path);
    let (status, _) = pty.finish();
    assert!(status.success());
}

// --- shell integration ------------------------------------------------------

fn shell_available(name: &str) -> bool {
    let found = Command::new(name)
        .arg("-c")
        .arg("exit 0")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !found {
        assert!(
            std::env::var_os("VV_E2E_REQUIRE_SHELLS").is_none(),
            "{name} is required but not installed"
        );
        eprintln!("skipping: {name} not installed");
    }
    found
}

/// Run `vv` through a shell's integration and report "<status>:<pwd>".
fn through_shell(fx: &Fixture, shell: &str, args: &[&str], script: &str, keys: &str) -> String {
    let mut cmd = fx.command(shell);
    cmd.args(args).arg(script);
    let mut pty = Pty::spawn(cmd, false);
    pty.ready();
    pty.keys(keys);
    let (status, _) = pty.finish();
    assert!(
        status.success(),
        "{shell} failed; screen:\n{}",
        pty_screen_hint()
    );
    fx.out()
}

fn pty_screen_hint() -> &'static str {
    "(see test output)"
}

const POSIX_SCRIPT: &str =
    r#"eval "$(vroom-vroom init SHELL)"; vv "$ROOT"; echo "$?:$PWD" > "$OUT""#;
const FISH_SCRIPT: &str = r#"vroom-vroom init fish | source; vv $ROOT; echo "$status:$PWD" > $OUT"#;

fn check_posix_shell(shell: &str, args: &[&str]) {
    if !shell_available(shell) {
        return;
    }
    let script = POSIX_SCRIPT.replace("SHELL", shell);
    let fx = Fixture::new();
    let start = fx.root.parent().unwrap().display().to_string();
    assert_eq!(
        through_shell(&fx, shell, args, &script, "gamma\r"),
        format!("0:{}", fx.path("alpha/beta/gamma"))
    );
    assert_eq!(
        through_shell(&fx, shell, args, &script, "\x03"),
        format!("130:{start}")
    );
}

#[test]
fn bash_integration_changes_directory() {
    check_posix_shell("bash", &["--norc", "--noprofile", "-c"]);
}

#[test]
fn zsh_integration_changes_directory() {
    check_posix_shell("zsh", &["-f", "-c"]);
}

#[test]
fn fish_integration_changes_directory() {
    if !shell_available("fish") {
        return;
    }
    let fx = Fixture::new();
    let start = fx.root.parent().unwrap().display().to_string();
    let args = ["--no-config", "-c"];
    assert_eq!(
        through_shell(&fx, "fish", &args, FISH_SCRIPT, "comp\r"),
        format!("0:{}", fx.path("src/components"))
    );
    assert_eq!(
        through_shell(&fx, "fish", &args, FISH_SCRIPT, "\x1bq"),
        format!("130:{start}")
    );
}

/// Without the integration, selecting re-opens the shell the user was in,
/// even when the login shell (`$SHELL`) is a different one.
#[test]
fn direct_run_reopens_the_calling_shell_not_login_shell() {
    if !shell_available("fish") {
        return;
    }
    let fx = Fixture::new();
    let mut cmd = fx.command("fish");
    cmd.args(["--no-config", "-c", "vroom-vroom $ROOT"])
        .env("SHELL", "/bin/bash")
        .env("VROOM_VROOM_NO_SETUP_PROMPT", "1")
        .env("fish_greeting", "");
    let mut pty = Pty::spawn(cmd, false);
    pty.ready();
    pty.keys("comp\r");
    thread::sleep(Duration::from_millis(1500));
    // Only fish understands `set -l`; bash would write ":<dir>".
    pty.keys("set -l sh fish; echo $sh:$PWD > $OUT; exit\r");
    let (status, _) = pty.finish();
    assert!(status.success());
    assert_eq!(fx.out(), format!("fish:{}", fx.path("src/components")));
}

// --- first-run setup prompt ---------------------------------------------------

const SETUP_PROMPT: &str = "Add it now? [Y/n]";

/// Run `vroom-vroom` directly from `shell -c`, answer the setup prompt with
/// `answer` (if given), then cancel the picker.
fn direct_from_shell(fx: &Fixture, shell: &str, args: &[&str], answer: Option<&str>) -> String {
    let mut cmd = fx.command(shell);
    let script = if shell == "fish" {
        "vroom-vroom $ROOT; exit $status"
    } else {
        // A trailing command stops `bash -c` from exec-ing vroom-vroom
        // directly, so (as in an interactive shell) bash stays its parent.
        r#"vroom-vroom "$ROOT"; exit $?"#
    };
    cmd.args(args).arg(script);
    let mut pty = Pty::spawn(cmd, false);
    if let Some(answer) = answer {
        pty.wait_for(SETUP_PROMPT);
        pty.keys(answer);
    }
    pty.ready();
    pty.keys("\x03");
    let screen = pty.screen();
    let (status, _) = pty.finish();
    assert_eq!(status.code(), Some(130), "screen:\n{screen}");
    screen
}

#[test]
fn first_run_offers_setup_and_installs_for_fish() {
    if !shell_available("fish") {
        return;
    }
    let fx = Fixture::new();
    let args = ["--no-config", "-c"];
    let screen = direct_from_shell(&fx, "fish", &args, Some("\r"));
    assert!(screen.contains("config.fish"), "{screen}");
    let rc = fs::read_to_string(fx.home.join(".config/fish/config.fish")).unwrap();
    assert!(rc.contains("vroom-vroom init fish | source"), "{rc}");

    // Asked only once.
    let screen = direct_from_shell(&fx, "fish", &args, None);
    assert!(!screen.contains(SETUP_PROMPT));
}

#[test]
fn declining_setup_writes_nothing_and_never_asks_again() {
    let fx = Fixture::new();
    let args = ["--norc", "--noprofile", "-c"];
    direct_from_shell(&fx, "bash", &args, Some("n\r"));
    assert!(!fx.home.join(".bashrc").exists());
    let screen = direct_from_shell(&fx, "bash", &args, None);
    assert!(!screen.contains(SETUP_PROMPT));
}

#[test]
fn accepting_setup_for_bash_appends_to_bashrc() {
    let fx = Fixture::new();
    fs::write(fx.home.join(".bashrc"), "export FOO=1\n").unwrap();
    direct_from_shell(&fx, "bash", &["--norc", "--noprofile", "-c"], Some("y\r"));
    let rc = fs::read_to_string(fx.home.join(".bashrc")).unwrap();
    assert!(rc.starts_with("export FOO=1\n"));
    assert!(rc.contains(r#"eval "$(vroom-vroom init bash)""#), "{rc}");
}

#[test]
fn no_prompt_when_output_is_captured() {
    // The wrapper (or `$(...)`) captures stdout: never prompt there.
    let fx = Fixture::new();
    let mut cmd = fx.command("bash");
    cmd.args([
        "--norc",
        "--noprofile",
        "-c",
        r#"d=$(vroom-vroom "$ROOT"); echo "$?" > "$OUT""#,
    ]);
    let mut pty = Pty::spawn(cmd, false);
    pty.ready();
    pty.keys("\x03");
    let screen = pty.screen();
    pty.finish();
    assert!(!screen.contains(SETUP_PROMPT));
    assert_eq!(fx.out(), "130");
}
