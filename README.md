# vroom-vroom

[![CI](https://github.com/cyyth/vroom-vroom/actions/workflows/ci.yml/badge.svg)](https://github.com/cyyth/vroom-vroom/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/cyyth/vroom-vroom)](https://github.com/cyyth/vroom-vroom/releases)

A blazing-fast terminal directory jumper. It combines `fd`-style directory
discovery with `fzf`-style fuzzy finding in one native Rust binary, with a
vim-style TUI. Its short alias is **`vv`**.

![vroom-vroom demo](assets/demo.gif)

- **Fast discovery.** It uses the parallel walker from `ignore`, the same
  one `fd` and `ripgrep` use. It respects `.gitignore`, `.ignore` and
  `.fdignore`.
- **fzf-style matching.** Matching uses `nucleo` with smart case, path-aware
  scoring and highlighted matches.
- **Instant start.** Results are cached per root and shown straight away.
  A background rescan updates the list live and then rewrites the cache.
- **Live folder preview.** The preview pane loads off the main thread, so
  fast scrolling never stutters.
- **Clean output.** The UI draws on `/dev/tty`, so stdout carries only the
  selected path.

## Install

### Fedora / RHEL (`.rpm`)

Download the x86_64 `.rpm` from the
[latest release](https://github.com/cyyth/vroom-vroom/releases/latest), then:

```sh
sudo dnf install ./vroom-vroom-*.rpm
```

This installs `/usr/bin/vroom-vroom` and the `/usr/bin/vv` alias.

### Debian / Ubuntu (`.deb`)

Download the amd64 `.deb` from the
[latest release](https://github.com/cyyth/vroom-vroom/releases/latest), then:

```sh
sudo apt install ./vroom-vroom_*.deb
```

This installs `/usr/bin/vroom-vroom` and the `/usr/bin/vv` alias.

### macOS (Apple Silicon)

Download the `aarch64-apple-darwin.tar.gz` archive from the
[latest release](https://github.com/cyyth/vroom-vroom/releases/latest), then:

```sh
tar -xzf vroom-vroom-*-aarch64-apple-darwin.tar.gz
sudo mv vroom-vroom vv /usr/local/bin/
```

### From source

```sh
cargo install --git https://github.com/cyyth/vroom-vroom
```

## Shell setup

To let `vv` change the directory of the shell you're in, load the shell
integration. There are two ways.

**Option 1: answer the first-run prompt.** The first time you run `vv`
without the integration, it asks once:

```text
vroom-vroom: let `vv` change directory in place in fish?
  This adds vroom-vroom init fish | source to ~/.config/fish/config.fish
  Add it now? [Y/n]
```

Press `Enter` to add it, then open a new terminal. If you answer `n`, it won't
ask again. Set `VROOM_VROOM_NO_SETUP_PROMPT=1` to turn the prompt off
entirely.

**Option 2: add it yourself.** Add one line to your shell's startup file,
then open a new terminal:

| Shell | File                          | Line                             |
| ----- | ----------------------------- | -------------------------------- |
| bash  | `~/.bashrc`                   | `eval "$(vroom-vroom init bash)"` |
| zsh   | `~/.zshrc`                    | `eval "$(vroom-vroom init zsh)"`  |
| fish  | `~/.config/fish/config.fish`  | `vroom-vroom init fish \| source` |

For example, in fish:

```fish
echo 'vroom-vroom init fish | source' >> ~/.config/fish/config.fish
```

Without the integration, `vv` still works. After you pick a directory, it
opens a new copy of your current shell inside it (`exit` takes you back).

## Usage

```text
vv [OPTIONS] [DIR]
vroom-vroom [OPTIONS] [DIR]
vroom-vroom init <bash|zsh|fish>

  [DIR]          Root to search from (default: current directory; `~` allowed)
  -a, --all      Include hidden and ignored directories (like `fd -H -I`)
  -p, --print    Print the selected path instead of opening a shell in it
  --no-preview   Disable the folder preview pane
  --no-cache     Neither read nor write the directory cache
  --refresh      Ignore the cache and rebuild it from a fresh scan
```

```sh
vv                # jump anywhere below the current directory
vv ~/code         # jump within ~/code
vv -a ~           # include dotfiles and ignored dirs
vv --no-preview   # list only
```

When stdout is captured (as by the wrappers, or in `$(...)`) or `--print` is
given, `vroom-vroom` prints the selected absolute path and exits with `0`
instead of opening a shell. If you cancel, it prints nothing and exits with
`130`. This makes it easy to use in scripts: `cd "$(command vroom-vroom)"`.

## Keybindings

vroom-vroom is modal, like vim. It starts in **insert** mode so you can type
right away.

| Insert mode               | Action                               |
| ------------------------- | ------------------------------------ |
| *type*                    | Filter                               |
| `Esc`                     | Switch to normal mode                |
| `Ctrl-j` / `Ctrl-k`       | Next / previous result               |
| `Ctrl-n` / `Ctrl-p`, `↓` / `↑` | Next / previous result          |
| `Ctrl-w`                  | Delete word before the cursor        |
| `Ctrl-u`                  | Delete to start of line              |
| `Ctrl-a` / `Ctrl-e`       | Start / end of line                  |
| `←` / `→`, `Backspace`    | Move cursor / delete                 |

| Normal mode               | Action                               |
| ------------------------- | ------------------------------------ |
| `j` / `k`                 | Next / previous result               |
| `gg` / `G`                | First / last result                  |
| `Ctrl-d` / `Ctrl-u`       | Half page down / up                  |
| `Ctrl-f` / `Ctrl-b`       | Page down / up                       |
| `i` `a` `I` `A` `/`       | Back to insert mode                  |
| `h` `l` `0` `$` `w` `b`   | Move cursor in the query             |
| `x` `D` `cc` `S`          | Edit the query                       |
| `p`                       | Toggle preview                       |
| `q` / `Esc`               | Cancel                               |

| Any mode                  | Action                               |
| ------------------------- | ------------------------------------ |
| `Enter`                   | Jump to the selected directory       |
| `Ctrl-c`                  | Cancel                               |
| `Ctrl-r`                  | Rescan the root and refresh the cache |
| `Alt-p`                   | Toggle preview                       |

Queries support fzf syntax: space-separated terms, `^prefix`, `suffix$`,
`'exact` and `!negate`.

## Caching

The directory list for each `(root, --all)` pair is stored in
`$XDG_CACHE_HOME/vroom-vroom/` (usually `~/.cache/vroom-vroom/`). On launch,
the cached list appears immediately. A background scan adds new directories
as it finds them. When the scan finishes, it drops deleted directories and
atomically rewrites the cache. A spinner shows in the header while the scan
runs.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`tests/e2e.rs` drives the real TUI through a pseudo-terminal, including the
bash, zsh and fish integrations. Missing shells are skipped locally. CI sets
`VV_E2E_REQUIRE_SHELLS=1`, builds `.rpm`, `.deb`, and Apple Silicon macOS
binaries, and installs the packages on `fedora:latest` and `ubuntu:latest` to
rerun the suite against `/usr/bin/vroom-vroom` (`VV_E2E_BIN`).

To build the RPM or DEB locally:

```sh
cargo install cargo-generate-rpm cargo-deb
cargo build --release
cargo generate-rpm
cargo deb --no-build
```

Pushing a `v*` tag runs the release workflow. It builds the `x86_64` `.rpm`,
`amd64` `.deb`, and `aarch64-apple-darwin` tarball and publishes them to a
GitHub Release with SHA256 checksums.

## License

Licensed under either of [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE), at your option.
