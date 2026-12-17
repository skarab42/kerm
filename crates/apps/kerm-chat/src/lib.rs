//! `kerm-chat` — terminal user interface for team chat in the `kerm` suite.

mod action;
mod app;
mod cli;
mod command;
mod format;
mod i18n;
mod keymap;
mod runtime;
mod state;
#[cfg(test)]
mod test_helpers;
mod ui;

pub use app::run_cli;

rust_i18n::i18n!("locales", fallback = "en");
