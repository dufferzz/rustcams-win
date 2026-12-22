use super::icons;
use super::ViewerApp;
use crate::config::{AppConfig, NvrConfig, StreamType};
use crate::layout::FitMode;
use eframe::egui;
use egui::Color32;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tracing::{info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SettingsTab {
    #[default]
    Nvr,
    Gates,
    Anpr,
    Display,
    Controller,
    Diagnostics,
    About,
}

/// Typed decode-width fields. These stay separate from the live stream tiers
/// until the user presses Enter or Apply.
#[derive(Debug, Clone)]
pub(super) struct DecodeWidthDrafts {
    pub decode_1: String,
    pub decode_1_hd: String,
    pub decode_2: String,
    pub decode_2_hd: String,
    pub decode_2x2: String,
    pub decode_2x2_hd: String,
    pub decode_3x3: String,
    pub decode_4x4: String,
    pub decode_5x5: String,
    pub decode_6x5: String,
    pub decode_6x6: String,
}

impl DecodeWidthDrafts {
    #[allow(clippy::too_many_arguments)]
    pub fn from_values(
        decode_1: i32,
        decode_1_hd: i32,
        decode_2: i32,
        decode_2_hd: i32,
        decode_2x2: i32,
        decode_2x2_hd: i32,
        decode_3x3: i32,
        decode_4x4: i32,
        decode_5x5: i32,
        decode_6x5: i32,
        decode_6x6: i32,
    ) -> Self {
        Self {
            decode_1: decode_1.to_string(),
            decode_1_hd: decode_1_hd.to_string(),
            decode_2: decode_2.to_string(),
            decode_2_hd: decode_2_hd.to_string(),
            decode_2x2: decode_2x2.to_string(),
            decode_2x2_hd: decode_2x2_hd.to_string(),
            decode_3x3: decode_3x3.to_string(),
            decode_4x4: decode_4x4.to_string(),
            decode_5x5: decode_5x5.to_string(),
            decode_6x5: decode_6x5.to_string(),
            decode_6x6: decode_6x6.to_string(),
        }
    }
}

/// Default selection / outline blue (`rgb(140, 200, 255)`).
pub const DEFAULT_ACCENT: Color32 = Color32::from_rgb(140, 200, 255);
pub const PANEL_BG: Color32 = Color32::from_rgb(16, 18, 23);
pub const CANVAS_BG: Color32 = Color32::from_rgb(7, 8, 11);
pub const STATUS_BG: Color32 = Color32::from_rgb(13, 15, 19);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryGroup {
    pub name: String,
    #[serde(default = "default_true")]
    pub open: bool,
    /// Camera ids in display order within this group.
    #[serde(default)]
    pub cameras: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiPrefs {
    #[serde(default = "default_accent_hex")]
    pub accent: String,
    #[serde(default = "default_outline_width")]
    pub outline_width: f32,
    /// Scale factor for UI fonts and icons (1.0 = default).
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_true")]
    pub camera_list_open: bool,
    /// Kept so existing `ui.toml` files still load; the sidebar stays open.
    #[serde(default = "default_true")]
    #[allow(dead_code)]
    pub sidebar_open: bool,
    /// Camera library side panel width (pixels).
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    /// Height of the PTZ / Presets panel under the camera list (pixels).
    #[serde(default = "default_sidebar_controls_height")]
    pub sidebar_controls_height: f32,
    /// Name of the last selected view; restored on launch if it still exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_view: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_aux_view: Option<String>,
    /// Contain / cover / fill. If omitted, `cameras.toml` `[viewer] default_fit` is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
    /// Append `stutter-stats.log` next to cameras.toml (~2s). Off by default.
    #[serde(default)]
    pub stutter_log_file: bool,
    /// Write `citadel.log` next to cameras.toml. Off by default.
    #[serde(default)]
    pub file_log: bool,
    /// Linux AppImage: query GitHub Releases on launch; confirm before download.
    #[serde(default = "default_true")]
    pub check_updates: bool,
    /// Last skipped update version (`0.3.0`); stay quiet until a newer tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped_update: Option<String>,
    /// Named camera-library groups with manual order (drag-and-drop).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub library_groups: Vec<LibraryGroup>,
    #[serde(default = "default_w1")]
    pub decode_1: i32,
    #[serde(default = "default_w1_hd")]
    pub decode_1_hd: i32,
    #[serde(default = "default_w2")]
    pub decode_2: i32,
    #[serde(default = "default_w2_hd")]
    pub decode_2_hd: i32,
    #[serde(default = "default_w2x2")]
    pub decode_2x2: i32,
    #[serde(default = "default_w2x2_hd")]
    pub decode_2x2_hd: i32,
    #[serde(default = "default_w3")]
    pub decode_3x3: i32,
    #[serde(default = "default_w4")]
    pub decode_4x4: i32,
    #[serde(default = "default_w5")]
    pub decode_5x5: i32,
    #[serde(default = "default_w6x5")]
    pub decode_6x5: i32,
    #[serde(default = "default_w6")]
    pub decode_6x6: i32,
    /// Set after NVDEC 1×1 / fullscreen widths have been seeded from the monitor size.
    #[serde(default)]
    pub decode_widths_from_screen: bool,
    /// software | nvdec | hardware. `RUSTCAMS_DECODE` overrides when set.
    #[serde(default)]
    pub decode_backend: crate::gst_link::DecodeBackend,
    /// Cheaper decode, scale, and UI for weak CPUs / iGPUs.
    #[serde(default)]
    pub low_perf: bool,
    /// Grid FPS cap while low performance mode is on.
    #[serde(default = "default_low_perf_fps")]
    pub low_perf_fps: i32,
    /// Keep off-screen grid cameras decoding during camera fullscreen.
    /// On by default so leaving fullscreen is instant (especially with NVDEC).
    #[serde(default = "default_true")]
    pub background_streams: bool,
    /// Play RTSP audio for the selected camera (toolbar speaker). Off by default.
    #[serde(default)]
    pub audio_enabled: bool,
    /// Ignore left-stick deflection below this (0–1). Left stick pans and tilts.
    #[serde(default = "default_stick_deadzone")]
    pub stick_deadzone: f32,
    /// Ignore shoulder / trigger pressure below this (0–1). LT/RT and L2/R2 zoom.
    #[serde(default = "default_shoulder_deadzone")]
    pub shoulder_deadzone: f32,
}

fn default_accent_hex() -> String {
    color_to_hex(DEFAULT_ACCENT)
}

fn default_true() -> bool {
    true
}

fn default_sidebar_width() -> f32 {
    220.0
}

pub fn clamp_sidebar_width(w: f32) -> f32 {
    w.clamp(160.0, 360.0)
}

/// Default fits the PTZ pad (tabs + label + 5×3 button grid) without wasted space.
fn default_sidebar_controls_height() -> f32 {
    280.0
}

pub fn clamp_sidebar_controls_height(h: f32) -> f32 {
    h.clamp(140.0, 520.0)
}

fn default_outline_width() -> f32 {
    3.0
}

fn default_ui_scale() -> f32 {
    1.0
}

fn default_stick_deadzone() -> f32 {
    0.2
}

fn default_shoulder_deadzone() -> f32 {
    0.05
}

pub fn clamp_deadzone(z: f32) -> f32 {
    z.clamp(0.0, 0.9)
}

pub fn clamp_ui_scale(s: f32) -> f32 {
    s.clamp(0.75, 1.75)
}


pub fn default_w1() -> i32 {
    640
}
pub fn default_w1_hd() -> i32 {
    1280
}

/// v0.3.14 software / Auto hardware ceiling. NVDEC may go higher.
pub fn software_decode_width_cap() -> i32 {
    1920
}

/// Long edge of the current monitor, used as the NVDEC 1×1 and fullscreen decode cap.
pub fn screen_decode_width(width_px: i32, height_px: i32) -> i32 {
    clamp_decode_width(width_px.max(height_px))
}

pub fn settings_screen_width(screen_px: i32) -> i32 {
    if screen_px >= 160 {
        clamp_decode_width(screen_px)
    } else {
        clamp_decode_width(1920)
    }
}

/// NVDEC first-run / legacy 1×1 widths. Custom values stay as saved.
pub fn seed_single_view_widths(decode_1: i32, decode_1_hd: i32, screen_px: i32) -> (i32, i32) {
    let screen = clamp_decode_width(screen_px);
    let one = if decode_1 == default_w1() {
        screen
    } else {
        clamp_decode_width(decode_1)
    };
    // 1280 was the old HD default. 1920 was the old clamp ceiling.
    let hd = if matches!(decode_1_hd, 1280 | 1920) {
        screen
    } else {
        clamp_decode_width(decode_1_hd)
    };
    (one, hd)
}

/// Put 1×1 / fullscreen software widths back to the v0.3.14 defaults.
pub fn restore_software_single_view_widths(
    decode_1: i32,
    decode_1_hd: i32,
    from_screen: bool,
    screen_px: i32,
) -> (i32, i32) {
    let screen = if screen_px >= 160 {
        clamp_decode_width(screen_px)
    } else {
        0
    };
    let seeded = from_screen
        || decode_1 == screen
        || decode_1_hd == screen
        || decode_1 > software_decode_width_cap()
        || decode_1_hd > software_decode_width_cap();
    if seeded {
        (default_w1(), default_w1_hd())
    } else {
        (
            clamp_decode_width(decode_1).min(software_decode_width_cap()),
            clamp_decode_width(decode_1_hd).min(software_decode_width_cap()),
        )
    }
}

pub fn nvdec_backend(backend: crate::gst_link::DecodeBackend) -> bool {
    crate::gst_link::DecodeBackend::resolve(backend) == crate::gst_link::DecodeBackend::Nvdec
}

/// Decode-width ceiling for the active backend.
pub fn decode_width_cap_for(backend: crate::gst_link::DecodeBackend) -> i32 {
    if nvdec_backend(backend) {
        7680
    } else {
        software_decode_width_cap()
    }
}

/// Low-performance long-edge cap for a layout tier.
pub fn low_perf_width_cap(layout_one: bool, hd_or_fullscreen: bool, dense: bool) -> i32 {
    if hd_or_fullscreen {
        960
    } else if layout_one {
        480
    } else if dense {
        256
    } else {
        400
    }
}

pub fn default_low_perf_fps() -> i32 {
    10
}

pub fn clamp_low_perf_fps(fps: i32) -> i32 {
    fps.clamp(5, 25)
}

pub fn low_perf_fps_cap(hd_or_fullscreen: bool, grid_fps: i32) -> i32 {
    let grid = clamp_low_perf_fps(grid_fps);
    if hd_or_fullscreen {
        grid.max(15).min(30)
    } else {
        grid
    }
}

pub fn default_w2() -> i32 {
    640
}
pub fn default_w2_hd() -> i32 {
    960
}
pub fn default_w2x2() -> i32 {
    640
}
pub fn default_w2x2_hd() -> i32 {
    640
}
pub fn default_w3() -> i32 {
    480
}
pub fn default_w4() -> i32 {
    400
}
pub fn default_w5() -> i32 {
    352
}
/// Same column count as 6×6, so the same long-edge budget.
pub fn default_w6x5() -> i32 {
    288
}
pub fn default_w6() -> i32 {
    288
}

pub fn clamp_decode_width(w: i32) -> i32 {
    w.clamp(160, 7680)
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            accent: default_accent_hex(),
            outline_width: default_outline_width(),
            ui_scale: default_ui_scale(),
            camera_list_open: true,
            sidebar_open: true,
            sidebar_width: default_sidebar_width(),
            sidebar_controls_height: default_sidebar_controls_height(),
            last_view: None,
            last_aux_view: None,
            fit: None,
            stutter_log_file: false,
            file_log: false,
            check_updates: true,
            skipped_update: None,
            library_groups: Vec::new(),
            decode_1: default_w1(),
            decode_1_hd: default_w1_hd(),
            decode_2: default_w2(),
            decode_2_hd: default_w2_hd(),
            decode_2x2: default_w2x2(),
            decode_2x2_hd: default_w2x2_hd(),
            decode_3x3: default_w3(),
            decode_4x4: default_w4(),
            decode_5x5: default_w5(),
            decode_6x5: default_w6x5(),
            decode_6x6: default_w6(),
            decode_widths_from_screen: false,
            decode_backend: crate::gst_link::DecodeBackend::Software,
            low_perf: false,
            low_perf_fps: default_low_perf_fps(),
            background_streams: true,
            audio_enabled: false,
            stick_deadzone: default_stick_deadzone(),
            shoulder_deadzone: default_shoulder_deadzone(),
        }
    }
}

