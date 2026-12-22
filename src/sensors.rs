//! Host CPU/GPU telemetry for the performance monitor.
//!
//! GPU load, temperature, and VRAM come from NVML when an NVIDIA driver is
//! present. Linux also reads DRM sysfs for AMD/Intel. CPU temperature uses
//! sysinfo sensors, plus HWiNFO shared memory on Windows when that tool is
//! running.

use libloading::Library;
use std::ffi::c_void;
use sysinfo::Components;

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuSample {
    pub load_pct: Option<f32>,
    pub temp_c: Option<f32>,
    pub vram_used_gb: Option<f64>,
    pub vram_total_gb: Option<f64>,
}

pub struct Sensors {
    components: Components,
    nvml: Option<Nvml>,
}

impl Sensors {
    pub fn new() -> Self {
        Self {
            components: Components::new_with_refreshed_list(),
            nvml: Nvml::load(),
        }
    }

    pub fn refresh(&mut self) {
        self.components.refresh(false);
    }

    pub fn cpu_temp_c(&self) -> Option<f32> {
        hwinfo_cpu_temp_c().or_else(|| pick_cpu_temp(&self.components))
    }

    pub fn gpu(&self) -> GpuSample {
        if let Some(sample) = self.nvml.as_ref().and_then(Nvml::sample) {
            return sample;
        }
        linux_drm_gpu().unwrap_or_default()
    }
}

fn pick_cpu_temp(components: &Components) -> Option<f32> {
    let mut cpu = None;
    let mut fallback = None;
    for component in components {
        let Some(temp) = sane_temp(component.temperature()) else {
            continue;
        };
        let label = component.label().to_ascii_lowercase();
        if is_gpu_or_storage_label(&label) {
            continue;
        }
        if is_cpu_label(&label) {
            cpu = Some(cpu.map_or(temp, |cur: f32| cur.max(temp)));
        } else {
            fallback = Some(fallback.map_or(temp, |cur: f32| cur.max(temp)));
        }
    }
    cpu.or(fallback)
}

fn is_cpu_label(label: &str) -> bool {
    [
        "cpu", "package", "tctl", "tdie", "core", "k10", "zen", "ryzen", "soc",
    ]
    .iter()
    .any(|needle| label.contains(needle))
}

fn is_gpu_or_storage_label(label: &str) -> bool {
    ["gpu", "nvme", "ssd", "hdd", "drive", "disk"]
        .iter()
        .any(|needle| label.contains(needle))
}

fn sane_temp(temp: Option<f32>) -> Option<f32> {
    temp.filter(|t| t.is_finite() && *t > 0.0 && *t < 125.0)
}

struct Nvml {
    _lib: Library,
    device: *mut c_void,
    get_temperature: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32,
    get_utilization: unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32,
    get_memory: unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32,
}

unsafe impl Send for Nvml {}

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

impl Nvml {
    fn load() -> Option<Self> {
        let names: &[&str] = if cfg!(windows) {
            &["nvml.dll", r"C:\Windows\System32\nvml.dll"]
        } else {
            &["libnvidia-ml.so.1", "libnvidia-ml.so"]
        };
        let lib = names.iter().find_map(|name| unsafe { Library::new(name).ok() })?;
        unsafe {
            let init: libloading::Symbol<unsafe extern "C" fn() -> i32> = lib
                .get(b"nvmlInit_v2")
                .or_else(|_| lib.get(b"nvmlInit"))
                .ok()?;
            if init() != 0 {
                return None;
            }
            let get_count: libloading::Symbol<unsafe extern "C" fn(*mut u32) -> i32> = lib
                .get(b"nvmlDeviceGetCount_v2")
                .or_else(|_| lib.get(b"nvmlDeviceGetCount"))
                .ok()?;
            let mut count = 0u32;
            if get_count(&mut count) != 0 || count == 0 {
                return None;
            }
            let get_handle: libloading::Symbol<
                unsafe extern "C" fn(u32, *mut *mut c_void) -> i32,
            > = lib
                .get(b"nvmlDeviceGetHandleByIndex_v2")
                .or_else(|_| lib.get(b"nvmlDeviceGetHandleByIndex"))
                .ok()?;
            let mut device = std::ptr::null_mut();
            if get_handle(0, &mut device) != 0 || device.is_null() {
                return None;
            }
            let get_temperature = *lib.get(b"nvmlDeviceGetTemperature").ok()?;
            let get_utilization = *lib.get(b"nvmlDeviceGetUtilizationRates").ok()?;
            let get_memory = *lib.get(b"nvmlDeviceGetMemoryInfo").ok()?;
            Some(Self {
                _lib: lib,
                device,
                get_temperature,
                get_utilization,
                get_memory,
            })
        }
    }

