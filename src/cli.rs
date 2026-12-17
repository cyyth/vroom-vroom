//! Command-line interface definition.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};

/// Blazing-fast terminal directory jumper.
///
/// Fuzzy-find a directory below DIR. Run directly, it opens your `$SHELL`
/// in the selection; when stdout is captured (or with `--print`) it prints
/// the absolute path instead. `vroom-vroom init <shell>` sets up `vv` to
/// change the current shell's directory in place.
#[derive(Debug, Parser)]
#[command(name = "vroom-vroom", version, about, long_about = None)]
#[command(args_conflicts_with_subcommands = true)]
pub struct Cli {
    /// Root directory to search from (supports `~` and relative paths)
    #[arg(value_name = "DIR")]
    pub dir: Option<String>,

    /// Include hidden and ignored directories (like `fd -H -I`)
    #[arg(short = 'a', long = "all")]
    pub all: bool,

    /// Print the selected path instead of opening a shell in it
    /// (implied when stdout is not a terminal, e.g. inside `$(...)`)
    #[arg(short = 'p', long = "print")]
    pub print: bool,

    /// Disable the folder preview pane
    #[arg(long = "no-preview")]
    pub no_preview: bool,

    /// Neither read nor write the directory cache
    #[arg(long = "no-cache", conflicts_with = "refresh")]
    pub no_cache: bool,

    /// Ignore the existing cache and rebuild it from a fresh scan
    #[arg(long = "refresh")]
    pub refresh: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Print shell integration code (e.g. `eval "$(vroom-vroom init bash)"`)
    Init {
        /// Target shell
        #[arg(value_enum)]
        shell: Shell,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
}

/// Expand a leading `~` / `~/` to the user's home directory.
pub fn expand_tilde(input: &str, home: Option<&Path>) -> PathBuf {
    match (input, home) {
        ("~", Some(home)) => home.to_path_buf(),
        (s, Some(home)) if s.starts_with("~/") => home.join(&s[2..]),
        (s, _) => PathBuf::from(s),
    }
}

/// Resolve the optional `DIR` argument into a canonical, absolute directory.
pub fn resolve_root(dir: Option<&str>) -> Result<PathBuf> {
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
    let raw = expand_tilde(dir.unwrap_or("."), home.as_deref());
    let root = raw
        .canonicalize()
        .with_context(|| format!("cannot access '{}'", raw.display()))?;
    if !root.is_dir() {
        bail!("'{}' is not a directory", raw.display());
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_flags_and_dir() {
        let cli = Cli::try_parse_from(["vv", "-a", "--no-preview", "~/src"]).unwrap();
        assert!(cli.all && cli.no_preview && !cli.no_cache);
        assert_eq!(cli.dir.as_deref(), Some("~/src"));
        assert!(cli.command.is_none());
    }

    #[test]
    fn parses_init_subcommand() {
        let cli = Cli::try_parse_from(["vroom-vroom", "init", "fish"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Init { shell: Shell::Fish })
        ));
    }

    #[test]
    fn no_cache_conflicts_with_refresh() {
        assert!(Cli::try_parse_from(["vv", "--no-cache", "--refresh"]).is_err());
    }

    #[test]
    fn tilde_expansion() {
        let home = Path::new("/home/me");
        assert_eq!(expand_tilde("~", Some(home)), PathBuf::from("/home/me"));
        assert_eq!(
            expand_tilde("~/a/b", Some(home)),
            PathBuf::from("/home/me/a/b")
        );
        assert_eq!(expand_tilde("~other", Some(home)), PathBuf::from("~other"));
        assert_eq!(expand_tilde("rel", Some(home)), PathBuf::from("rel"));
    }

    #[test]
    fn resolve_root_rejects_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, "").unwrap();
        assert!(resolve_root(file.to_str()).is_err());
        assert_eq!(
            resolve_root(dir.path().to_str()).unwrap(),
            dir.path().canonicalize().unwrap()
        );
    }
}