impl UiPrefs {
    pub fn path_next_to(config_path: &Path) -> PathBuf {
        config_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("ui.toml")
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        if let Ok(text) = toml::to_string_pretty(self) {
            let _ = crate::config::write_secret_file(path, text.as_bytes());
        }
    }

    pub fn accent_color(&self) -> Color32 {
        parse_hex_color(&self.accent).unwrap_or(DEFAULT_ACCENT)
    }

    pub fn outline_width(&self) -> f32 {
        self.outline_width.clamp(1.0, 16.0)
    }

    pub fn ui_scale(&self) -> f32 {
        clamp_ui_scale(self.ui_scale)
    }
}

pub fn parse_hex_color(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

pub fn color_to_hex(c: Color32) -> String {
    let [r, g, b, _] = c.to_array();
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub fn mix_rgb(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, _] = a.to_array();
    let [br, bg, bb, _] = b.to_array();
    let m = |x: u8, y: u8| (f32::from(x) * (1.0 - t) + f32::from(y) * t).round() as u8;
    Color32::from_rgb(m(ar, br), m(ag, bg), m(ab, bb))
}

impl ViewerApp {
    pub(super) fn apply_accent_visuals(&self, ctx: &egui::Context) {
        super::theme::apply(ctx, self.accent, self.ui_scale, !self.low_perf);
    }

    /// Scale a hardcoded label/icon size by the Display UI scale.
    pub(super) fn scaled_font(&self, base: f32) -> egui::FontId {
        egui::FontId::proportional(base * clamp_ui_scale(self.ui_scale))
    }

    pub(super) fn save_ui_prefs(&self) {
        let aux_name = self.views.views.get(self.aux_view).map(|v| v.name.clone());
        UiPrefs {
            accent: color_to_hex(self.accent),
            outline_width: self.outline_width,
            ui_scale: clamp_ui_scale(self.ui_scale),
            camera_list_open: self.camera_list_open,
            sidebar_open: true,
            sidebar_width: clamp_sidebar_width(self.sidebar_width),
            sidebar_controls_height: clamp_sidebar_controls_height(self.sidebar_controls_height),
            last_view: Some(self.views.active_view().name.clone()),
            last_aux_view: aux_name,
            fit: Some(self.fit.as_str().to_string()),
            stutter_log_file: self.stutter_log_file,
            file_log: self.file_log,
            check_updates: self.check_updates,
            skipped_update: self.skipped_update.clone(),
            library_groups: self.library_groups.clone(),
            decode_1: self.decode_1,
            decode_1_hd: self.decode_1_hd,
            decode_2: self.decode_2,
            decode_2_hd: self.decode_2_hd,
            decode_2x2: self.decode_2x2,
            decode_2x2_hd: self.decode_2x2_hd,
            decode_3x3: self.decode_3x3,
            decode_4x4: self.decode_4x4,
            decode_5x5: self.decode_5x5,
            decode_6x5: self.decode_6x5,
            decode_6x6: self.decode_6x6,
            decode_widths_from_screen: self.decode_widths_from_screen,
            decode_backend: self.decode_backend,
            low_perf: self.low_perf,
            low_perf_fps: clamp_low_perf_fps(self.low_perf_fps),
            background_streams: self.background_streams,
            audio_enabled: self.audio_enabled,
            stick_deadzone: clamp_deadzone(self.stick_deadzone),
            shoulder_deadzone: clamp_deadzone(self.shoulder_deadzone),
        }
        .save(&self.ui_prefs_path);
    }

    fn apply_nvr_from_settings(&mut self) {
        let mut nvr = self.nvr_draft.clone();
        nvr.enabled = self.nvr_enabled;
        if nvr.host.trim().is_empty() {
            if self.nvr_enabled {
                self.nvr_status = Some("NVR host is empty — not saved.".into());
                return;
            }
            self.app_config.nvr = None;
        } else {
            if let Err(err) = crate::config::validate_host(&nvr.host) {
                self.nvr_status = Some(format!("Invalid NVR host: {err:#}"));
                return;
            }
            let proto = self.nvr_protocols.trim();
            nvr.protocols = if proto.is_empty() || proto == "default" {
                None
            } else {
                Some(proto.to_string())
            };
            self.app_config.nvr = Some(nvr);
        }
        self.sync_gate_into_app_config();
        self.sync_anpr_into_app_config();

        if let Err(err) = self.app_config.save(&self.config_path) {
            self.nvr_status = Some(format!("Failed to save cameras.toml: {err:#}"));
            warn!("failed to save cameras.toml: {err:#}");
            return;
        }
        self.note_config_mtime();

        match self.app_config.clone().resolve() {
            Ok(resolved) => {
                let n = resolved.cameras.len();
                self.apply_resolved_cameras(resolved.cameras);
                if self.cameras.is_empty() {
                    self.config_warning = Some(if self.nvr_enabled {
                        "NVR saved but no cameras resolved.".into()
                    } else {
                        "No cameras resolved — add [[cameras]] URLs or enable NVR.".into()
                    });
                } else {
                    self.config_warning = None;
                }
                self.nvr_status = Some(format!("Saved. {n} camera(s) resolved."));
                self.nvr_retry = false;
                self.nvr_job_gen
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                info!(
                    cameras = n,
                    nvr = self.nvr_enabled,
                    "reloaded cameras after settings save"
                );
            }
            Err(err) => {
                self.nvr_status = Some(format!("Saved file, but resolve failed: {err:#}"));
                warn!("resolve after NVR save failed: {err:#}");
                self.nvr_retry = true;
                self.kick_nvr_resolve();
            }
        }
    }

    fn sync_gate_into_app_config(&mut self) {
        self.app_config.gate = if self.gate_draft.host.trim().is_empty() {
            None
        } else {
            Some(self.gate_draft.clone())
        };
    }

    /// Config to write. Empty in-progress rows stay in the draft so typing isn't wiped.
    fn anpr_config_to_save(&self) -> Option<crate::config::AnprConfig> {
        if self.anpr_draft.host.trim().is_empty() {
            return None;
        }
        let mut cfg = self.anpr_draft.clone();
        cfg.plates.retain(|p| !p.plate.trim().is_empty());
        if cfg.channel == 0 {
            cfg.channel = 1;
        }
        Some(cfg)
    }

    fn sync_anpr_into_app_config(&mut self) {
        self.app_config.anpr = self.anpr_config_to_save();
    }

    pub(super) fn schedule_anpr_persist(&mut self) {
        self.anpr_persist_at = Some(Instant::now() + std::time::Duration::from_millis(400));
    }

    /// Write the watchlist (and the rest of `[anpr]`) to `cameras.toml`.
    /// Returns false when the write was rejected; the status line explains why.
    fn persist_anpr_draft(&mut self, force_reconnect: bool) -> bool {
        let Some(cfg) = self.anpr_config_to_save() else {
            return true;
        };
        if cfg.username.trim().is_empty() {
            self.anpr_status = Some("ANPR username is empty — not saved.".into());
            return false;
        }
        if let Err(err) = crate::config::validate_host(&cfg.host) {
            self.anpr_status = Some(format!("Invalid ANPR host: {err:#}"));
            return false;
        }
        if self.app_config.anpr.as_ref() == Some(&cfg) {
            return true;
        }
        let prev = self.app_config.anpr.clone();
        let reconnect = force_reconnect || anpr_needs_reconnect(prev.as_ref(), &cfg);
        let n = cfg.plates.len();
        self.app_config.anpr = Some(cfg.clone());
        if let Err(err) = self.app_config.save(&self.config_path) {
            self.app_config.anpr = prev;
            self.anpr_status = Some(format!("Failed to save cameras.toml: {err:#}"));
            warn!("failed to save cameras.toml: {err:#}");
            return false;
        }
        self.note_config_mtime();
        let dir = self
            .config_path
            .parent()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        if reconnect {
            self.anpr.apply_config(cfg, dir);
        } else {
            self.anpr.update_watchlist(cfg);
        }
        info!(plates = n, "saved ANPR watchlist");
        true
    }

    pub(super) fn flush_anpr_persist(&mut self, force: bool) {
        let due = self
            .anpr_persist_at
            .is_some_and(|t| force || Instant::now() >= t);
        if !due {
            return;
        }
        self.anpr_persist_at = None;
        self.persist_anpr_draft(false);
    }

    fn apply_gate_from_settings(&mut self) {
        if self.gate_draft.host.trim().is_empty() {
            *self.gate_status.lock() = Some("Gate host is empty — not saved.".into());
            return;
        }
        if self.gate_draft.username.trim().is_empty() {
            *self.gate_status.lock() = Some("Gate username is empty — not saved.".into());
            return;
        }
        if let Err(err) = crate::config::validate_host(&self.gate_draft.host) {
            *self.gate_status.lock() = Some(format!("Invalid gate host: {err:#}"));
            return;
        }
        self.gate_draft.door_id = "1".into();
        self.gate_draft.action = "open".into();
        self.sync_gate_into_app_config();
        self.sync_anpr_into_app_config();
        if let Err(err) = self.app_config.save(&self.config_path) {
            *self.gate_status.lock() = Some(format!("Failed to save cameras.toml: {err:#}"));
            warn!("failed to save cameras.toml: {err:#}");
            return;
        }
        self.note_config_mtime();
        *self.gate_status.lock() = Some("Gate settings saved.".into());
        info!(host = %self.gate_draft.host, "saved gate settings");
    }

    fn apply_anpr_from_settings(&mut self) {
        self.anpr_persist_at = None;
        if self.anpr_draft.host.trim().is_empty() {
            self.anpr_status = Some("ANPR host is empty — cleared.".into());
            self.app_config.anpr = None;
            self.sync_gate_into_app_config();
            if let Err(err) = self.app_config.save(&self.config_path) {
                self.anpr_status = Some(format!("Failed to save cameras.toml: {err:#}"));
                warn!("failed to save cameras.toml: {err:#}");
                return;
            }
            self.note_config_mtime();
            self.restart_anpr_from_config();
            return;
        }
        if self.anpr_draft.username.trim().is_empty() {
            self.anpr_status = Some("ANPR username is empty — not saved.".into());
            return;
        }
        if let Err(err) = crate::config::validate_host(&self.anpr_draft.host) {
            self.anpr_status = Some(format!("Invalid ANPR host: {err:#}"));
            return;
        }
        if self.anpr_draft.channel == 0 {
            self.anpr_draft.channel = 1;
        }
        let prev = self.app_config.anpr.clone();
        self.sync_gate_into_app_config();
        self.sync_anpr_into_app_config();
        if let Err(err) = self.app_config.save(&self.config_path) {
            self.app_config.anpr = prev;
            self.anpr_status = Some(format!("Failed to save cameras.toml: {err:#}"));
            warn!("failed to save cameras.toml: {err:#}");
            return;
        }
        self.note_config_mtime();
        let cfg = self.app_config.anpr.clone().unwrap_or_default();
        let n = cfg.plates.len();
        let dir = self
            .config_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        if anpr_needs_reconnect(prev.as_ref(), &cfg) {
            self.anpr.apply_config(cfg, dir);
        } else {
            self.anpr.update_watchlist(cfg);
        }
        self.anpr_status = Some(format!("ANPR settings saved ({n} plate(s))."));
        info!(
            host = %self.anpr_draft.host,
            plates = n,
            enabled = self.anpr_draft.enabled,
            "saved ANPR settings"
        );
    }

    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }

        let mut open = self.show_settings;
        let anpr_before = self.anpr_draft.clone();
        let mut save_nvr = false;
        let mut save_gate = false;
        let mut save_anpr = false;
        let mut save_ui = false;
        egui::Window::new(icons::labeled(icons::GEAR, "Settings"))
            .id(egui::Id::new("settings_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(680.0)
            .default_height(600.0)
            .min_width(520.0)
            .min_height(400.0)
            .max_width(760.0)
            .max_height(820.0)
            .show(ctx, |ui| {
                let nav_w = 148.0;
                let gap = 8.0;
                let height = ui.available_height().clamp(360.0, 780.0);
                let body_w = (ui.available_width() - nav_w - gap * 2.0 - 6.0).clamp(280.0, 580.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(nav_w, height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(nav_w);
                            ui.set_max_width(nav_w);
                            ui.add_space(2.0);
                            let tabs = [
                                (SettingsTab::Nvr, icons::HARD_DRIVES, "NVR"),
                                (SettingsTab::Gates, icons::DOOR_OPEN, "Gates"),
                                (SettingsTab::Anpr, icons::IDENTIFICATION_CARD, "ANPR"),
                                (SettingsTab::Display, icons::MONITOR, "Display"),
                                (SettingsTab::Controller, icons::GAME_CONTROLLER, "Controller"),
                                (SettingsTab::Diagnostics, icons::BUG, "Diagnostics"),
                                (SettingsTab::About, icons::INFO, "About"),
                            ];
                            for (tab, icon, label) in tabs {
                                if super::theme::nav_item(
                                    ui,
                                    self.settings_tab == tab,
                                    icon,
                                    label,
                                    self.accent,
                                )
                                .clicked()
                                {
                                    self.settings_tab = tab;
                                }
                                ui.add_space(2.0);
                            }
                        },
                    );
                    ui.add_space(gap);
                    ui.separator();
                    ui.add_space(gap);
                    ui.allocate_ui_with_layout(
                        egui::vec2(body_w, height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_max_width(body_w);
                    egui::ScrollArea::vertical()
                        .id_salt("settings_body")
                        .auto_shrink([false, false])
                        .max_width(body_w)
                        .show(ui, |ui| {
                            ui.set_max_width(body_w);
                match self.settings_tab {
                    SettingsTab::Diagnostics => {
                ui.heading("Diagnostics");
                ui.add_space(4.0);
                if ui
                    .selectable_label(self.debug_overlay, icons::labeled(icons::BUG, "Perf overlay"))
                    .on_hover_text("Stream metrics. Also: RUSTCAMS_DEBUG=1")
                    .clicked()
                {
                    self.debug_overlay = !self.debug_overlay;
                    info!(debug = self.debug_overlay, "debug overlay toggled");
                }
                if ui
                    .selectable_label(
                        self.show_log,
                        icons::labeled(icons::TERMINAL_WINDOW, "Log console"),
                    )
                    .on_hover_text("In-app log — replaces the hidden Windows console")
                    .clicked()
                {
                    self.show_log = !self.show_log;
                }
                if ui
                    .checkbox(&mut self.stutter_log_file, "Write stutter-stats.log")
                    .on_hover_text(
                        "Append hitch samples next to cameras.toml every ~2s. Off by default.",
                    )
                    .changed()
                {
                    save_ui = true;
                }
                ui.add_space(8.0);
                let mut file_log = self.file_log;
                if ui
                    .checkbox(&mut file_log, "Write citadel.log")
                    .on_hover_text(
                        "Save app logs next to cameras.toml. Off by default. Turn this on when diagnosing a problem, then send the file.",
                    )
                    .changed()
                {
                    self.set_file_log(file_log);
                    save_ui = true;
                }
                ui.label(
                    egui::RichText::new(format!(
                        "App log: {}",
                        self.citadel_log_path().display()
                    ))
                    .small()
                    .weak(),
                );
                ui.label(
                    egui::RichText::new(if self.file_log {
                        "On: citadel.log records startup, decoder, stream start/fail, reconnects, codec mix, and the first frame of each camera."
                    } else {
                        "Off: logs stay in the in-app Log console. Turn Write citadel.log on before reproducing a problem."
                    })
                    .small()
                    .weak(),
                );
                    }
                    SettingsTab::Nvr => {
                ui.heading("NVR");
                ui.label(
                    egui::RichText::new(
                        "Hikvision discovery + RTSP proxy. Uncheck Use NVR to keep credentials but stream from [[cameras]] URLs. Saved to cameras.toml.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                ui.checkbox(&mut self.nvr_enabled, "Use NVR")
                    .on_hover_text(
                        "Off: do not discover/stream via the NVR. [nvr] stays in cameras.toml when a host is set.",
                    );
                ui.add_enabled_ui(self.nvr_enabled, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Host");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.nvr_draft.host)
                                .desired_width(220.0)
                                .hint_text("192.168.x.x"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("HTTP port");
                        ui.add(egui::DragValue::new(&mut self.nvr_draft.http_port).range(1..=65535))
                            .on_hover_text("NVR HTTP / ISAPI (this app). Default 80, often remapped e.g. 49000.");
                        ui.label("RTSP port");
                        ui.add(egui::DragValue::new(&mut self.nvr_draft.rtsp_port).range(1..=65535))
                            .on_hover_text("NVR RTSP for grid streams. Default 554, often remapped e.g. 49002.");
                    });
                    ui.horizontal(|ui| {
                        ui.label("HTTPS port");
                        ui.add(egui::DragValue::new(&mut self.nvr_draft.https_port).range(1..=65535))
                            .on_hover_text("NVR HTTPS (mapped 443, e.g. 49003). Same ISAPI as HTTP.");
                        ui.label("Server port");
                        ui.add(egui::DragValue::new(&mut self.nvr_draft.server_port).range(1..=65535))
                            .on_hover_text("Hikvision SDK port (mapped 8000, e.g. 49001). iVMS uses this; this app does not.");
                    });
                    ui.horizontal(|ui| {
                        ui.label("User");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.nvr_draft.username)
                                .desired_width(120.0),
                        );
                        ui.label("Password");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.nvr_draft.password)
                                .password(true)
                                .desired_width(140.0),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Stream");
                        for (label, st) in [
                            ("sub", StreamType::Sub),
                            ("main", StreamType::Main),
                            ("third", StreamType::Third),
                        ] {
                            if ui
                                .selectable_label(self.nvr_draft.stream == st, label)
                                .clicked()
                            {
                                self.nvr_draft.stream = st;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("RTSP");
                        let current = if self.nvr_protocols.is_empty() {
                            "default".to_string()
                        } else {
                            self.nvr_protocols.clone()
                        };
                        egui::ComboBox::from_id_salt("nvr_proto")
                            .selected_text(&current)
                            .show_ui(ui, |ui| {
                                for p in ["default", "udp", "tcp", "udp+tcp"] {
                                    if ui.selectable_label(current.as_str() == p, p).clicked() {
                                        self.nvr_protocols = if p == "default" {
                                            String::new()
                                        } else {
                                            p.to_string()
                                        };
                                    }
                                }
                            });
                    });
                });
                if ui
                    .button("Save NVR & rediscover")
                    .on_hover_text("Write [nvr] to cameras.toml and reload the camera list")
                    .clicked()
                {
                    save_nvr = true;
                }
                if let Some(msg) = &self.nvr_status {
                    ui.label(egui::RichText::new(msg).small().weak());
                }
                    }
                    SettingsTab::Gates => {
                ui.heading("Gates");
                ui.label(
                    egui::RichText::new(
                        "Hikvision Access Control. Toolbar Gates / DualShock Share, then confirm (Enter or ✕).",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Host");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.gate_draft.host)
                            .desired_width(220.0)
                            .hint_text("192.168.x.x"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("HTTP port");
                    ui.add(
                        egui::DragValue::new(&mut self.gate_draft.http_port).range(1..=65535),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("User");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.gate_draft.username)
                            .desired_width(120.0),
                    );
                    ui.label("Password");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.gate_draft.password)
                            .password(true)
                            .desired_width(140.0),
                    );
                });
                if ui
                    .button("Save gate")
                    .on_hover_text("Write [gate] to cameras.toml")
                    .clicked()
                {
                    save_gate = true;
                }
                if let Some(msg) = self.gate_status_text() {
                    ui.label(egui::RichText::new(msg).small().weak());
                }
                    }
                    SettingsTab::Anpr => {
                ui.heading("ANPR");
                ui.label(
                    egui::RichText::new(
                        "Hikvision license-plate events (alertStream). Watchlist hits play a sound and show a popup — no files are saved.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                ui.checkbox(&mut self.anpr_draft.enabled, "Enable ANPR listener")
                    .on_hover_text("Off keeps credentials/watchlist in cameras.toml but stops listening.");
                ui.horizontal(|ui| {
                    ui.label("Host");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.anpr_draft.host)
                            .desired_width(220.0)
                            .hint_text("192.168.x.x"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("HTTP port");
                    ui.add(
                        egui::DragValue::new(&mut self.anpr_draft.http_port).range(1..=65535),
                    );
                    ui.label("Channel");
                    ui.add(
                        egui::DragValue::new(&mut self.anpr_draft.channel).range(1..=64),
                    )
                    .on_hover_text("Snapshot channel for the popup still (ISAPI picture).");
                });
                ui.horizontal(|ui| {
                    ui.label("User");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.anpr_draft.username)
                            .desired_width(120.0),
                    );
                    ui.label("Password");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.anpr_draft.password)
                            .password(true)
                            .desired_width(140.0),
                    );
                });
                if ui
                    .checkbox(&mut self.anpr_draft.silent, "Mute alert audio")
                    .changed()
                {
                    self.anpr.set_silent(self.anpr_draft.silent);
                }

                ui.add_space(10.0);
                ui.separator();
                ui.heading("Watchlist");
                ui.label(
                    egui::RichText::new(
                        "Saved to cameras.toml as you edit. Sound: alert (default) or kim — both shipped in the app. Or a path to an .mp3 next to cameras.toml.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);

                let mut remove_idx: Option<usize> = None;
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| {
                        for (i, plate) in self.anpr_draft.plates.iter_mut().enumerate() {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut plate.enabled, "");
                                    ui.add(
                                        egui::TextEdit::singleline(&mut plate.plate)
                                            .desired_width(100.0)
                                            .hint_text("Plate"),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut plate.name)
                                            .desired_width(120.0)
                                            .hint_text("Name"),
                                    );
                                    if ui.small_button("✕").on_hover_text("Remove").clicked() {
                                        remove_idx = Some(i);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Sound");
                                    let current = {
                                        let s = plate.sound.trim();
                                        if s.is_empty() {
                                            "alert".to_string()
                                        } else {
                                            s.to_string()
                                        }
                                    };
                                    egui::ComboBox::from_id_salt(("anpr_sound", i))
                                        .selected_text(&current)
                                        .width(100.0)
                                        .show_ui(ui, |ui| {
                                            for key in ["alert", "kim"] {
                                                if ui
                                                    .selectable_label(current.as_str() == key, key)
                                                    .clicked()
                                                {
                                                    plate.sound = key.to_string();
                                                }
                                            }
                                        });
                                    ui.add(
                                        egui::TextEdit::singleline(&mut plate.sound)
                                            .desired_width(160.0)
                                            .hint_text("alert / kim / path"),
                                    );
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });
                if let Some(i) = remove_idx {
                    self.anpr_draft.plates.remove(i);
                }
                if ui.button("Add plate").clicked() {
                    self.anpr_draft.plates.push(crate::config::AnprPlate::default());
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button("Save ANPR")
                        .on_hover_text("Write [anpr] to cameras.toml and reconnect")
                        .clicked()
                    {
                        save_anpr = true;
                    }
                    let testing = self
                        .anpr_test_inflight
                        .load(std::sync::atomic::Ordering::SeqCst);
                    if ui
                        .add_enabled(!testing, egui::Button::new(if testing {
                            "Testing…"
                        } else {
                            "Test snapshot"
                        }))
                        .on_hover_text(
                            "Fetch a still and play the default alert sound (unless muted). Not saved to disk.",
                        )
                        .clicked()
                    {
                        self.test_anpr_snapshot();
                    }
                });
                if let Some(msg) = self.anpr_status.clone().or_else(|| self.anpr.status()) {
                    ui.label(egui::RichText::new(msg).small().weak());
                }
                    }
                    SettingsTab::Display => {
                ui.heading("Decoder");
                ui.label(
                    egui::RichText::new(
                        "How video is decoded. Changing this restarts live streams.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for mode in [
                        crate::gst_link::DecodeBackend::Software,
                        crate::gst_link::DecodeBackend::Nvdec,
                        crate::gst_link::DecodeBackend::Hardware,
                    ] {
                        if ui
                            .selectable_label(self.decode_backend == mode, mode.label())
                            .on_hover_text(mode.hint())
                            .clicked()
                        {
                            if self.decode_backend != mode {
                                self.decode_backend = mode;
                                self.apply_decode_backend_widths();
                                save_ui = true;
                            }
                        }
                    }
                });
                let nv_ok = crate::gst_env::nvdec_available();
                let env_override = crate::gst_link::DecodeBackend::from_env();
                let status = if let Some(env) = env_override {
                    format!(
                        "RUSTCAMS_DECODE={} overrides Settings (effective: {}).",
                        env.as_str(),
                        env.label()
                    )
                } else if self.decode_backend == crate::gst_link::DecodeBackend::Nvdec && !nv_ok {
                    "NVDEC plugin not found — install gst-plugin-nvcodec (falls back to software)."
                        .to_string()
                } else if nv_ok {
                    "NVIDIA NVDEC plugin found (nvh264dec).".to_string()
                } else {
                    "NVIDIA NVDEC plugin not found on this machine.".to_string()
                };
                ui.label(egui::RichText::new(status).small().weak());
                if nv_ok {
                    ui.add_space(6.0);
                    let gpu_scale = crate::gst_env::cuda_gpu_scale_available();
                    let nvrtc = crate::gst_env::nvrtc_library_available();
                    if gpu_scale && crate::cuda_gl::enabled() {
                        ui.label(
                            egui::RichText::new(
                                "NVRTC found — NVDEC converts, scales, and displays on the GPU.",
                            )
                            .small()
                            .weak(),
                        );
                    } else if gpu_scale {
                        ui.label(
                            egui::RichText::new(
                                "NVRTC found — NVDEC converts and scales on the GPU.",
                            )
                            .small()
                            .weak(),
                        );
                    } else if nvrtc {
                        ui.label(
                            egui::RichText::new(
                                "NVRTC library found, but GPU scale is not loaded. Restart Citadel CCTV.",
                            )
                            .small()
                            .color(Color32::from_rgb(255, 190, 70)),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new(
                                "NVRTC missing — NVDEC still decodes on the GPU; convert and scale currently run on the CPU.",
                            )
                            .small()
                            .color(Color32::from_rgb(255, 190, 70)),
                        );
                        ui.hyperlink_to(
                            "Install CUDA Toolkit (NVRTC)",
                            crate::gst_env::cuda_toolkit_install_url(),
                        );
                        ui.label(
                            egui::RichText::new(crate::gst_env::nvrtc_install_hint())
                                .small()
                                .weak(),
                        );
                    }
                }
                ui.add_space(12.0);
                ui.separator();
                ui.heading("Low performance");
                ui.label(
                    egui::RichText::new(
                        "For older PCs and weak CPUs. Caps decode size and frame rate, uses cheaper scaling, stops hidden streams, and turns off UI animation.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                if ui
                    .checkbox(&mut self.low_perf, "Low performance mode")
                    .on_hover_text(
                        "Software decode stays on the v0.3.14 CPU path. NVDEC can still use the GPU. Changing this restarts live streams.",
                    )
                    .changed()
                {
                    info!(low_perf = self.low_perf, "low performance mode toggled");
                    save_ui = true;
                }
                ui.label(
                    egui::RichText::new(if self.low_perf {
                        format!(
                            "On: grid {} fps, smaller decode widths, nearest-neighbour scale, background streams off.",
                            clamp_low_perf_fps(self.low_perf_fps)
                        )
                    } else {
                        "Off: normal decode widths and the saved background-streams setting.".into()
                    })
                    .small()
                    .weak(),
                );
                ui.add_space(6.0);
                ui.add_enabled_ui(self.low_perf, |ui| {
                    let mut fps = clamp_low_perf_fps(self.low_perf_fps);
                    if ui
                        .add(
                            egui::Slider::new(&mut fps, 5..=25)
                                .text("Grid FPS cap")
                                .suffix(" fps"),
                        )
                        .on_hover_text(
                            "Frame-rate cap for grid streams while low performance mode is on. HD and fullscreen stay at least 15 fps.",
                        )
                        .changed()
                    {
                        self.low_perf_fps = clamp_low_perf_fps(fps);
                        info!(low_perf_fps = self.low_perf_fps, "low performance fps cap changed");
                        save_ui = true;
                    }
                });
                ui.add_space(12.0);
                ui.separator();
                ui.heading("Background streams");
                ui.label(
                    egui::RichText::new(
                        "Keep the rest of the grid decoding while one camera is fullscreen.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(4.0);
                if ui
                    .checkbox(
                        &mut self.background_streams,
                        "Keep background streams running",
                    )
                    .on_hover_text(
                        "On: leaving fullscreen is instant. Off: hidden cameras stop to save CPU/GPU and reconnect when you go back to the grid. The selected camera’s substream stays up either way.",
                    )
                    .changed()
                {
                    save_ui = true;
                }
                ui.label(
                    egui::RichText::new(if self.background_streams {
                        "Fullscreen keeps the grid live, including the selected camera’s substream, so exit is immediate."
                    } else {
                        "Fullscreen stops hidden cameras. The selected camera’s substream stays up so that camera returns immediately."
                    })
                    .small()
                    .weak(),
                );
                ui.add_space(12.0);
                ui.separator();
                ui.heading("Grid decode width");
                ui.label(
                    egui::RichText::new(
                        "Max pixels on the long edge after scale. Software and Auto hardware keep the v0.3.14 1×1 / fullscreen defaults (640 / 1280, max 1920). NVDEC 1×1 and fullscreen start at this screen’s resolution. Dense grids stay on substreams. Type a value, then press Enter or Apply.",
                    )
                    .small()
                    .weak(),
                );
                let mut enter_apply = false;
                enter_apply |= decode_width_field(ui, "1×1", &mut self.decode_width_drafts.decode_1);
                enter_apply |= decode_width_field(ui, "1×1 HD", &mut self.decode_width_drafts.decode_1_hd);
                enter_apply |= decode_width_field(ui, "2 stacked", &mut self.decode_width_drafts.decode_2);
                enter_apply |= decode_width_field(ui, "2 stacked HD", &mut self.decode_width_drafts.decode_2_hd);
                enter_apply |= decode_width_field(ui, "2×2", &mut self.decode_width_drafts.decode_2x2);
                enter_apply |= decode_width_field(ui, "2×2 HD", &mut self.decode_width_drafts.decode_2x2_hd);
                enter_apply |= decode_width_field(ui, "3×3", &mut self.decode_width_drafts.decode_3x3);
                enter_apply |= decode_width_field(ui, "4×4", &mut self.decode_width_drafts.decode_4x4);
                enter_apply |= decode_width_field(ui, "5×5", &mut self.decode_width_drafts.decode_5x5);
                enter_apply |= decode_width_field(ui, "6×5", &mut self.decode_width_drafts.decode_6x5);
                enter_apply |= decode_width_field(ui, "6×6", &mut self.decode_width_drafts.decode_6x6);
                ui.add_space(6.0);
                if ui.button("Apply decode widths").clicked() || enter_apply {
                    if self.apply_decode_width_drafts() {
                        save_ui = true;
                    }
                }

                ui.add_space(12.0);
                ui.separator();
                ui.heading("Appearance");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Accent");
                    let [r, g, b, _] = self.accent.to_array();
                    let mut rgb = [r, g, b];
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        self.accent = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                        save_ui = true;
                    }
                    ui.monospace(color_to_hex(self.accent));
                });
                ui.label(
                    egui::RichText::new("Selection outline, highlights, and playing cameras")
                        .small()
                        .weak(),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Fit");
                    for mode in FitMode::all() {
                        let hint = match mode {
                            FitMode::Contain => "Letterbox — keep aspect ratio",
                            FitMode::Cover => "Crop — fill the cell, keep aspect",
                            FitMode::Fill => "Stretch — fill the cell",
                        };
                        if ui
                            .selectable_label(self.fit == *mode, mode.label())
                            .on_hover_text(hint)
                            .clicked()
                        {
                            self.fit = *mode;
                            save_ui = true;
                        }
                    }
                });
                ui.label(
                    egui::RichText::new("How video sits in each cell")
                        .small()
                        .weak(),
                );
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Slider::new(&mut self.outline_width, 1.0..=16.0)
                            .text("Outline")
                            .suffix(" px")
                            .step_by(0.5),
                    )
                    .changed()
                {
                    self.outline_width = self.outline_width.clamp(1.0, 16.0);
                    save_ui = true;
                }
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Slider::new(&mut self.ui_scale, 0.75..=1.75)
                            .text("UI scale")
                            .suffix("%")
                            .custom_formatter(|n, _| format!("{:.0}", n * 100.0))
                            .custom_parser(|s| {
                                s.trim()
                                    .trim_end_matches('%')
                                    .parse::<f64>()
                                    .ok()
                                    .map(|p| p / 100.0)
                            })
                            .step_by(0.05),
                    )
                    .changed()
                {
                    self.ui_scale = clamp_ui_scale(self.ui_scale);
                    save_ui = true;
                }
                ui.label(
                    egui::RichText::new("Fonts and icons scale together")
                        .small()
                        .weak(),
                );
                ui.add_space(6.0);
                if ui.button("Reset appearance").clicked() {
                    self.accent = DEFAULT_ACCENT;
                    self.outline_width = default_outline_width();
                    self.ui_scale = default_ui_scale();
                    if nvdec_backend(self.decode_backend) {
                        let screen = settings_screen_width(self.screen_decode_px);
                        self.decode_1 = screen;
                        self.decode_1_hd = screen;
                        self.decode_widths_from_screen = true;
                    } else {
                        self.decode_1 = default_w1();
                        self.decode_1_hd = default_w1_hd();
                        self.decode_widths_from_screen = false;
                    }
                    self.decode_2 = default_w2();
                    self.decode_2_hd = default_w2_hd();
                    self.decode_2x2 = default_w2x2();
                    self.decode_2x2_hd = default_w2x2_hd();
                    self.decode_3x3 = default_w3();
                    self.decode_4x4 = default_w4();
                    self.decode_5x5 = default_w5();
                    self.decode_6x5 = default_w6x5();
                    self.decode_6x6 = default_w6();
                    self.sync_decode_width_drafts();
                    save_ui = true;
                }
                    }
                    SettingsTab::Controller => {
                        ctx.request_repaint_after(std::time::Duration::from_millis(50));
                        ui.heading("Deadzone");
                        ui.label(
                            egui::RichText::new(
                                "Ignore resting stick drift and shoulder pressure. Raise a slider until a highlighted value below goes idle — that stops the camera zooming on its own.",
                            )
                            .small()
                            .weak(),
                        );
                        ui.add_space(8.0);
                        if deadzone_slider(ui, &mut self.stick_deadzone, "Left stick") {
                            save_ui = true;
                        }
                        ui.label(
                            egui::RichText::new("Left stick pan/tilt.")
                                .small()
                                .weak(),
                        );
                        ui.add_space(8.0);
                        if deadzone_slider(ui, &mut self.shoulder_deadzone, "Shoulders") {
                            save_ui = true;
                        }
                        ui.label(
                            egui::RichText::new(
                                "LT/RT (L2/R2) zoom, and LB/RB (L1/R1) focus.",
                            )
                            .small()
                            .weak(),
                        );
                        ui.add_space(8.0);
                        if ui.button("Reset deadzones").clicked() {
                            self.stick_deadzone = default_stick_deadzone();
                            self.shoulder_deadzone = default_shoulder_deadzone();
                            save_ui = true;
                        }
                        ui.add_space(12.0);
                        ui.separator();
                        ui.heading("Live input");
                        ui.add_space(4.0);
                        match self.controller_readout() {
                            None => {
                                ui.label(
                                    egui::RichText::new("No controller connected.")
                                        .small()
                                        .weak(),
                                );
                            }
                            Some(pad) => {
                                ui.label(egui::RichText::new(&pad.name).strong());
                                ui.add_space(4.0);
                                axis_row(
                                    ui,
                                    "Left stick",
                                    &[("X", pad.lx), ("Y", pad.ly)],
                                    self.stick_deadzone,
                                );
                                axis_row(
                                    ui,
                                    "Shoulders",
                                    &[
                                        ("LB", pad.lb),
                                        ("RB", pad.rb),
                                        ("LT", pad.lt),
                                        ("RT", pad.rt),
                                    ],
                                    self.shoulder_deadzone,
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(
                                        "Highlighted values are past the deadzone and will move PTZ.",
                                    )
                                    .small()
                                    .weak(),
                                );
                            }
                        }
                    }
                    SettingsTab::About => {
                ui.heading("About");
                ui.add_space(4.0);
                ui.label("Made by Sam Duff");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(12.0);

                let is_appimage = crate::update::appimage_path().is_some();
                if is_appimage {
                    if ui
                        .checkbox(&mut self.check_updates, "Check for updates on launch")
                        .changed()
                    {
                        save_ui = true;
                        if self.check_updates {
                            self.update_later = false;
                            self.kick_update_check(false);
                        } else {
                            self.update_later = true;
                            if !matches!(
                                self.update_banner,
                                super::UpdateBanner::Downloading { .. }
                            ) {
                                self.update_banner = super::UpdateBanner::Hidden;
                            }
                        }
                    }
                    ui.label(
                        egui::RichText::new(
                            "Looks up the latest GitHub release. You confirm before download.",
                        )
                        .small()
                        .weak(),
                    );
                    ui.add_space(8.0);
                } else {
                    ui.label(
                        egui::RichText::new(
                            "Update checks are available when running the Linux AppImage.",
                        )
                        .small()
                        .weak(),
                    );
                    ui.add_space(8.0);
                }

                let checking =
                    matches!(self.update_check_status, super::UpdateCheckStatus::Checking)
                        || self
                            .update_check_inflight
                            .load(std::sync::atomic::Ordering::SeqCst);
                if ui
                    .add_enabled(!checking, egui::Button::new(if checking {
                        "Checking…"
                    } else {
                        "Check for update"
                    }))
                    .clicked()
                {
                    self.kick_update_check(true);
                }

                ui.add_space(6.0);
                match &self.update_check_status {
                    super::UpdateCheckStatus::Idle => {}
                    super::UpdateCheckStatus::Checking => {
                        ui.label(egui::RichText::new("Checking for updates…").small().weak());
                    }
                    super::UpdateCheckStatus::UpToDate => {
                        ui.label(
                            egui::RichText::new("You're up to date.")
                                .small()
                                .color(Color32::from_rgb(140, 220, 160)),
                        );
                    }
                    super::UpdateCheckStatus::Available { version } => {
                        ui.label(
                            egui::RichText::new(format!("Update {version} available"))
                                .small()
                                .color(Color32::from_rgb(220, 200, 120)),
                        );
                    }
                    super::UpdateCheckStatus::Failed { message } => {
                        ui.label(
                            egui::RichText::new(message)
                                .small()
                                .color(Color32::from_rgb(255, 160, 120)),
                        );
                    }
                }
                    }
                }
                        });
                        },
                    );
                    });
            });
        if self.anpr_draft != anpr_before {
            self.schedule_anpr_persist();
        }
        if !open {
            self.anpr_persist_at = Some(Instant::now());
        }
        self.show_settings = open;
        if save_ui {
            self.save_ui_prefs();
        }
        if save_nvr {
            self.apply_nvr_from_settings();
        }
        if save_gate {
            self.apply_gate_from_settings();
        }
        if save_anpr {
            self.apply_anpr_from_settings();
        }
    }
}

