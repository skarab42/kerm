//! `kerm-meet` — terminal user interface for live conferencing in the `kerm` suite.

mod action;
mod app;
mod cli;
mod command;
mod config;
mod i18n;
mod keymap;
mod meet_api;
mod runtime;
mod state;
mod ui;

pub use app::run_cli;

rust_i18n::i18n!("locales", fallback = "en");
