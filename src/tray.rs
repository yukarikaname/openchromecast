//! Cross-platform system tray (Windows taskbar / macOS menu bar / Linux
//! StatusNotifier). Menu items:
//!
//! * **OpenChromecast** (title)
//! * **Receiver name…** — changes and persists the Cast picker name
//! * **Start with system** — toggles launch-at-login (auto-launch)
//! * **Exit** — requests shutdown of the Cast receiver and quits
//!
//! The tray owns the winit event loop on the main thread (required on macOS);
//! the receiver itself runs on a background tokio runtime.
//!
//! On Linux winit talks to X11/Wayland directly and never initializes GTK, but
//! the tray (`libappindicator`) needs an initialized GTK and a running GTK main
//! loop. The tray therefore gets its own GTK thread there (see
//! `spawn_gtk_tray`); menu events are forwarded back into winit with an
//! `EventLoopProxy`.

use crate::config::Cli;
use crate::icon::make_icon;
pub use crate::icon::{write_icon_ico, write_icon_png};
use anyhow::Result;
use std::sync::Arc;
use tokio::sync::Notify;
use tracing::{error, info};
#[cfg(not(target_os = "linux"))]
use tray_icon::TrayIcon;
use tray_icon::TrayIconBuilder;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

const ID_RENAME: &str = "receiver-name";
const ID_START: &str = "start-with-system";
const ID_EXIT: &str = "exit";

/// A tray event forwarded from the platform tray thread into the winit event
/// loop, so a click actually wakes the loop (it would otherwise sit in
/// `ControlFlow::Wait` forever and never service the event).
#[derive(Debug)]
enum UserEvent {
    Menu(MenuEvent),
}

/// Run the tray + receiver. Blocks until the user picks Exit.
pub fn run(cli: Cli, name_editable: bool) -> Result<()> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    // Tray callbacks fire on the tray thread (the GTK thread on Linux), not on
    // the winit thread, so forward them through the event loop proxy.
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |event| {
        let _ = proxy.send_event(UserEvent::Menu(event));
    })));

    let mut app = TrayApp {
        cli,
        shutdown: Arc::new(Notify::new()),
        #[cfg(not(target_os = "linux"))]
        tray: None,
        #[cfg(not(target_os = "linux"))]
        start_item: None,
        auto: None,
        receiver: None,
        name_editable,
        started: false,
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct TrayApp {
    cli: Cli,
    shutdown: Arc<Notify>,
    /// On Windows/macOS the tray lives on the winit/main thread; on Linux it is
    /// owned by the dedicated GTK thread (`spawn_gtk_tray`).
    #[cfg(not(target_os = "linux"))]
    tray: Option<TrayIcon>,
    #[cfg(not(target_os = "linux"))]
    start_item: Option<CheckMenuItem>,
    auto: Option<auto_launch::AutoLaunch>,
    receiver: Option<std::thread::JoinHandle<()>>,
    name_editable: bool,
    started: bool,
}

impl ApplicationHandler<UserEvent> for TrayApp {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {
        if self.started {
            return;
        }
        self.started = true;
        if let Err(e) = self.setup() {
            error!("failed to start tray + receiver: {e:#}");
        }
    }

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        _event: WindowEvent,
    ) {
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Menu(menu) => self.handle_menu(event_loop, menu),
        }
    }
}

impl TrayApp {
    fn setup(&mut self) -> Result<()> {
        self.auto = build_auto_launch();
        let start_checked = self
            .auto
            .as_ref()
            .map(|a| a.is_enabled().unwrap_or(false))
            .unwrap_or(false);

        // --- Tray icon ---
        // Linux: winit does not run a GTK loop, so the tray gets its own GTK
        // thread (GTK must be initialized there, and gtk::main() must run for
        // the AppIndicator to show up).
        #[cfg(target_os = "linux")]
        spawn_gtk_tray(start_checked, self.name_editable);

        #[cfg(not(target_os = "linux"))]
        {
            let (menu, start_item) = build_menu(start_checked, self.name_editable)?;
            self.start_item = Some(start_item);
            let builder = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("OpenChromecast");
            // macOS menu-bar icons are monochrome templates; the system
            // recolours them to match the menu bar (light/dark).
            #[cfg(target_os = "macos")]
            let builder = builder.with_icon_templated(make_icon());
            #[cfg(not(target_os = "macos"))]
            let builder = builder.with_icon(make_icon());
            self.tray = Some(builder.build()?);
        }

        self.start_receiver();

        info!("tray + receiver started (pid {})", std::process::id());
        Ok(())
    }