fn anpr_needs_reconnect(
    prev: Option<&crate::config::AnprConfig>,
    next: &crate::config::AnprConfig,
) -> bool {
    let Some(prev) = prev else {
        return true;
    };
    prev.enabled != next.enabled
        || prev.host != next.host
        || prev.http_port != next.http_port
        || prev.username != next.username
        || prev.password != next.password
        || prev.channel != next.channel
}

fn deadzone_slider(ui: &mut egui::Ui, value: &mut f32, label: &str) -> bool {
    let changed = ui
        .add(
            egui::Slider::new(value, 0.0..=0.9)
                .text(label)
                .suffix("%")
                .custom_formatter(|n, _| format!("{:.0}", n * 100.0))
                .custom_parser(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .parse::<f64>()
                        .ok()
                        .map(|p| p / 100.0)
                })
                .step_by(0.01),
        )
        .changed();
    if changed {
        *value = clamp_deadzone(*value);
    }
    changed
}

fn axis_row(ui: &mut egui::Ui, label: &str, axes: &[(&str, f32)], deadzone: f32) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(label).small());
        for (name, value) in axes {
            let hot = value.abs() > deadzone;
            let text = format!("{name} {value:+.2}");
            let mut rich = egui::RichText::new(text).monospace().small();
            if hot {
                rich = rich.color(Color32::from_rgb(255, 186, 92));
            } else {
                rich = rich.weak();
            }
            ui.label(rich);
        }
    });
}

