//! `kerm-chat` — terminal user interface for team chat in the `kerm` suite.

mod action;
mod app;
mod attachments;
mod cli;
mod command;
mod config;
mod format;
mod history;
mod i18n;
mod loader;
mod runtime;
mod state;
mod ui;

pub use app::run_cli;

rust_i18n::i18n!("locales", fallback = "en");
