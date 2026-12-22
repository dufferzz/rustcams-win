//! Bundled GStreamer discovery, PATH setup, and decoder ranking.

use gstreamer as gst;
use std::path::{Path, PathBuf};
use tracing::{debug, info};

fn running_from_appimage() -> bool {
    std::env::var_os("APPIMAGE")
        .or_else(|| std::env::var_os("APPDIR"))
        .is_some_and(|v| !v.is_empty())
}

/// Portable GStreamer layouts:
/// - Windows ZIP: `exe_dir/gstreamer/lib/gstreamer-1.0`
/// - linuxdeploy AppImage: `$APPDIR/usr/lib/gstreamer-1.0` (or `exe_dir/../lib/gstreamer-1.0`)
///
/// No-op when neither tree exists so a system GStreamer install still works.
pub(crate) fn configure_bundled_gstreamer() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(exe_dir) = exe.parent() else {
        return;
    };
    let Some((root, plugin_dir)) = discover_bundled_gstreamer(exe_dir) else {
        return;
    };
    let bin_dir = bundled_bin_dir(&root, exe_dir);

    prepend_path_env("PATH", &bin_dir);
    set_path_env("GST_PLUGIN_PATH", &plugin_dir);
    set_path_env("GST_PLUGIN_PATH_1_0", &plugin_dir);
    set_path_env("GST_PLUGIN_SYSTEM_PATH", &plugin_dir);
    set_path_env("GST_PLUGIN_SYSTEM_PATH_1_0", &plugin_dir);
    // SAFETY: before gst::init / other threads.
    unsafe { std::env::set_var("GST_REGISTRY_REUSE_PLUGIN_SCANNER", "no") };

    // Plugins are dlopened after startup. Their RUNPATH is the plugin directory,
    // so bundled libgstbase/libgstreamer must be on LD_LIBRARY_PATH or the
    // loader binds the host copies. On Manjaro that mixes Ubuntu 1.20 plugins
    // with host 1.28 libraries and every pipeline fails at create rtspsrc.
    #[cfg(unix)]
    if let Some(lib_dir) = plugin_dir.parent() {
        prepend_path_env("LD_LIBRARY_PATH", lib_dir);
    }
    #[cfg(unix)]
    isolate_bundled_gst_registry();

    if let Some(scanner) = find_plugin_scanner(&bin_dir, &root, &plugin_dir) {
        set_path_env("GST_PLUGIN_SCANNER", &scanner);
        set_path_env("GST_PLUGIN_SCANNER_1_0", &scanner);
    }

    info!(
        root = %root.display(),
        plugins = %plugin_dir.display(),
        "using bundled GStreamer next to executable"
    );
}

/// Keep the bundled plugin cache away from the host GStreamer registry.
#[cfg(unix)]
fn isolate_bundled_gst_registry() {
    if std::env::var_os("GST_REGISTRY").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let cache_root = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|home| PathBuf::from(home).join(".cache"))
        });
    let Some(cache_root) = cache_root else {
        return;
    };
    let dir = cache_root.join("citadel-cctv");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    set_path_env("GST_REGISTRY", &dir.join("gstreamer-registry.bin"));
}

fn discover_bundled_gstreamer(exe_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut roots = vec![exe_dir.join("gstreamer")];
    if running_from_appimage() {
        if let Some(appdir) = std::env::var_os("APPDIR").filter(|v| !v.is_empty()) {
            roots.push(PathBuf::from(appdir));
        }
        roots.push(exe_dir.join(".."));
    }
    for root in roots {
        for rel in ["lib/gstreamer-1.0", "usr/lib/gstreamer-1.0"] {
            let plugin_dir = root.join(rel);
            if plugin_dir.is_dir() {
                return Some((root, plugin_dir));
            }
        }
    }
    None
}

fn bundled_bin_dir(root: &Path, exe_dir: &Path) -> PathBuf {
    for rel in ["usr/bin", "bin"] {
        let p = root.join(rel);
        if p.is_dir() {
            return p;
        }
    }
    exe_dir.to_path_buf()
}

