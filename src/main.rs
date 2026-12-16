use std::io::Write;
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
        Some(path) => {
            let mut out = std::io::stdout().lock();
            writeln!(out, "{}", path.display())?;
            out.flush()?;
            Ok(ExitCode::SUCCESS)
        }
        None => Ok(ExitCode::from(EXIT_CANCELLED)),
    }
}
