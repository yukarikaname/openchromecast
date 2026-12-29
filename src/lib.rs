//! openchromecast — a Chromecast (Google Cast) receiver emulator.
//!
//! Pretends to be a Chromecast on the LAN so unmodified Cast senders
//! (Android YouTube, Google Home, Chrome, ...) cast media to this PC.

// On Windows, release builds use the GUI subsystem so no console window is
// shown — the app lives in the system tray only. Debug builds keep a console
// for development and CI, and `--no-tray` still works headless either way.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "android")]
pub mod android;
pub mod config;
mod cover;
mod crypto;
mod mdns;
mod media;
mod player;
mod proto;
mod receiver;
pub mod sender;
mod server;
mod state;
mod youtube;

use anyhow::{Context, Result};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{Mutex, Notify};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

/// Prevent multiple receiver instances from running at the same time.
///
/// An exclusive advisory lock is taken on a well-known file in the system
/// temp dir. A second instance cannot acquire it and exits. The OS releases
/// the lock automatically when the process dies, so a stale lock file left
/// behind by a crash does not block future launches.
pub fn acquire_single_instance_lock() -> Option<std::fs::File> {
    let path = std::env::temp_dir().join("openchromecast.lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .ok()?;
    match file.try_lock() {
        // A second instance just exits quietly (no popup). The OS releases the
        // lock automatically when the process dies, so a stale lock file left
        // by a crash never blocks a later launch.
        Ok(()) => Some(file),
        Err(_) => None,
    }
}

fn tracing_filter(cli: &config::Cli) -> EnvFilter {
    let level = match cli.verbose {
        0 => "info",
        1 => "debug",
        _ => "trace",
    };
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(level))
}

pub fn init_tracing(cli: &config::Cli) {
    let filter = tracing_filter(cli);

    // A tray app has no console. Launched the way a person launches it - by double-clicking - its output
    // goes nowhere at all, which is how a silent fall-back to a player that does nothing stayed invisible
    // for a whole release while a Cast sender retried at it forever. With no terminal to write to, the log
    // goes to a file beside mpv's own.
    match (
        std::io::IsTerminal::is_terminal(&std::io::stderr()),
        log_file(),
    ) {
        (false, Some(file)) => {
            tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_writer(file)
                .with_ansi(false)
                .init();
        }
        _ => tracing_subscriber::fmt().with_env_filter(filter).init(),
    }
}

/// A one-shot sender command writes to the console, never to the receiver's log file: running it from
/// a script would otherwise truncate the log of the running receiver.
pub fn init_console_tracing(cli: &config::Cli) {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_filter(cli))
        .init();
}

/// Android has no terminal, and the app's Kotlin side passes its files directory so the Rust log lands
/// in the file the Export log action shares. Debug builds pass `-v` for protocol and TLS details; the
/// service can start and stop more than once per process.
#[cfg(target_os = "android")]
pub fn init_android_tracing(cli: &config::Cli, path: &std::path::Path) {
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_filter(cli))
        .with_writer(file)
        .with_ansi(false)
        .try_init();
}

/// The file a run with no terminal writes its log to, next to mpv's own log.
///
/// Created fresh rather than appended to: a log that grows for as long as the app is installed is a log
/// nobody reads, and what a report is about is one run.
fn log_file() -> Option<std::fs::File> {
    std::fs::File::create(std::env::temp_dir().join("openchromecast.log")).ok()
}