fn decode_width_field(ui: &mut egui::Ui, label: &str, draft: &mut String) -> bool {
    let mut apply = false;
    ui.horizontal(|ui| {
        ui.label(label);
        let resp = ui.add(
            egui::TextEdit::singleline(draft)
                .desired_width(64.0)
                .hint_text("px"),
        );
        ui.label("px");
        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            apply = true;
        }
    });
    apply
}

impl ViewerApp {
    pub(super) fn sync_decode_width_drafts(&mut self) {
        self.decode_width_drafts = DecodeWidthDrafts::from_values(
            self.decode_1,
            self.decode_1_hd,
            self.decode_2,
            self.decode_2_hd,
            self.decode_2x2,
            self.decode_2x2_hd,
            self.decode_3x3,
            self.decode_4x4,
            self.decode_5x5,
            self.decode_6x5,
            self.decode_6x6,
        );
    }

    fn apply_decode_width_drafts(&mut self) -> bool {
        let next = [
            parse_decode_width(&self.decode_width_drafts.decode_1, self.decode_1),
            parse_decode_width(&self.decode_width_drafts.decode_1_hd, self.decode_1_hd),
            parse_decode_width(&self.decode_width_drafts.decode_2, self.decode_2),
            parse_decode_width(&self.decode_width_drafts.decode_2_hd, self.decode_2_hd),
            parse_decode_width(&self.decode_width_drafts.decode_2x2, self.decode_2x2),
            parse_decode_width(&self.decode_width_drafts.decode_2x2_hd, self.decode_2x2_hd),
            parse_decode_width(&self.decode_width_drafts.decode_3x3, self.decode_3x3),
            parse_decode_width(&self.decode_width_drafts.decode_4x4, self.decode_4x4),
            parse_decode_width(&self.decode_width_drafts.decode_5x5, self.decode_5x5),
            parse_decode_width(&self.decode_width_drafts.decode_6x5, self.decode_6x5),
            parse_decode_width(&self.decode_width_drafts.decode_6x6, self.decode_6x6),
        ];
        let changed = next
            != [
                self.decode_1,
                self.decode_1_hd,
                self.decode_2,
                self.decode_2_hd,
                self.decode_2x2,
                self.decode_2x2_hd,
                self.decode_3x3,
                self.decode_4x4,
                self.decode_5x5,
                self.decode_6x5,
                self.decode_6x6,
            ];
        self.decode_1 = next[0];
        self.decode_1_hd = next[1];
        self.decode_2 = next[2];
        self.decode_2_hd = next[3];
        self.decode_2x2 = next[4];
        self.decode_2x2_hd = next[5];
        self.decode_3x3 = next[6];
        self.decode_4x4 = next[7];
        self.decode_5x5 = next[8];
        self.decode_6x5 = next[9];
        self.decode_6x6 = next[10];
        self.sync_decode_width_drafts();
        changed
    }

