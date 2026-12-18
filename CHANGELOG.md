# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.2] - 2026-12-19

### Added

- Debian/Ubuntu x64 (`.deb`) package and macOS Apple Silicon
  (`aarch64-apple-darwin`) binary tarball in CI and GitHub Releases.
- Animated demo GIF in `README.md`.

### Changed

- Updated dependencies (`ratatui` 0.30.2, `postcard` 1.2.0, `ignore` 0.4.35).

## [0.1.1] - 2026-12-17

### Added

- First-run prompt offering to add the shell integration to your bash, zsh
  or fish startup file (disable with `VROOM_VROOM_NO_SETUP_PROMPT=1`).

### Fixed

- Without shell integration, selecting a directory now re-opens the shell
  you ran `vv` from (e.g. fish) instead of the login shell from `$SHELL`.

## [0.1.0] - 2026-12-17

### Added

- Fuzzy directory jumper with a vim-style modal TUI (`vroom-vroom` / `vv`).
- Parallel directory discovery with fd semantics (`--all` for hidden and
  ignored directories).
- Stale-while-revalidate directory cache under `$XDG_CACHE_HOME/vroom-vroom`.
- Asynchronous folder preview pane (`--no-preview`, `Alt-p`).
- Shell integration for bash, zsh and fish (`vroom-vroom init <shell>`).
- Fedora RPM packaging and GitHub Actions CI/release workflows.

[Unreleased]: https://github.com/cyyth/vroom-vroom/compare/v0.1.2...HEAD
[0.1.2]: https://github.com/cyyth/vroom-vroom/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/cyyth/vroom-vroom/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/cyyth/vroom-vroom/releases/tag/v0.1.0
