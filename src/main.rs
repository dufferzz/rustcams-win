#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anpr;
mod app;
mod cuda_gl;
mod config;
mod gate;
mod gst_env;
mod gst_link;
mod http_client;
mod layout;
mod listen;
mod log_buffer;
mod nvr;
mod ptz;
mod redact;
mod sensors;
mod stats;
mod stream;
mod update;
mod views;

use app::ViewerApp;
use config::{app_screen_title, default_cameras_toml, AppConfig, LINUX_CONFIG_DIR};
use eframe::egui;
use log_buffer::LogBuffer;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

// Hybrid laptops: keep OpenGL on the NVIDIA GPU so CUDA–GL interop can run.
#[cfg(windows)]
#[no_mangle]
#[used]
pub static NvOptimusEnablement: u32 = 1;
#[cfg(windows)]
#[no_mangle]
#[used]
pub static AmdPowerXpressRequestHighPerformance: i32 = 1;

fn log_ansi_enabled() -> bool {
    // Plain text by default on Windows — cmd.exe / redirected consoles often
    // print raw ESC sequences (shown as "←[32m" etc). Opt in with RUSTCAMS_LOG_ANSI=1.
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    if matches!(
        std::env::var("RUSTCAMS_LOG_ANSI").ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE")
    ) {
        return true;
    }
    if cfg!(windows) {
        return false;
    }
    use std::io::IsTerminal;
    std::io::stderr().is_terminal()
}

fn load_app_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/icon.png");
    let image = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

fn ui_file_log_enabled(config_path: &std::path::Path) -> bool {
    let ui_path = config_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("ui.toml");
    std::fs::read_to_string(ui_path)
        .ok()
        .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
        .and_then(|v| v.get("file_log").and_then(|x| x.as_bool()))
        .unwrap_or(false)
}

fn log_host_memory() {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    let total_gb = sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    let avail_gb = sys.available_memory() as f64 / (1024.0 * 1024.0 * 1024.0);
    tracing::info!(
        ram_total_gb = format!("{total_gb:.1}"),
        ram_avail_gb = format!("{avail_gb:.1}"),
        "host memory"
    );
}

fn main() -> eframe::Result<()> {
    let log_buffer = LogBuffer::new(2000);
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_ansi(log_ansi_enabled())
        .with_writer(log_buffer.make_writer())
        .init();

    if std::env::var_os("RUSTCAMS_DEBUG").is_some() {
        tracing::info!(
            "RUSTCAMS_DEBUG set — perf overlay on; summaries every 5s. Tip: RUST_LOG=rustcams=debug (avoid GST_DEBUG; it can log RTSP credentials)"
        );
    }

    let config_from_cli = std::env::args().nth(1).is_some();
    let config_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(default_cameras_toml);
    let config_path = config::absolute_path(config_path);
    let log_path = config_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("citadel.log");
    if ui_file_log_enabled(&config_path) {
        log_buffer.attach_file(&log_path);
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0),
        file_log = log_buffer.file_logging(),
        log = %log_path.display(),
        "citadel starting"
    );
    log_host_memory();
    match std::env::current_dir() {
        Ok(cwd) => tracing::info!(
            cwd = %cwd.display(),
            path = %config_path.display(),
            from_cli = config_from_cli,
            exists = config_path.is_file(),
            "config path"
        ),
        Err(err) => tracing::info!(
            path = %config_path.display(),
            from_cli = config_from_cli,
            exists = config_path.is_file(),
            "config path (cwd unavailable: {err})"
        ),
    }

    let (raw_cfg, cfg, config_warning) = AppConfig::read_for_app(&config_path);

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1440.0, 900.0])
        .with_maximized(true)
        .with_app_id(LINUX_CONFIG_DIR)
        .with_title(app_screen_title(&cfg.viewer.app_name, None));
    if let Some(icon) = load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };

    eframe::run_native(
        "citadel-cctv",
        options,
        Box::new(move |cc| {
            app::icons::install(&cc.egui_ctx);
            match ViewerApp::new(
                raw_cfg,
                cfg,
                config_path,
                config_from_cli,
                config_warning,
                log_buffer,
            ) {
                Ok(app) => Ok(Box::new(app)),
                Err(err) => Err(err.into()),
            }
        }),
    )
}