    /// NVDEC may use the monitor long edge. Software / Auto hardware stay on v0.3.14 widths.
    pub(super) fn apply_decode_backend_widths(&mut self) {
        if nvdec_backend(self.decode_backend) {
            if self.screen_decode_px >= 160 && !self.decode_widths_from_screen {
                let (decode_1, decode_1_hd) = seed_single_view_widths(
                    self.decode_1,
                    self.decode_1_hd,
                    self.screen_decode_px,
                );
                self.decode_1 = decode_1;
                self.decode_1_hd = decode_1_hd;
                self.decode_widths_from_screen = true;
                self.sync_decode_width_drafts();
                info!(
                    decode_1,
                    decode_1_hd,
                    screen = self.screen_decode_px,
                    "NVDEC 1×1 / fullscreen widths seeded from monitor"
                );
            }
            return;
        }
        let (decode_1, decode_1_hd) = restore_software_single_view_widths(
            self.decode_1,
            self.decode_1_hd,
            self.decode_widths_from_screen,
            self.screen_decode_px,
        );
        if decode_1 != self.decode_1 || decode_1_hd != self.decode_1_hd {
            info!(
                from_1 = self.decode_1,
                from_hd = self.decode_1_hd,
                decode_1,
                decode_1_hd,
                "software decode widths restored to v0.3.14 defaults"
            );
        }
        self.decode_1 = decode_1;
        self.decode_1_hd = decode_1_hd;
        self.decode_widths_from_screen = false;
        self.sync_decode_width_drafts();
    }
}

