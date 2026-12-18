//! Command-line configuration for the fake Chromecast.

use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

/// What to do instead of running a receiver. With no subcommand the process is a receiver, as before.
#[derive(Subcommand, Debug, Clone)]
pub enum Command {
    /// List the Cast receivers visible on this network.
    Discover,
    /// Load a URL on a receiver and start playing it.
    Send {
        /// The media URL; the receiver fetches it, so it must be reachable from the receiver.
        url: String,
        /// Receiver friendly name (a substring is enough) or IP address. Optional when only one
        /// receiver is visible.
        #[arg(long)]
        to: Option<String>,
        #[arg(long, default_value = "video/mp4")]
        content_type: String,
        #[arg(long)]
        title: Option<String>,
    },
    /// Control whatever a receiver is playing right now.
    Control {
        #[arg(value_enum)]
        action: ControlAction,
        #[arg(long)]
        to: Option<String>,
        /// Target position in seconds, for `seek`.
        #[arg(long)]
        position: Option<f64>,
    },
}

#[derive(ValueEnum, Debug, Clone, Copy)]
pub enum ControlAction {
    Play,
    Pause,
    Stop,
    Seek,
    Status,
}

#[derive(Parser, Debug, Clone)]
#[command(
    name = "openchromecast",
    version,
    about = "Chromecast (Google Cast) receiver emulator — 'openchromecast'"
)]
pub struct Cli {
    /// Friendly name shown to Cast senders (mDNS `fn` record). Defaults to this computer's name, which is
    /// what a person picks out of the list - a row of devices all called "OpenChromecast" is a row nobody
    /// can choose from.
    #[arg(long)]
    pub friendly_name: Option<String>,

    /// Model string advertised in mDNS (`md` record).
    #[arg(long, default_value = "Chromecast Ultra")]
    pub model: String,

    /// Device id advertised in mDNS (`id` record, full 128-bit UUID, 32 hex chars). Random if omitted.
    #[arg(long)]
    pub device_id: Option<String>,

    /// Port for the Cast V2 TLS service (default 8009).
    #[arg(long, default_value_t = 8009)]
    pub port: u16,

    /// Capabilities bitmask advertised in mDNS (`ca` record).
    #[arg(long, default_value_t = 4101)]
    pub capabilities: u32,

    /// PEM-encoded device certificate (advanced: real-device credentials).
    #[arg(long)]
    pub cert: Option<PathBuf>,

    /// PEM-encoded PKCS#8 device private key (advanced).
    #[arg(long)]
    pub key: Option<PathBuf>,

    /// Player backend: `mpv` (default), `vlc`, or `none` (protocol testing only).
    #[arg(long, default_value = "mpv")]
    pub player: String,

    /// mpv executable name or path.
    #[arg(long, default_value = "mpv")]
    pub mpv: String,

    /// mpv IPC endpoint path. Defaults to a platform-specific path.
    #[arg(long)]
    pub ipc: Option<String>,

    /// VLC executable path (used with --player vlc). Auto-detected if empty.
    #[arg(long, default_value = "")]
    pub vlc: String,

    /// Port for the VLC rc (remote control) interface.
    #[arg(long, default_value_t = 4212)]
    pub vlc_port: u16,

    /// Disable the system tray icon (headless / server mode).
    #[arg(long)]
    pub no_tray: bool,

    /// Write the generated app icon as a PNG to PATH and exit (packaging helper).
    #[arg(long, value_name = "PATH")]
    pub dump_icon: Option<PathBuf>,

    /// Write the generated app icon as a multi-size .ico to PATH and exit (packaging helper).
    #[arg(long, value_name = "PATH")]
    pub dump_icon_ico: Option<PathBuf>,

    /// Increase log verbosity (-v, -vv).
    #[arg(short, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Act as a Cast sender instead of a receiver.
    #[command(subcommand)]
    pub command: Option<Command>,
}

pub fn parse() -> Cli {
    Cli::parse()
}