    fn sample(&self) -> Option<GpuSample> {
        unsafe {
            let mut temp = 0u32;
            let temp_rc = (self.get_temperature)(self.device, 0, &mut temp);
            let temp_c = if temp_rc == 0 {
                sane_temp(Some(temp as f32))
            } else {
                None
            };
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            let load_pct = if (self.get_utilization)(self.device, &mut util) == 0 {
                Some(util.gpu as f32)
            } else {
                None
            };
            let mut mem = NvmlMemory {
                total: 0,
                free: 0,
                used: 0,
            };
            let (vram_used_gb, vram_total_gb) = if (self.get_memory)(self.device, &mut mem) == 0
                && mem.total > 0
            {
                (
                    Some(mem.used as f64 / (1024.0 * 1024.0 * 1024.0)),
                    Some(mem.total as f64 / (1024.0 * 1024.0 * 1024.0)),
                )
            } else {
                (None, None)
            };
            if load_pct.is_none() && temp_c.is_none() && vram_total_gb.is_none() {
                None
            } else {
                Some(GpuSample {
                    load_pct,
                    temp_c,
                    vram_used_gb,
                    vram_total_gb,
                })
            }
        }
    }
}

fn linux_drm_gpu() -> Option<GpuSample> {
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
    #[cfg(target_os = "linux")]
    {
        let cards = std::fs::read_dir("/sys/class/drm").ok()?;
        for entry in cards.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("card") || name.contains('-') {
                continue;
            }
            let device = entry.path().join("device");
            let load_pct = read_trimmed(device.join("gpu_busy_percent"))
                .and_then(|s| s.parse::<f32>().ok());
            let vram_used_gb = read_u64(device.join("mem_info_vram_used"))
                .map(|b| b as f64 / (1024.0 * 1024.0 * 1024.0));
            let vram_total_gb = read_u64(device.join("mem_info_vram_total"))
                .map(|b| b as f64 / (1024.0 * 1024.0 * 1024.0));
            let temp_c = drm_hwmon_temp(&device);
            if load_pct.is_some() || temp_c.is_some() || vram_total_gb.is_some() {
                return Some(GpuSample {
                    load_pct,
                    temp_c,
                    vram_used_gb,
                    vram_total_gb,
                });
            }
        }
        None
    }
}