/// The core receiver: identity, mDNS, player backend, TLS listener. Runs until
/// the listener ends, Ctrl-C, or the tray requests shutdown.
pub async fn run_receiver(cli: config::Cli, shutdown: Arc<Notify>) -> Result<()> {
    let device_id = match &cli.device_id {
        Some(d) => d.clone(),
        // Full 128-bit UUID (32 hex chars): pychromecast explicitly ignores
        // devices whose `id` TXT is not a parseable UUID.
        None => uuid::Uuid::new_v4().simple().to_string(),
    };

    // What a Cast picker will show. The computer's own name unless the run said otherwise.
    let friendly_name = cli.friendly_name.clone().unwrap_or_else(computer_name);
    info!(
        "OpenChromecast {} on {} ({}): name '{}', model '{}', port {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        friendly_name,
        cli.model,
        cli.port
    );

    // --- Device identity (signing key + TLS certificate) ---
    let identity = crypto::Identity::load_or_generate(cli.cert.as_deref(), cli.key.as_deref())
        .context("failed to prepare device identity")?;
    info!(
        "device identity ready (auth cert {} bytes)",
        identity.auth_cert_der().len()
    );

    // --- mDNS advertisement ---
    // Non-fatal: if local-network privacy (macOS 15+) blocks multicast mDNS,
    // still run the receiver (TCP listener) and tell the user how to fix
    // discovery instead of silently dying.
    //
    // (No startup probe is needed to "trigger" the macOS Local Network
    // prompt — on stable macOS the first multicast mDNS send itself surfaces
    // it. A macOS 27 beta presentation bug suppressed the prompt entirely;
    // that is not fixable from the app.)
    let _mdns = match mdns::advertise(
        &friendly_name,
        &cli.model,
        &device_id,
        cli.port,
        cli.capabilities,
    ) {
        Ok(d) => {
            info!("advertising '{}' ({})", friendly_name, cli.model);
            Some(d)
        }
        Err(e) => {
            warn!(
                "mDNS advertisement failed: {e:#}. The device will NOT be \
                 discoverable. On macOS, open System Settings -> Privacy & \
                 Security -> Local Network and allow OpenChromecast, then \
                 restart the app."
            );
            None
        }
    };

    let player = select_player(&cli).await;

    // --- Shared state ---
    let shared = server::Shared {
        state: Arc::new(Mutex::new(state::AppState::default())),
        identity: Arc::new(identity),
        player,
    };

    // --- Cast V2 TLS listener ---
    let listener = TcpListener::bind(("0.0.0.0", cli.port))
        .await
        .with_context(|| format!("failed to bind port {}", cli.port))?;
    info!("listening for Cast V2 connections on port {}", cli.port);

    tokio::select! {
        r = server::run(listener, shared) => r?,
        _ = tokio::signal::ctrl_c() => {
            info!("received Ctrl-C, shutting down");
        }
        _ = shutdown.notified() => {
            info!("exit requested, shutting down");
        }
    }

    Ok(())
}

/// The player this run uses: ExoPlayer where a JNI bridge has been installed, mpv or VLC on a desktop, and
/// the null one when neither is there.
async fn select_player(cli: &config::Cli) -> player::PlayerHandle {
    #[cfg(target_os = "android")]
    if let Some(handle) = player::android::spawn() {
        info!("using the Android player (ExoPlayer)");
        return handle;
    }
    match cli.player.to_ascii_lowercase().as_str() {
        "none" => {
            info!("using null player (no media playback)");
            player::PlayerHandle::spawn_null()
        }
        "vlc" => {
            let path = resolve_vlc_path(&cli.vlc);
            info!("spawning VLC player ({path}), rc port {}", cli.vlc_port);
            match player::vlc::spawn(&path, cli.vlc_port).await {
                Ok(p) => p,
                Err(e) => {
                    warn!("VLC unavailable ({e:#}); falling back to null player");
                    player::PlayerHandle::spawn_null()
                }
            }
        }
        _ => {
            let mpv_path = resolve_mpv_path(&cli.mpv);
            let ipc = cli.ipc.clone().unwrap_or_else(default_ipc_path);
            info!("spawning mpv player ({mpv_path}), ipc {ipc}");
            match player::mpv::spawn(&mpv_path, &ipc).await {
                Ok(p) => p,
                Err(e) => {
                    warn!("mpv unavailable ({e:#}); falling back to null player");
                    player::PlayerHandle::spawn_null()
                }
            }
        }
    }
}

