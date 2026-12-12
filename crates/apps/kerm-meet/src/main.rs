//! `kerm-meet` binary entry point.

use color_eyre::Result;

fn main() -> Result<()> {
    kerm_core::ensure_rustls_provider();
    kerm_meet::run_cli()
}