#[cfg(target_os = "linux")]
fn drm_hwmon_temp(device: &std::path::Path) -> Option<f32> {
    let hwmon = device.join("hwmon");
    let dirs = std::fs::read_dir(hwmon).ok()?;
    for entry in dirs.flatten() {
        if let Some(milli) = read_u64(entry.path().join("temp1_input")) {
            return sane_temp(Some(milli as f32 / 1000.0));
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn read_trimmed(path: std::path::PathBuf) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

#[cfg(target_os = "linux")]
fn read_u64(path: std::path::PathBuf) -> Option<u64> {
    read_trimmed(path)?.parse().ok()
}

#[cfg(windows)]
fn hwinfo_cpu_temp_c() -> Option<f32> {
    hwinfo::cpu_temp_c()
}

#[cfg(not(windows))]
fn hwinfo_cpu_temp_c() -> Option<f32> {
    None
}

#[cfg(windows)]
mod hwinfo {
    use super::{is_cpu_label, is_gpu_or_storage_label, sane_temp};
    use libloading::Library;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    const FILE_MAP_READ: u32 = 0x0004;
    const MUTEX_WAIT_MS: u32 = 50;
    const WAIT_OBJECT_0: u32 = 0;
    const SENSOR_TYPE_TEMP: u32 = 1;
    const HWINFO_SIG: u32 = u32::from_le_bytes(*b"HWiS");

    type Handle = *mut c_void;

    struct Kernel32 {
        _lib: Library,
        open_file_mapping_w: unsafe extern "system" fn(u32, i32, *const u16) -> Handle,
        map_view_of_file:
            unsafe extern "system" fn(Handle, u32, u32, u32, usize) -> *mut c_void,
        unmap_view_of_file: unsafe extern "system" fn(*const c_void) -> i32,
        close_handle: unsafe extern "system" fn(Handle) -> i32,
        open_mutex_w: unsafe extern "system" fn(u32, i32, *const u16) -> Handle,
        wait_for_single_object: unsafe extern "system" fn(Handle, u32) -> u32,
        release_mutex: unsafe extern "system" fn(Handle) -> i32,
    }

    fn kernel32() -> Option<&'static Kernel32> {
        static K32: OnceLock<Option<Kernel32>> = OnceLock::new();
        K32.get_or_init(|| {
            let lib = unsafe { Library::new("kernel32.dll").ok()? };
            unsafe {
                Some(Kernel32 {
                    open_file_mapping_w: *lib.get(b"OpenFileMappingW").ok()?,
                    map_view_of_file: *lib.get(b"MapViewOfFile").ok()?,
                    unmap_view_of_file: *lib.get(b"UnmapViewOfFile").ok()?,
                    close_handle: *lib.get(b"CloseHandle").ok()?,
                    open_mutex_w: *lib.get(b"OpenMutexW").ok()?,
                    wait_for_single_object: *lib.get(b"WaitForSingleObject").ok()?,
                    release_mutex: *lib.get(b"ReleaseMutex").ok()?,
                    _lib: lib,
                })
            }
        })
        .as_ref()
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn cpu_temp_c() -> Option<f32> {
        let k32 = kernel32()?;
        unsafe { read_cpu_temp(k32) }
    }

    unsafe fn read_cpu_temp(k32: &Kernel32) -> Option<f32> {
        const SYNCHRONIZE: u32 = 0x0010_0000;
        let map_name = wide("Global\\HWiNFO_SENS_SM2");
        let mapping = (k32.open_file_mapping_w)(FILE_MAP_READ, 0, map_name.as_ptr());
        if mapping.is_null() {
            return None;
        }
        let view = (k32.map_view_of_file)(mapping, FILE_MAP_READ, 0, 0, 0);
        if view.is_null() {
            (k32.close_handle)(mapping);
            return None;
        }

        let mutex_name = wide("Global\\HWiNFO_SM2_MUTEX");
        let mutex = (k32.open_mutex_w)(SYNCHRONIZE | 0x0001, 0, mutex_name.as_ptr());
        let locked = if mutex.is_null() {
            false
        } else {
            (k32.wait_for_single_object)(mutex, MUTEX_WAIT_MS) == WAIT_OBJECT_0
        };

        let temp = parse_cpu_temp(view as *const u8);

        if locked {
            (k32.release_mutex)(mutex);
        }
        if !mutex.is_null() {
            (k32.close_handle)(mutex);
        }
        (k32.unmap_view_of_file)(view);
        (k32.close_handle)(mapping);
        temp
    }

    unsafe fn parse_cpu_temp(base: *const u8) -> Option<f32> {
        let sig = read_u32(base, 0);
        if sig != HWINFO_SIG {
            return None;
        }
        let version = read_u32(base, 4);
        let sensor_off = read_u32(base, 20) as usize;
        let sensor_size = read_u32(base, 24) as usize;
        let sensor_count = read_u32(base, 28) as usize;
        let reading_off = read_u32(base, 32) as usize;
        let reading_size = read_u32(base, 36) as usize;
        let reading_count = read_u32(base, 40) as usize;
        if sensor_size < 8 || reading_size < 32 || reading_count == 0 {
            return None;
        }

        let mut best = None;
        for i in 0..reading_count {
            let reading = base.add(reading_off + i * reading_size);
            let kind = read_u32(reading, 0);
            if kind != SENSOR_TYPE_TEMP {
                continue;
            }
            let sensor_index = read_u32(reading, 4) as usize;
            let label = read_ansi(reading.add(12), 128);
            let value = read_f64(reading, 12 + 128 + 128 + 16);
            let Some(temp) = sane_temp(Some(value as f32)) else {
                continue;
            };
            let mut sensor_name = String::new();
            if sensor_index < sensor_count && sensor_size >= 8 {
                let sensor = base.add(sensor_off + sensor_index * sensor_size);
                sensor_name = read_ansi(sensor.add(8), 128);
            }
            let hay = format!("{sensor_name} {label}").to_ascii_lowercase();
            if is_gpu_or_storage_label(&hay) {
                continue;
            }
            if is_cpu_label(&hay) || hay.contains("tctl") || hay.contains("tdie") {
                best = Some(best.map_or(temp, |cur: f32| cur.max(temp)));
            }
        }
        let _ = version;
        best
    }

    unsafe fn read_u32(base: *const u8, offset: usize) -> u32 {
        u32::from_le_bytes(std::ptr::read_unaligned(base.add(offset) as *const [u8; 4]))
    }

    unsafe fn read_f64(base: *const u8, offset: usize) -> f64 {
        f64::from_le_bytes(std::ptr::read_unaligned(base.add(offset) as *const [u8; 8]))
    }

    unsafe fn read_ansi(ptr: *const u8, max: usize) -> String {
        let mut bytes = Vec::new();
        for i in 0..max {
            let b = *ptr.add(i);
            if b == 0 {
                break;
            }
            bytes.push(b);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}
