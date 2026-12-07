//! `kerm-chat` binary entry point.

use color_eyre::Result;

fn main() -> Result<()> {
    kerm_chat::run_cli()
}