    fn start_receiver(&mut self) {
        let cli = self.cli.clone();
        let shutdown = self.shutdown.clone();
        self.receiver = Some(std::thread::spawn(move || {
            let rt = match tokio::runtime::Runtime::new() {
                Ok(r) => r,
                Err(e) => {
                    error!("failed to start tokio runtime: {e}");
                    return;
                }
            };
            if let Err(e) = rt.block_on(crate::run_receiver(cli, shutdown)) {
                error!("receiver exited with error: {e:#}");
            }
        }));
    }

    fn rename_receiver(&mut self) {
        let current = self
            .cli
            .friendly_name
            .clone()
            .unwrap_or_else(openchromecast::computer_name);
        let Some(input) = tinyfiledialogs::input_box(
            "Receiver name",
            "Name in the Cast picker (empty = computer name). Saving restarts the receiver:",
            &current,
        ) else {
            return;
        };
        match crate::settings::save_name(&input) {
            Ok(name) => {
                self.cli.friendly_name = name;
                self.shutdown.notify_waiters();
                if let Some(receiver) = self.receiver.take()
                    && receiver.join().is_err()
                {
                    error!("receiver thread panicked during a rename");
                }
                self.shutdown = Arc::new(Notify::new());
                self.start_receiver();
            }
            Err(error) => {
                error!("cannot save the receiver name: {error:#}");
                tinyfiledialogs::message_box_ok(
                    "Receiver name",
                    &format!("Could not save the name: {error}"),
                    tinyfiledialogs::MessageBoxIcon::Error,
                );
            }
        }
    }

    fn handle_menu(&mut self, event_loop: &ActiveEventLoop, event: MenuEvent) {
        match event.id.0.as_str() {
            ID_START => {
                if let Some(a) = &self.auto {
                    let enable = !a.is_enabled().unwrap_or(false);
                    let result = if enable { a.enable() } else { a.disable() };
                    if let Err(e) = result {
                        error!("autostart toggle failed: {e}");
                    }
                    // GTK toggles the check item on click by itself; Windows
                    // and macOS need an explicit update.
                    #[cfg(not(target_os = "linux"))]
                    {
                        if let Some(item) = &self.start_item {
                            item.set_checked(enable);
                        }
                    }
                    info!("start with system: {enable}");
                }
            }
            ID_RENAME => self.rename_receiver(),
            ID_EXIT => {
                info!("exit requested");
                self.shutdown.notify_waiters();
                event_loop.exit();
            }
            other => info!("unhandled menu item: {other}"),
        }
    }
}

/// Build the tray context menu. Returns the menu plus the "Start with system"
/// check item so the caller can keep it in sync (Linux does not need it: GTK
/// toggles the check state on click by itself).
fn build_menu(start_checked: bool, name_editable: bool) -> Result<(Menu, CheckMenuItem)> {
    let menu = Menu::new();
    let title = MenuItem::with_id("title", "OpenChromecast", false, None);
    let rename_item = MenuItem::with_id(ID_RENAME, "Receiver name…", name_editable, None);
    let start_item =
        CheckMenuItem::with_id(ID_START, "Start with system", true, start_checked, None);
    let exit_item = MenuItem::with_id(ID_EXIT, "Exit", true, None);
    menu.append_items(&[
        &title,
        &PredefinedMenuItem::separator(),
        &rename_item,
        &start_item,
        &PredefinedMenuItem::separator(),
        &exit_item,
    ])?;
    Ok((menu, start_item))
}

/// Linux only: run the tray on a dedicated GTK thread.
///
/// winit uses X11/Wayland directly and never initializes GTK, but the tray
/// (`libappindicator`) needs an initialized GTK and a running GTK main loop.
/// `gtk::main()` blocks forever, so this thread owns the tray for the lifetime
/// of the process.
#[cfg(target_os = "linux")]
fn spawn_gtk_tray(start_checked: bool, name_editable: bool) {
    std::thread::spawn(move || {
        if let Err(e) = gtk::init() {
            error!("GTK init failed; tray icon disabled: {e}");
            return;
        }
        let (menu, _start_item) = match build_menu(start_checked, name_editable) {
            Ok(v) => v,
            Err(e) => {
                error!("failed to build tray menu: {e:#}");
                return;
            }
        };
        // Kept alive until `gtk::main()` (which never returns); dropping it
        // would remove the tray icon.
        let _tray = match TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("OpenChromecast")
            .with_icon(make_icon())
            .build()
        {
            Ok(t) => t,
            Err(e) => {
                error!("failed to create tray icon: {e:#}");
                return;
            }
        };
        gtk::main();
    });
}

/// Build an auto-launch handle from the current executable, preserving the
/// process args (minus `--no-tray` so a login start still shows the tray).
fn build_auto_launch() -> Option<auto_launch::AutoLaunch> {
    let exe = std::env::current_exe().ok()?;
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--no-tray")
        .collect();
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name("OpenChromecast")
        .set_app_path(&exe.to_string_lossy())
        .set_args(&args)
        .build()
        .ok()
}