fn parse_decode_width(draft: &str, fallback: i32) -> i32 {
    draft
        .trim()
        .trim_end_matches("px")
        .trim()
        .parse::<i32>()
        .map(clamp_decode_width)
        .unwrap_or(fallback)
}

/// Seed NVR edit fields from loaded `cameras.toml`.
pub fn nvr_edit_state(cfg: &AppConfig) -> (bool, NvrConfig, String) {
    match &cfg.nvr {
        Some(nvr) => (
            nvr.enabled,
            nvr.clone(),
            nvr.protocols.clone().unwrap_or_default(),
        ),
        None => (false, NvrConfig::default(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_width_uses_long_edge() {
        assert_eq!(screen_decode_width(2560, 1440), 2560);
        assert_eq!(screen_decode_width(1080, 1920), 1920);
    }

    #[test]
    fn seed_replaces_legacy_single_view_widths() {
        assert_eq!(seed_single_view_widths(640, 1280, 2560), (2560, 2560));
        assert_eq!(seed_single_view_widths(640, 1920, 2560), (2560, 2560));
        assert_eq!(seed_single_view_widths(800, 1600, 2560), (800, 1600));
    }

    #[test]
    fn software_restores_v0314_single_view_widths() {
        assert_eq!(
            restore_software_single_view_widths(2560, 2560, true, 2560),
            (640, 1280)
        );
        assert_eq!(
            restore_software_single_view_widths(800, 1600, false, 2560),
            (800, 1600)
        );
        assert_eq!(
            restore_software_single_view_widths(2560, 1280, false, 0),
            (640, 1280)
        );
    }

    #[test]
    fn decode_width_allows_above_old_1920_cap() {
        assert_eq!(clamp_decode_width(2560), 2560);
        assert_eq!(clamp_decode_width(9000), 7680);
        assert_eq!(software_decode_width_cap(), 1920);
    }

    #[test]
    fn low_perf_caps_are_smaller_than_defaults() {
        assert!(low_perf_width_cap(true, false, false) < default_w1());
        assert!(low_perf_width_cap(true, true, false) < default_w1_hd());
        assert_eq!(low_perf_fps_cap(false, 10), 10);
        assert_eq!(low_perf_fps_cap(true, 10), 15);
        assert_eq!(low_perf_fps_cap(false, 8), 8);
        assert_eq!(clamp_low_perf_fps(2), 5);
        assert_eq!(clamp_low_perf_fps(40), 25);
    }
}