fn find_plugin_scanner(bin_dir: &Path, root: &Path, plugin_dir: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let names = ["gst-plugin-scanner.exe"];
    #[cfg(not(windows))]
    let names = ["gst-plugin-scanner", "gst-plugin-scanner-1.0"];

    let mut dirs = vec![
        bin_dir.to_path_buf(),
        root.join("libexec").join("gstreamer-1.0"),
        root.join("usr").join("libexec").join("gstreamer-1.0"),
        root.join("lib").join("gstreamer1.0").join("gstreamer-1.0"),
        root.join("usr")
            .join("lib")
            .join("gstreamer1.0")
            .join("gstreamer-1.0"),
        plugin_dir.to_path_buf(),
    ];
    if let Some(appdir) = std::env::var_os("APPDIR").filter(|v| !v.is_empty()) {
        let appdir = PathBuf::from(appdir);
        dirs.push(
            appdir
                .join("usr")
                .join("lib")
                .join("gstreamer1.0")
                .join("gstreamer-1.0"),
        );
    }

    for dir in dirs {
        for name in names {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn set_path_env(key: &str, path: &Path) {
    // SAFETY: called once before gst::init / other threads touch GStreamer.
    unsafe { std::env::set_var(key, path) };
}

fn prepend_path_env(key: &str, dir: &Path) {
    let dir_s = dir.display().to_string();
    let sep = if cfg!(windows) { ';' } else { ':' };
    let new_val = match std::env::var_os(key) {
        Some(existing) if !existing.is_empty() => {
            let mut s = dir_s;
            s.push(sep);
            s.push_str(&existing.to_string_lossy());
            s
        }
        _ => dir_s,
    };
    // SAFETY: called once before gst::init / other threads touch GStreamer.
    unsafe { std::env::set_var(key, new_val) };
}

pub(crate) fn prefer_hardware_decoders() {
    use gst::prelude::PluginFeatureExtManual;
    // Above PRIMARY (256) so decodebin prefers these over avdec_*.
    let hw_rank = gst::Rank::PRIMARY + 10;
    const HW_DECODERS: &[&str] = &[
        "d3d11h264dec",
        "d3d11h265dec",
        "mfh264dec",
        "mfh265dec",
        "nvh264dec",
        "nvh265dec",
        "vah264dec",
        "vah265dec",
        "v4l2slh264dec",
        "v4l2slh265dec",
        "v4l2h264dec",
        "v4l2h265dec",
    ];
    for name in HW_DECODERS {
        if let Some(factory) = gst::ElementFactory::find(name) {
            factory.set_rank(hw_rank);
            debug!(element = name, rank = ?hw_rank, "preferred hardware decoder");
        }
    }
    // Keep software as a fallback, but below DXVA / NVDEC / VAAPI / V4L2.
    let sw_rank = gst::Rank::PRIMARY - 1;
    for name in ["avdec_h264", "avdec_h265"] {
        if let Some(factory) = gst::ElementFactory::find(name) {
            factory.set_rank(sw_rank);
            debug!(element = name, rank = ?sw_rank, "demoted software decoder");
        }
    }
}

pub(crate) fn log_decoder_availability() {
    use gst::prelude::PluginFeatureExtManual;
    const NAMES: &[&str] = &[
        "d3d11h264dec",
        "d3d11h265dec",
        "mfh264dec",
        "mfh265dec",
        "nvh264dec",
        "nvh265dec",
        "vah264dec",
        "vah265dec",
        "v4l2slh264dec",
        "v4l2slh265dec",
        "v4l2h264dec",
        "v4l2h265dec",
        "avdec_h264",
        "avdec_h265",
        "jpegdec",
        "d3d11convert",
        "d3d11scale",
        "d3d11download",
        "nvcudah264dec",
        "nvcudah265dec",
        "cudaconvert",
        "cudascale",
        "cudadownload",
    ];
    let mut d3d11_dec = false;
    let mut nv_dec = false;
    let mut v4l2_dec = false;
    for name in NAMES {
        match gst::ElementFactory::find(name) {
            Some(f) => {
                debug!(element = name, rank = ?f.rank(), "decoder available");
                if *name == "d3d11h264dec" || *name == "d3d11h265dec" {
                    d3d11_dec = true;
                }
                if *name == "nvh264dec" || *name == "nvh265dec" {
                    nv_dec = true;
                }
                if name.starts_with("v4l2") {
                    v4l2_dec = true;
                }
            }
            None => {
                if *name == "avdec_h264" || *name == "avdec_h265" {
                    tracing::warn!(element = name, "software decoder not found");
                } else {
                    debug!(element = name, "decoder not found");
                }
            }
        }
    }
    if gst::ElementFactory::find("avdec_h264").is_some() {
        info!("software H.264 decoder present (avdec_h264)");
    }
    if gst::ElementFactory::find("avdec_h265").is_some() {
        info!("software H.265 decoder present (avdec_h265)");
    } else {
        tracing::warn!("software H.265 decoder missing (avdec_h265) — H.265 cameras will fail on software decode");
    }
    if d3d11_dec {
        info!("D3D11/DXVA hardware decoders present (Intel/AMD/NVIDIA via Direct3D11)");
    }
    if nv_dec {
        info!("NVIDIA NVDEC decoders present (nvh264dec / nvh265dec)");
        if cuda_gpu_scale_available() {
            info!("CUDA convert/scale present — NVDEC will scale on the GPU");
            if crate::cuda_gl::enabled() {
                info!("CUDA–GL interop present — NVDEC display stays on the GPU");
            }
        } else if cuda_postproc_available() {
            info!("CUDA download present without cudaconvert/cudascale (NVRTC missing) — NVDEC decode stays on GPU, scale is CPU");
        }
    }
    if v4l2_dec {
        info!("V4L2 hardware decoders present (Raspberry Pi / Linux stateless or stateful)");
    }
}

pub(crate) fn nvdec_available() -> bool {
    gst::ElementFactory::find("nvh264dec").is_some()
        || gst::ElementFactory::find("nvcudah264dec").is_some()
}

pub(crate) fn cuda_postproc_available() -> bool {
    gst::ElementFactory::find("cudadownload").is_some()
}

/// CUDA convert/scale need NVRTC (`nvrtc64_*.dll` / `libnvrtc.so`). Decode and
/// `cudadownload` still work without it.
pub(crate) fn cuda_gpu_scale_available() -> bool {
    gst::ElementFactory::find("cudaconvert").is_some()
        && gst::ElementFactory::find("cudascale").is_some()
        && cuda_postproc_available()
}

/// True when the NVIDIA runtime compiler library is on disk / library path.
/// GStreamer only registers `cudaconvert` / `cudascale` after it can load this.
pub(crate) fn nvrtc_library_available() -> bool {
    nvrtc_search_dirs().iter().any(|dir| dir_has_nvrtc(dir))
}

pub(crate) fn cuda_toolkit_install_url() -> &'static str {
    #[cfg(windows)]
    {
        "https://developer.nvidia.com/cuda-downloads?target_os=Windows&target_arch=x86_64"
    }
    #[cfg(all(unix, target_arch = "aarch64"))]
    {
        "https://developer.nvidia.com/cuda-downloads?target_os=Linux&target_arch=aarch64"
    }
    #[cfg(all(unix, not(target_arch = "aarch64")))]
    {
        "https://developer.nvidia.com/cuda-downloads?target_os=Linux&target_arch=x86_64"
    }
}

pub(crate) fn nvrtc_install_hint() -> &'static str {
    #[cfg(windows)]
    {
        "Install CUDA Toolkit (NVRTC), then restart Citadel CCTV. winget: winget install Nvidia.CUDA"
    }
    #[cfg(target_os = "linux")]
    {
        "Install CUDA Toolkit on this machine, then restart. Manjaro: sudo pacman -S cuda. Ubuntu: sudo apt install cuda-toolkit. The AppImage uses the host library."
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        "Install the NVIDIA CUDA Toolkit (NVRTC), then restart Citadel CCTV."
    }
}

fn nvrtc_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    #[cfg(windows)]
    {
        if let Some(cuda) = std::env::var_os("CUDA_PATH") {
            let cuda = PathBuf::from(cuda);
            dirs.push(cuda.join("bin"));
            dirs.push(cuda.join("bin").join("x64"));
        }
        if let Some(windir) = std::env::var_os("SystemRoot") {
            dirs.push(PathBuf::from(windir).join("System32"));
        }
        dirs.push(PathBuf::from(
            r"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA",
        ));
        if let Ok(entries) =
            std::fs::read_dir(r"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA")
        {
            for entry in entries.flatten() {
                let root = entry.path();
                dirs.push(root.join("bin"));
                dirs.push(root.join("bin").join("x64"));
            }
        }
    }
    #[cfg(unix)]
    {
        if let Some(ld) = std::env::var_os("LD_LIBRARY_PATH") {
            dirs.extend(std::env::split_paths(&ld));
        }
        for key in ["CUDA_HOME", "CUDA_PATH"] {
            if let Some(cuda) = std::env::var_os(key) {
                let cuda = PathBuf::from(cuda);
                dirs.push(cuda.join("lib64"));
                dirs.push(cuda.join("lib"));
                dirs.push(cuda.join("targets").join("x86_64-linux").join("lib"));
                dirs.push(cuda.join("targets").join("sbsa-linux").join("lib"));
            }
        }
        dirs.extend([
            PathBuf::from("/usr/lib"),
            PathBuf::from("/usr/lib64"),
            PathBuf::from("/usr/lib/x86_64-linux-gnu"),
            PathBuf::from("/usr/lib/aarch64-linux-gnu"),
            PathBuf::from("/usr/local/cuda/lib64"),
            PathBuf::from("/usr/local/cuda/lib"),
            PathBuf::from("/opt/cuda/lib64"),
            PathBuf::from("/opt/cuda/lib"),
            PathBuf::from("/opt/cuda/targets/x86_64-linux/lib"),
        ]);
        if let Ok(entries) = std::fs::read_dir("/usr/local") {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("cuda") {
                    dirs.push(entry.path().join("lib64"));
                    dirs.push(entry.path().join("targets").join("x86_64-linux").join("lib"));
                }
            }
        }
    }
    dirs
}

fn dir_has_nvrtc(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        #[cfg(windows)]
        {
            let lower = name.to_ascii_lowercase();
            lower.starts_with("nvrtc64_") && lower.ends_with(".dll")
        }
        #[cfg(unix)]
        {
            name == "libnvrtc.so" || name.starts_with("libnvrtc.so.")
        }
    })
}

pub(crate) fn d3d11_postproc_available() -> bool {
    gst::ElementFactory::find("d3d11convert").is_some()
        && gst::ElementFactory::find("d3d11scale").is_some()
        && gst::ElementFactory::find("d3d11download").is_some()
}
