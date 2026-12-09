//! Cross-platform system tray (Windows taskbar / macOS menu bar / Linux
//! StatusNotifier). Menu items:
//!
//! * **OpenChromecast** (title)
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
use anyhow::Result;
use std::sync::Arc;
use tokio::sync::Notify;
use tracing::{error, info};
#[cfg(not(target_os = "linux"))]
use tray_icon::TrayIcon;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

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
pub fn run(cli: Cli) -> Result<()> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    // Tray callbacks fire on the tray thread (the GTK thread on Linux), not on
    // the winit thread, so forward them through the event loop proxy.
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(move |event| {
        let _ = proxy.send_event(UserEvent::Menu(event));
    }));

    let mut app = TrayApp {
        cli,
        shutdown: Arc::new(Notify::new()),
        #[cfg(not(target_os = "linux"))]
        tray: None,
        #[cfg(not(target_os = "linux"))]
        start_item: None,
        auto: None,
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
        spawn_gtk_tray(start_checked);

        #[cfg(not(target_os = "linux"))]
        {
            let (menu, start_item) = build_menu(start_checked)?;
            self.start_item = Some(start_item);
            let builder = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("OpenChromecast")
                .with_icon(make_icon());
            // macOS menu-bar icons are monochrome templates; the system
            // recolours them to match the menu bar (light/dark).
            #[cfg(target_os = "macos")]
            let builder = builder.with_icon_as_template(true);
            self.tray = Some(builder.build()?);
        }

        // --- Receiver on a background tokio runtime ---
        let cli = self.cli.clone();
        let shutdown = self.shutdown.clone();
        std::thread::spawn(move || {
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
        });

        info!("tray + receiver started (pid {})", std::process::id());
        Ok(())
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
fn build_menu(start_checked: bool) -> Result<(Menu, CheckMenuItem)> {
    let menu = Menu::new();
    let title = MenuItem::with_id("title", "OpenChromecast", false, None);
    let start_item =
        CheckMenuItem::with_id(ID_START, "Start with system", true, start_checked, None);
    let exit_item = MenuItem::with_id(ID_EXIT, "Exit", true, None);
    menu.append_items(&[
        &title,
        &PredefinedMenuItem::separator(),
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
fn spawn_gtk_tray(start_checked: bool) {
    std::thread::spawn(move || {
        if let Err(e) = gtk::init() {
            error!("GTK init failed; tray icon disabled: {e}");
            return;
        }
        let (menu, _start_item) = match build_menu(start_checked) {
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

/// The colorful "cast dot": a blue circle with a punched white ring. Used as
/// the Windows/Linux tray icon and as the packaged `.app` icon.
/// The app's mark: a cast glyph - a screen, and the waves a device sends to it - white on the icon's blue.
///
/// Drawn as distances rather than sampled from a bitmap, so the same function serves a 16-pixel tray icon and
/// a 1024-pixel package icon, and the Android adaptive foreground is the same shape as a vector.
pub fn cast_icon_rgba(size: u32) -> Vec<u8> {
    let pixels = size as f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            // Three samples per axis: the glyph is thin at 16 px and a hard edge would break it up.
            let mut background = 0.0;
            let mut glyph = 0.0;
            const SAMPLES: u32 = 3;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let fx = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / pixels;
                    let fy = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / pixels;
                    background +=
                        cover(sd_rounded_rect(fx, fy, 0.5, 0.5, 0.44, 0.44, 0.20), pixels);
                    glyph += cover(mark(fx, fy), pixels);
                }
            }
            let n = (SAMPLES * SAMPLES) as f32;
            let background = background / n;
            let glyph = (glyph / n).min(1.0) * background;
            let idx = ((y * size + x) * 4) as usize;
            // Blue underneath, white where the mark is; the two are mixed before alpha so the edge does not
            // pick up the blue through a white pixel.
            let mix = |blue: u8| (blue as f32 * (1.0 - glyph) + 255.0 * glyph) as u8;
            rgba[idx] = mix(0x42);
            rgba[idx + 1] = mix(0x85);
            rgba[idx + 2] = mix(0xF4);
            rgba[idx + 3] = (background * 255.0) as u8;
        }
    }
    rgba
}

/// How much of a pixel a shape covers, from its signed distance in normalized units.
fn cover(distance: f32, pixels: f32) -> f32 {
    (0.5 - distance * pixels).clamp(0.0, 1.0)
}

/// Signed distance to a rounded rectangle: negative inside.
fn sd_rounded_rect(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, radius: f32) -> f32 {
    let qx = (x - cx).abs() - (hw - radius);
    let qy = (y - cy).abs() - (hh - radius);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - radius
}

/// The mark is designed on the 24-unit grid the cast icon has always been drawn on, then placed by its own
/// bounding box: the dot reaches further left than the screen and the waves leave the bottom edge, so the
/// coordinates alone are not centred even when they look it.
const MARK_MARGIN: f32 = 0.19;

/// Where the mark actually is, found by sampling it once.
fn mark_bounds() -> (f32, f32, f32, f32) {
    static BOUNDS: std::sync::OnceLock<(f32, f32, f32, f32)> = std::sync::OnceLock::new();
    *BOUNDS.get_or_init(|| {
        let (mut min_x, mut min_y) = (f32::MAX, f32::MAX);
        let (mut max_x, mut max_y) = (f32::MIN, f32::MIN);
        let steps = 512;
        for y in 0..steps {
            for x in 0..steps {
                let fx = (x as f32 + 0.5) / steps as f32;
                let fy = (y as f32 + 0.5) / steps as f32;
                if cast_glyph(fx, fy) < 0.0 {
                    min_x = min_x.min(fx);
                    min_y = min_y.min(fy);
                    max_x = max_x.max(fx);
                    max_y = max_y.max(fy);
                }
            }
        }
        (min_x, min_y, max_x, max_y)
    })
}

/// The mark, centred in the unit square with the same margin on every side.
fn mark(x: f32, y: f32) -> f32 {
    let (min_x, min_y, max_x, max_y) = mark_bounds();
    let (cx, cy) = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
    let extent = (max_x - min_x).max(max_y - min_y);
    let scale = (1.0 - 2.0 * MARK_MARGIN) / extent;
    cast_glyph((x - 0.5) / scale + cx, (y - 0.5) / scale + cy)
}

/// The cast mark on the 24-unit grid: a screen whose lower-left corner is open with square ends, two
/// quarter bands and the dot growing out of that corner.
fn cast_glyph(x: f32, y: f32) -> f32 {
    let u = x * 24.0;
    let v = y * 24.0;

    // The screen: an outline from (3,3) to (21,19), two units wide, rounded at the corners.
    let outline = sd_rounded_rect(u, v, 12.0, 11.0, 9.0, 8.0, 1.5).abs() - 1.0;
    // The opening: the outline stops at x = 16 along the bottom and y = 8 down the left, so its ends are
    // square, not cut diagonally by a circle.
    let opening = sd_rounded_rect(u, v, 8.5, 14.5, 7.5, 6.5, 0.0);
    let screen = if opening < 0.0 { f32::MAX } else { outline };

    // The waves: quarter bands at radii 5..7 and 9..11 around (1,21), and the quarter dot inside radius 3.
    let du = u - 1.0;
    let dv = v - 21.0;
    let radius = (du * du + dv * dv).sqrt();
    let mut mark = screen;
    if du >= 0.0 && dv <= 0.0 {
        mark = mark
            .min((radius - 6.0).abs() - 1.0)
            .min((radius - 10.0).abs() - 1.0)
            .min(radius - 3.0);
    }
    mark
}

/// macOS menu-bar icons must be monochrome "template" images (black + alpha);
/// the system recolours them for light/dark menu bars. Just a black disc.
#[cfg(target_os = "macos")]
fn macos_template_rgba(size: u32) -> Vec<u8> {
    let pixels = size as f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let mut coverage = 0.0;
            const SAMPLES: u32 = 3;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let fx = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / pixels;
                    let fy = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / pixels;
                    // The template is the mark alone, with a little air around it for the menu bar.
                    coverage += cover(mark(fx, fy), pixels);
                }
            }
            let idx = ((y * size + x) * 4) as usize;
            rgba[idx] = 0;
            rgba[idx + 1] = 0;
            rgba[idx + 2] = 0;
            rgba[idx + 3] = (coverage / (SAMPLES * SAMPLES) as f32 * 255.0) as u8;
        }
    }
    rgba
}

