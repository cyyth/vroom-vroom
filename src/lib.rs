//! vroom-vroom: a blazing-fast terminal directory jumper.
//!
//! The binary is a thin shell around these modules:
//!
//! - [`cli`]: command-line parsing
//! - [`walker`]: parallel directory discovery (fd semantics)
//! - [`cache`]: stale-while-revalidate on-disk directory cache
//! - [`matcher`]: fzf-style fuzzy ranking and highlighting
//! - [`preview`]: asynchronous folder previews
//! - [`input`]: single-line text input with readline/vim editing
//! - [`app`]: application state and (vim-style) key handling
//! - [`ui`]: terminal setup, event loop and rendering
//! - [`shell`]: shell integration scripts and installation
//! - [`setup`]: one-time offer to install the shell integration

pub mod app;
pub mod cache;
pub mod cli;
pub mod input;
pub mod matcher;
pub mod preview;
pub mod setup;
pub mod shell;
pub mod ui;
pub mod walker;
