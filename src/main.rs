//! The binary: parse, take the lock, and either hand the CLI to the tray or run headless.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod icon;
mod settings;
mod tray;

use anyhow::Result;
use std::sync::Arc;
use tokio::sync::Notify;

use openchromecast::{
    acquire_single_instance_lock, config, init_console_tracing, init_tracing, run_receiver,
};

fn main() -> Result<()> {
    let mut cli = config::parse();
    let name_editable = cli.friendly_name.is_none();
    settings::apply_saved_name(&mut cli);
    if let Some(path) = &cli.dump_icon {
        // Packaging helper: render the app icon to a PNG and exit (no GUI).
        crate::tray::write_icon_png(path)?;
        return Ok(());
    }
    if let Some(path) = &cli.dump_icon_ico {
        // Packaging helper: render the app icon as a multi-size .ico and exit.
        crate::tray::write_icon_ico(path)?;
        return Ok(());
    }

    // A sender command is a one-shot client, not this machine's receiver: it must work while the
    // receiver is running, so it runs before the single-instance guard and never opens a tray.
    if let Some(command) = cli.command.clone() {
        init_console_tracing(&cli);
        let rt = tokio::runtime::Runtime::new()?;
        return rt.block_on(openchromecast::sender::run(command));
    }
    init_tracing(&cli);

    // Single-instance guard (after the packaging helpers so they always run).
    let _lock = match acquire_single_instance_lock() {
        Some(f) => f,
        None => return Ok(()),
    };

    if cli.no_tray {
        // Headless / server mode (CI, SSH, `--player none` testing).
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(run_receiver(cli, Arc::new(Notify::new())))
    } else {
        tray::run(cli, name_editable)
    }
}
