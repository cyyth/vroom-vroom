//! Shell integration scripts.
//!
//! A child process cannot change its parent's working directory, so the
//! binary prints the selected path on stdout and these wrapper functions
//! `cd` into it. Informational invocations (`init`, `--help`, `--version`)
//! are passed straight through so their output is not swallowed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::cli::Shell;

/// Interactive shells we are willing to re-open in the selected directory.
const KNOWN_SHELLS: &[&str] = &[
    "bash", "zsh", "fish", "sh", "dash", "ksh", "mksh", "yash", "tcsh", "csh", "nu", "elvish",
    "xonsh", "ion", "oil", "osh", "pwsh",
];

/// Whether `path` names a known interactive shell (e.g. `/usr/bin/fish`).
pub fn is_shell(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.trim_start_matches('-'))
        .is_some_and(|n| KNOWN_SHELLS.contains(&n))
}

/// The shell to open in the selected directory when there is no shell
/// integration: the shell that launched us (so fish users get fish even if
/// their login shell is bash), falling back to `$SHELL`, then `/bin/sh`.
pub fn interactive_shell() -> PathBuf {
    let parent = std::os::unix::process::parent_id();
    pick_shell(
        std::fs::read_link(format!("/proc/{parent}/exe")).ok(),
        std::env::var_os("SHELL"),
    )
}

fn pick_shell(parent_exe: Option<PathBuf>, env_shell: Option<OsString>) -> PathBuf {
    parent_exe
        .filter(|p| is_shell(p))
        .or_else(|| env_shell.filter(|s| !s.is_empty()).map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

const POSIX: &str = r#"# vroom-vroom shell integration
vroom-vroom() {
    case "${1-}" in
        init|-h|--help|-V|--version)
            command vroom-vroom "$@"
            return
            ;;
    esac
    local __vv_dir __vv_status
    __vv_dir="$(command vroom-vroom "$@")"
    __vv_status=$?
    if [ "$__vv_status" -eq 0 ] && [ -n "$__vv_dir" ] && [ -d "$__vv_dir" ]; then
        builtin cd -- "$__vv_dir"
    else
        return "$__vv_status"
    fi
}

vv() {
    vroom-vroom "$@"
}
"#;

const FISH: &str = r#"# vroom-vroom shell integration
function vroom-vroom --description 'Fuzzy-jump to a directory'
    switch "$argv[1]"
        case init -h --help -V --version
            command vroom-vroom $argv
            return
    end
    set -l __vv_dir (command vroom-vroom $argv)
    set -l __vv_status $status
    if test $__vv_status -eq 0; and test -n "$__vv_dir"; and test -d "$__vv_dir"
        builtin cd -- $__vv_dir
    else
        return $__vv_status
    end
end

function vv --description 'Fuzzy-jump to a directory'
    vroom-vroom $argv
end
"#;

/// Return the integration script for `shell`.
pub fn init_script(shell: Shell) -> &'static str {
    match shell {
        Shell::Bash | Shell::Zsh => POSIX,
        Shell::Fish => FISH,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shell_defines_both_functions() {
        for shell in [Shell::Bash, Shell::Zsh, Shell::Fish] {
            let script = init_script(shell);
            assert!(script.contains("command vroom-vroom"), "{shell:?}");
            assert!(script.contains("vroom-vroom "), "{shell:?}");
            assert!(script.contains("vv"), "{shell:?}");
            assert!(script.contains("cd --"), "{shell:?}");
        }
    }

    #[test]
    fn prefers_parent_shell_over_login_shell() {
        let fish = Some(PathBuf::from("/usr/bin/fish"));
        let bash = Some(OsString::from("/bin/bash"));
        assert_eq!(
            pick_shell(fish, bash.clone()),
            PathBuf::from("/usr/bin/fish")
        );
        // Launched from something that is not a shell (an editor, a test
        // harness): fall back to $SHELL, then /bin/sh.
        let editor = Some(PathBuf::from("/usr/bin/nvim"));
        assert_eq!(pick_shell(editor, bash), PathBuf::from("/bin/bash"));
        assert_eq!(
            pick_shell(None, Some(OsString::new())),
            PathBuf::from("/bin/sh")
        );
    }

    #[test]
    fn recognises_shells() {
        assert!(is_shell(Path::new("/usr/bin/zsh")));
        assert!(is_shell(Path::new("-bash")));
        assert!(!is_shell(Path::new("/usr/bin/cargo")));
    }

    #[test]
    fn posix_uses_function_syntax_and_fish_uses_fish_syntax() {
        assert!(init_script(Shell::Bash).contains("vroom-vroom() {"));
        assert!(init_script(Shell::Zsh).contains("vv() {"));
        assert!(init_script(Shell::Fish).contains("function vv"));
        assert!(init_script(Shell::Fish).contains("$argv"));
    }
}