fn make_icon() -> Icon {
    #[cfg(target_os = "macos")]
    let rgba = macos_template_rgba(64);
    #[cfg(not(target_os = "macos"))]
    let rgba = cast_icon_rgba(64);
    Icon::from_rgba(rgba, 64, 64).expect("valid RGBA icon")
}

/// Packaging helper: render the app icon to a 1024px PNG file.
pub fn write_icon_png(path: &std::path::Path) -> Result<()> {
    const SIZE: u32 = 1024;
    let rgba = cast_icon_rgba(SIZE);
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, SIZE, SIZE);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&rgba)?;
    Ok(())
}

/// Packaging helper: write a multi-size `.ico` of the app icon (used as the
/// Windows executable's embedded icon resource, via `build.rs`/`winres`).
pub fn write_icon_ico(path: &std::path::Path) -> Result<()> {
    use ico::{IconDir, IconDirEntry, IconImage, ResourceType};
    let mut dir = IconDir::new(ResourceType::Icon);
    for size in [16u32, 24, 32, 48, 64, 128, 256] {
        let rgba = cast_icon_rgba(size);
        let img = IconImage::from_rgba_data(size, size, rgba);
        // encode() derives the entry size from the image (256 -> 0 on write).
        let entry = IconDirEntry::encode(&img)?;
        dir.add_entry(entry);
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    dir.write(file)?;
    Ok(())
}
