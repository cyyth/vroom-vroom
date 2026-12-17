use std::io::{IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::ExitCode;

use clap::Parser;

use vroom_vroom::app::App;
use vroom_vroom::cache::Cache;
use vroom_vroom::cli::{self, Cli, Command};
use vroom_vroom::{shell, ui};

/// Exit status for a cancelled selection (128 + SIGINT), like fzf.
const EXIT_CANCELLED: u8 = 130;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("vroom-vroom: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> anyhow::Result<ExitCode> {
    if let Some(Command::Init { shell }) = cli.command {
        print!("{}", shell::init_script(shell));
        return Ok(ExitCode::SUCCESS);
    }

    let root = cli::resolve_root(cli.dir.as_deref())?;
    let cache = if cli.no_cache {
        None
    } else {
        Cache::default_location()
    };
    let cached = match &cache {
        Some(c) if !cli.refresh => c.load(&root, cli.all),
        _ => None,
    };

    let app = App::new(root, cached, !cli.no_preview);
    let session = ui::Session {
        all: cli.all,
        cache,
    };
    match ui::run(app, session)? {
        Some(path) if cli.print || !std::io::stdout().is_terminal() => {
            let mut out = std::io::stdout().lock();
            writeln!(out, "{}", path.display())?;
            out.flush()?;
            Ok(ExitCode::SUCCESS)
        }
        Some(path) => Err(open_shell(&path)),
        None => Ok(ExitCode::from(EXIT_CANCELLED)),
    }
}

/// Replace this process with the user's shell, started in `dir`.
///
/// A child process cannot change its parent shell's directory, so without
/// the `init` integration the next best thing is a shell that already lives
/// in the selected directory. Only returns if `exec` fails.
fn open_shell(dir: &Path) -> anyhow::Error {
    let shell = std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/bin/sh".into());
    let err = std::process::Command::new(&shell).current_dir(dir).exec();
    anyhow::Error::new(err).context(format!(
        "cannot start {} in {}",
        Path::new(&shell).display(),
        dir.display()
    ))
}
