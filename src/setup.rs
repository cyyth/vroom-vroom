//! One-time offer to install the shell integration.
//!
//! When `vroom-vroom` runs directly (stdout is a terminal), the integration
//! is not loaded in the current shell. The first time that happens we offer
//! to add it to the shell's startup file, and remember the answer so the
//! question is never repeated.

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use crate::shell;

/// Set to any value to never show the prompt.
pub const DISABLE_ENV: &str = "VROOM_VROOM_NO_SETUP_PROMPT";

fn marker() -> Option<PathBuf> {
    let dirs = directories::ProjectDirs::from("", "", "vroom-vroom")?;
    let dir = dirs.state_dir().unwrap_or(dirs.data_local_dir());
    Some(dir.join("setup-prompted"))
}

/// Offer to install the integration for the calling shell, once.
pub fn offer_once() {
    if std::env::var_os(DISABLE_ENV).is_some() {
        return;
    }
    let Some(marker) = marker() else { return };
    if marker.exists() {
        return;
    }
    let Some(kind) = shell::shell_kind(&shell::interactive_shell()) else {
        return;
    };
    let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) else {
        return;
    };
    let rc = shell::rc_file(kind, &home, |k| std::env::var_os(k));
    if fs::read_to_string(&rc).is_ok_and(|s| shell::is_installed(&s)) {
        // Installed but not loaded in this (older) shell session yet.
        return;
    }
    let Ok(tty) = OpenOptions::new().read(true).write(true).open("/dev/tty") else {
        return;
    };
    if let Err(e) = prompt(tty, kind, &rc, &home) {
        eprintln!("vroom-vroom: shell setup skipped: {e}");
    }
    if let Some(dir) = marker.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = File::create(&marker);
}

fn prompt(tty: File, kind: crate::cli::Shell, rc: &Path, home: &Path) -> std::io::Result<()> {
    let shown = match rc.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => rc.display().to_string(),
    };
    let name = format!("{kind:?}").to_lowercase();
    let mut out = tty.try_clone()?;
    write!(
        out,
        "\x1b[1mvroom-vroom:\x1b[0m let `vv` change directory in place in {name}?\n\
         \x20 This adds \x1b[36m{}\x1b[0m to {shown}\n\
         \x20 Add it now? [Y/n] ",
        shell::init_line(kind)
    )?;
    out.flush()?;
    let mut answer = String::new();
    BufReader::new(tty).read_line(&mut answer)?;
    let yes = matches!(answer.trim().to_lowercase().as_str(), "" | "y" | "yes");
    if yes {
        shell::install(kind, rc)?;
        writeln!(
            out,
            "  Added. Open a new terminal (or run `source {shown}`) to use it.\n"
        )?;
    } else {
        writeln!(
            out,
            "  Skipped; you won't be asked again. Manual setup: `vroom-vroom init --help`.\n"
        )?;
    }
    out.flush()
}