/// Platform-appropriate default mpv IPC endpoint.
fn default_ipc_path() -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\openchromecast-{}", std::process::id())
    }
    #[cfg(unix)]
    {
        // temp_dir() (not a hard-coded /tmp) so it lands in the app's writable
        // temp — under the Mac App Store sandbox /tmp is not writable and the
        // real path is the container's temp dir.
        std::env::temp_dir()
            .join(format!("openchromecast-{}.sock", std::process::id()))
            .display()
            .to_string()
    }
}

/// Resolve the mpv executable path: honor an explicit path (anything other
/// than the bare `mpv` default), then auto-detect well-known install
/// locations (e.g. the winget package dir), then fall back to PATH.
fn resolve_mpv_path(explicit: &str) -> String {
    if !explicit.is_empty() && explicit != "mpv" {
        return explicit.to_string();
    }
    // 1) mpv bundled inside the app (self-contained: users install nothing).
    if let Some(p) = bundled_mpv_path() {
        return p;
    }
    #[cfg(windows)]
    {
        if let Ok(root) = std::env::var("LOCALAPPDATA") {
            let packages = std::path::Path::new(&root).join(r"Microsoft\WinGet\Packages");
            if let Ok(entries) = std::fs::read_dir(&packages) {
                for entry in entries.flatten() {
                    let candidate = entry.path().join("mpv.exe");
                    if candidate.exists() {
                        return candidate.to_string_lossy().to_string();
                    }
                }
            }
        }
    }
    "mpv".to_string()
}

/// What this computer is called, as the platform's own interface calls it.
///
/// The *computer name*, not the DNS host name: `Yukari's MacBook Pro` is what the person in front of it
/// recognises, and `yukaris-macbook-pro.local` is what nobody does. Each platform keeps its own answer and
/// none of them is `gethostname`.
pub fn computer_name() -> String {
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("scutil")
        .args(["--get", "ComputerName"])
        .output()
    {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    #[cfg(windows)]
    if let Ok(name) = std::env::var("COMPUTERNAME")
        && !name.is_empty()
    {
        return name;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Ok(contents) = std::fs::read_to_string("/etc/hostname") {
        let name = contents.trim();
        if !name.is_empty() {
            return name.to_string();
        }
    }
    // A machine that will not say still has to be called something.
    "OpenChromecast".to_string()
}

/// Find a mpv shipped inside the app package (next to the executable, or in
/// the .app bundle's Resources on macOS). Returns `None` when not bundled.
fn bundled_mpv_path() -> Option<String> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    #[cfg(windows)]
    let candidates = [exe_dir.join("mpv").join("mpv.exe"), exe_dir.join("mpv.exe")];
    // Inside OpenChromecast.app: <exe_dir> = Contents/MacOS, so the bundled
    // player lives in Contents/Resources/mpv/.
    #[cfg(target_os = "macos")]
    let candidates = [
        exe_dir
            .join("..")
            .join("Resources")
            .join("mpv")
            .join("bin")
            .join("mpv"),
        exe_dir.join("..").join("Resources").join("mpv").join("mpv"),
        exe_dir.join("mpv"),
    ];
    #[cfg(not(any(windows, target_os = "macos")))]
    let candidates = [exe_dir.join("mpv"), exe_dir.join("mpv").join("mpv")];
    candidates
        .iter()
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().to_string())
}

/// Resolve the VLC executable path (explicit flag, else well-known locations).
fn resolve_vlc_path(explicit: &str) -> String {
    if !explicit.is_empty() {
        return explicit.to_string();
    }
    #[cfg(windows)]
    {
        const CANDIDATES: [&str; 2] = [
            r"C:\Program Files\VideoLAN\VLC\vlc.exe",
            r"C:\Program Files (x86)\VideoLAN\VLC\vlc.exe",
        ];
        for p in CANDIDATES {
            if std::path::Path::new(p).exists() {
                return p.to_string();
            }
        }
    }
    "vlc".to_string()
}
