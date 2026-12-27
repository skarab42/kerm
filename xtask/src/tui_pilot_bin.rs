//! Binary entry point for `tui-pilot`.

mod pilot_rpc;
mod tui_pilot;

use std::process::ExitCode;

fn main() -> ExitCode {
    tui_pilot::run()
}
