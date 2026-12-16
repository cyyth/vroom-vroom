//! Shell integration scripts.
//!
//! A child process cannot change its parent's working directory, so the
//! binary prints the selected path on stdout and these wrapper functions
//! `cd` into it. Informational invocations (`init`, `--help`, `--version`)
//! are passed straight through so their output is not swallowed.

use crate::cli::Shell;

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
    fn posix_uses_function_syntax_and_fish_uses_fish_syntax() {
        assert!(init_script(Shell::Bash).contains("vroom-vroom() {"));
        assert!(init_script(Shell::Zsh).contains("vv() {"));
        assert!(init_script(Shell::Fish).contains("function vv"));
        assert!(init_script(Shell::Fish).contains("$argv"));
    }
}
