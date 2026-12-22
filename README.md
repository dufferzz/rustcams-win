# rustcams

Performant multi-camera RTSP CCTV viewer written in Rust.

- Custom **views** with layout + camera slots (saved in `views.toml`)
- Left **camera list** — drag onto grid cells
- Drag cells to **reorder / swap** streams
- Right-click a cell to remove it (asks to confirm)
- Fit modes: Contain / Cover / Fill
- Hover for camera name; status bar (CPU, RAM, network) while the perf overlay is open
- Background pause when unfocused
- Optional **Hikvision NVR** discovery: list cameras via ISAPI, stream through the NVR

Streaming pipeline (RTSP → decode → egui): [docs/streaming.md](docs/streaming.md).

## Requirements

### Linux (Arch/Manjaro)

```bash
sudo pacman -S gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad gst-libav
# Optional NVIDIA HW decode:
sudo pacman -S gst-plugin-nvcodec
```

Portable **AppImage** for GitHub releases is built on Ubuntu 22.04 (glibc 2.35) so the same file runs on Manjaro and on older distros. From Windows, with Docker Desktop running:

```powershell
.\scripts\build-linux-appimage.ps1
# → dist/Citadel_CCTV-linux-x86_64.AppImage
```

On Ubuntu 22.04 (or another Linux machine with the toolchain):

```bash
./scripts/package-linux-appimage.sh
```

On Manjaro, install FUSE 2 once, then run it:

```bash
sudo pacman -S fuse2
chmod +x Citadel_CCTV-linux-x86_64.AppImage
./Citadel_CCTV-linux-x86_64.AppImage
```

If FUSE is not available, extract-and-run still sets `$APPIMAGE` so the in-app updater works:

```bash
APPIMAGE_EXTRACT_AND_RUN=1 ./Citadel_CCTV-linux-x86_64.AppImage
```

Put `cameras.toml` next to the AppImage, pass the path as the first argument, or use `~/.config/citadel-cctv/cameras.toml`. The AppImage carries its own GStreamer plugins and libraries; launch it through the AppImage/`AppRun` so those libraries stay ahead of the host GStreamer install. Do not build the release image on Manjaro itself — that glibc is too new for Ubuntu 22.04. This image is not a GitHub Actions artifact.

Publish a GitHub release (tag must already exist):

```bash
gh release create v0.4.1 \
  dist/Citadel_CCTV-linux-x86_64.AppImage \
  dist/Citadel_CCTV-linux-x86_64.AppImage.sha256
```

When you launch that AppImage, Citadel CCTV checks GitHub Releases in the background and shows a dialog if a newer matching AppImage (plus `.sha256`) exists, including the release notes. Confirm before download; use **Restart now** after it finishes. Toggle this in Settings → About (`Check for updates on launch`), or use **Check for update** for a one-shot check. Cargo/`target/release` builds do not check.

### Raspberry Pi 4 (64-bit)

**64-bit Raspberry Pi OS Bookworm** (or Ubuntu aarch64). 32-bit Pi OS is not supported. Build **on the Pi** so glibc and GStreamer match the device.

From this repo on your PC:

```bash
./scripts/build-on-pi.sh user@pi-hostname
# or: make pi HOST=user@pi
# optional AppImage on the Pi: ./scripts/build-on-pi.sh user@pi --appimage
```

That rsyncs the tree to `~/rustcams`, installs apt + rustup, and runs `cargo build --release` (not fat LTO). Run **`~/rustcams/target/release/rustcams`** with system GStreamer — not a Windows-style `dist/` folder.

Logged in on the Pi:

```bash
./scripts/setup-pi-deps.sh
cargo build --release
./target/release/rustcams
# VideoCore: RUSTCAMS_DECODE=hw ./target/release/rustcams
```

Optional AppImage on the Pi (`CARGO_PROFILE=release` is the aarch64 default): `./scripts/package-linux-appimage.sh` → `dist/Citadel_CCTV-linux-aarch64.AppImage`. That image is for Pi OS-generation glibc, not a substitute for the Ubuntu 22.04 x86_64 release.

eframe uses OpenGL from the OS (Mesa). If the window fails to create, use an X11 session or a desktop with working GL/EGL; Wayland on Pi can be picky.

### Windows

#### Develop / build on Windows (MSVC)

Primary path on Windows: MSVC Rust + MSVC GStreamer, then:

```powershell
.\scripts\build-release.ps1 -Quick
```

Day-to-day: incremental **release** build (no LTO), then refresh only `dist\rustcams\rustcams.exe`
(keeps already-bundled GStreamer DLLs; skips the ZIP). First time, or after changing
the plugin allowlist / GStreamer install, or when shipping a ZIP:

```powershell
.\scripts\build-release.ps1
```

That full script loads the Visual Studio / GStreamer environment, builds the **dist**
profile (fat LTO), creates `dist\rustcams\`, writes `dist\rustcams-windows-x64.zip`,
and prints its SHA-256. Pass `-Clean` to force a clean Cargo rebuild, or `-SkipZip`
to skip compressing the archive. For package-only, use `.\scripts\package-windows.ps1`
(`-SkipBuild`, optional `-Quick` / `-CargoProfile`).

Do **not** mix MinGW GStreamer with `x86_64-pc-windows-msvc` (ABI mismatch).

1. Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (C++ workload) and a recent `x86_64-pc-windows-msvc` Rust toolchain.
2. Install both [GStreamer MSVC 64-bit](https://gstreamer.freedesktop.org/download/) packages (same version; **Complete** recommended while developing):
   - Runtime
   - Development
3. Optional manual env (usually unnecessary when using `build-release.ps1`):

```bat
set PATH=C:\gstreamer\1.0\msvc_x86_64\bin;%PATH%
set PKG_CONFIG_PATH=C:\gstreamer\1.0\msvc_x86_64\lib\pkgconfig
set LIB=C:\gstreamer\1.0\msvc_x86_64\lib;%LIB%
```

(Adjust the prefix if your installer used a different path; the Runtime/Devel installers also set `GSTREAMER_1_0_ROOT_MSVC_X86_64`.)

```bat
cargo build --release
```

#### Cross-build from Linux (Arch/Manjaro)

Produces a MinGW `rustcams.exe` plus bundled GStreamer under `dist/rustcams/`.

1. Install toolchain:
   ```bash
   sudo pacman -S mingw-w64-gcc wine
   rustup target add x86_64-pc-windows-gnu
   ```
2. Download matching **MinGW** runtime + devel MSIs from
   [gstreamer.freedesktop.org](https://gstreamer.freedesktop.org/download/) into `.cross/gst/`.
3. Unpack both into the same tree (one-time):
   ```bash
   mkdir -p .cross/gst/mingw_root
   wine msiexec /a .cross/gst/gstreamer-1.0-mingw-x86_64-VERSION.msi /qn \
     TARGETDIR="$(pwd)/.cross/gst/mingw_root"
   wine msiexec /a .cross/gst/gstreamer-1.0-devel-mingw-x86_64-VERSION.msi /qn \
     TARGETDIR="$(pwd)/.cross/gst/mingw_root"
   ```
4. Build + package:
   ```bash
   make windows
   # or: ./scripts/package-windows-cross.sh
   ```
   First time only, fetch/unpack MinGW GStreamer: `make windows-gst` (or let `make windows` do it).

Copy `dist/rustcams/` to a Windows PC and run `rustcams.exe` from that folder (no system GStreamer install required). Use **MinGW** GStreamer with the `x86_64-pc-windows-gnu` Rust target only — not MSVC packages.

#### Portable layout

Both packaging scripts produce `dist/rustcams/` with:

```text
rustcams.exe
*.dll                          # runtime closure only (beside exe — required on Windows)
gst-plugin-scanner.exe
cameras.example.toml
gstreamer\bin\                 # helpers (scanner / gst-inspect)
gstreamer\lib\gstreamer-1.0\   # allowlisted plugins (RTSP/decode/D3D11/…)
licenses\gstreamer\
```

`package-windows.ps1` copies **only** the plugins rustcams needs (RTSP, RTP depay, H.264/H.265 parse, libav + D3D11/Media Foundation decoders, convert/scale, JPEG) and the runtime DLL dependency closure of the exe + those plugins — not the full GStreamer install. On Windows, runtime `*.dll` must sit next to `rustcams.exe` because the loader resolves imports before `main` can adjust `PATH`. At startup, rustcams sets `GST_PLUGIN_PATH` to `gstreamer\lib\gstreamer-1.0`. MSVC builds may still need the [Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist) on target PCs.

GStreamer / codecs have LGPL/GPL obligations when redistributing — keep the copied license files with the package.

**Decode (default = software):** rustcams uses an **explicit** pipeline (`rtph264depay` → `h264parse` → decoder), not `decodebin`. By default it selects **libav** (`avdec_h264` / `avdec_h265`), which measured smoother than DXVA on multi-cam grids (lower emit gaps around keyframes). In **Settings → Display → Decoder**, choose **NVDEC** for NVIDIA GPUs (`nvh264dec` / `nvh265dec`; install `gst-plugin-nvcodec` on Arch/Manjaro), or **Auto hardware** for D3D11/MF/NV/V4L2. H.264 hardware decode sets `compliance=flexible` so cameras whose SPS omit reorder limits do not hold a full DPB before output. `RUSTCAMS_DECODE=nvdec` / `hw` / `sw` overrides the saved setting. NVDEC converts and scales on the GPU when CUDA `cudaconvert` / `cudascale` are available (they need NVIDIA NVRTC); otherwise it still decodes on the GPU and downloads frames for CPU scale. In NVDEC mode, CUDA–GL interop also keeps display on the GPU. Software and Auto hardware still upload CPU frames. Settings → Display reports NVRTC / GPU-scale state and links to the CUDA Toolkit installer when it is missing. **Settings → Display → Background streams** (default on) keeps the rest of the grid live in camera fullscreen so exit is instant. In **Debug** (Settings → Diagnostics, or `RUSTCAMS_DEBUG=1`), per-stream `dec=` shows the factory in use.

## Config

```bash
cp cameras.example.toml cameras.toml
# edit — cameras.toml is gitignored; never commit it
```

Launch without a file: rustcams starts with a warning; add cameras by editing `cameras.toml`.
The file is resolved as an **absolute** path (session autostart such as XFCE
often uses `$HOME` as the working directory, which is not the app folder).
Search order: next to the AppImage; next to the real executable or a few
directories above it (so `target/release/rustcams` still finds a repo
`cameras.toml`); `~/.config/citadel-cctv/cameras.toml`; then the current
directory if a file is there. Native Linux falls back to the XDG path. The
config is re-read every 5 seconds if the file appears or changes.

Views are auto-saved next to the config as `views.toml` whenever you change
layout, drag cameras, or click a library camera into a selected cell. The last
selected view is remembered in `ui.toml` and restored on launch. Portable
Windows builds load `cameras.toml` / `views.toml` next to `rustcams.exe`.
AppImages use `cameras.toml` next to the `.AppImage` file if present, otherwise
`~/.config/citadel-cctv/` (so views can be saved; the image itself is read-only).

### Shape

```toml
[nvr]
host = "198.51.100.20"
http_port = 49000
rtsp_port = 49002
username = "admin"
password = "..."
stream = "sub"       # main | sub | third
protocols = "udp"    # udp | tcp | udp+tcp

[[cameras]]
id = "front_ptz"
name = "Front PTZ"
url = "rtsp://admin:pass@192.0.2.10:554/Streaming/Channels/102"

[[cameras]]
id = "front"
name = "Front"
url = "rtsp://admin:pass@192.0.2.10:554/Streaming/Channels/201"

[viewer]
default_layout = "3x3"
default_fit = "fill"   # contain | cover | fill
pause_when_unfocused = false
```

Each `[[cameras]]` entry needs `id` and a camera-direct RTSP `url` (credentials
embedded). There is no shared `[ptz]` section. PTZ is on for every camera
unless that entry sets `ptz = false`.

### Direct cameras

Omit `[nvr]`. Grid and fullscreen both use each camera’s `url`.

### Hikvision NVR mode

Add an `[nvr]` block (`enabled = true` by default). Uncheck **Use NVR** in Settings
(or set `enabled = false`) to keep the host/password in `cameras.toml` but stream
from `[[cameras]]` URLs only. On startup with NVR enabled, rustcams calls
`GET /ISAPI/ContentMgmt/InputProxy/channels` (HTTP digest) and builds grid RTSP
URLs through the NVR:

```text
rtsp://user:pass@NVR:{rtsp_port}/Streaming/Channels/{channelNo * 100 + streamType}
```

`streamType`: `1` main, `2` sub, `3` third (config `stream = "main"|"sub"|"third"`).

Listed cameras keep stable ids (for `views.toml`) by matching the host and lens
in `url` (`/Streaming/Channels/101` → lens 1, `…/201` → lens 2), or an explicit
`channel = N`. Unmatched discovered channels get slug ids from the NVR name.
Fullscreen uses the camera `url` (rewritten to main stream). PTZ uses the NVR
`PTZCtrlProxy` channel and falls back to the camera’s ISAPI if that fails.

## Run

```bash
cargo run --release
```

### Perf / debug

| Knob | Effect |
|------|--------|
| Toolbar **Debug** | On-screen per-stream fps, size, decoder, stale frames, RGBA copy cost, emit `gap_ms`; status-bar UI/tex rates |
| `RUSTCAMS_DEBUG=1` | Starts with Debug on; logs `perf summary` / `perf stream` / `perf ui` every 5s |
| `RUSTCAMS_DECODE=nvdec` | Force NVIDIA NVDEC (`nvh264dec` / `nvh265dec`); same as Settings → NVDEC |
| `RUSTCAMS_DECODE=hw` | Force auto hardware (D3D11/MF/NV, or V4L2 on Pi/Linux) |
| `RUSTCAMS_DECODE=sw` | Explicit software decode (same as default) |
| Settings → **Write stutter-stats.log** | Optional hitch log next to `cameras.toml` (~2s). Off by default. |
| Settings → **Write citadel.log** | Optional app log next to `cameras.toml`. Off by default. Turn on when diagnosing a problem. |
| `RUST_LOG=rustcams=debug` | Verbose module logs (links, stops, …) |
| `GST_DEBUG` | GStreamer traces — **dev only**; can log RTSP userinfo. Leave unset in production. |

```bash
RUSTCAMS_DEBUG=1 RUST_LOG=rustcams=info cargo run --release
```

Deep dive: [docs/streaming.md](docs/streaming.md).
## Controls

| Action | How |
|--------|-----|
| Switch / create views | Toolbar dropdown, ➕, ✎ Rename, 🗑 Delete |
| Layout | Toolbar `1` / `2` / `2×2` / `3×3`… (`2` = stacked dual / vertical split; `2×2` is toolbar-only) |
| Fit mode | Settings — Contain / Cover / Fill |
| HD | Toolbar toggle — main `…01` / `101` vs sub `…02` / `102` (1 / 2 / 2×2 only; denser grids force sub) |
| Assign camera | Drag from left list onto a cell, or click a list camera to replace the selected cell |
| Select camera | Click a cell (or the library) — green border if PTZ, red if not. D-pad or arrow keys move this on the grid. Down from the last row opens the next view that has cameras (same column, first row); Up from the first row opens the previous. **Enter** shows the selected camera as 1×1. Cross/X confirms (camera fullscreen) |
| Reorder | Drag a cell onto another cell (swap) |
| Clear cell | Right-click, then confirm |
| Fullscreen | Double-click / Cross(X) / `Esc` / right-click — switches that cam to **direct main** RTSP; keeps PTZ on that cam |
| Full screen | ⛶ toolbar or **F11** — true OS/monitor fullscreen; `Esc` / F11 / right-click grid / Triangle toggles (after camera FS) |
| Settings | ⚙ toolbar — tabs for NVR, gates, ANPR, display, diagnostics |
| Open gates | Toolbar **Gates** or DualShock **Share**, then confirm (Enter / ✕ / OK). Any other controller button or Cancel aborts. |
| ANPR watchlist | Settings → **ANPR** — Hikvision `alertStream`, plate list, per-plate sound (`alert` / `kim`). Popup + audio only; no clips saved. |
| Camera audio | Toolbar speaker — when on, plays PCMU/PCMA from the **selected** camera (intercoms). Off by default; saved in `ui.toml`. |
| Second window | 🖵 toolbar — auxiliary window for another monitor; click a cell to select (one camera / PTZ target at a time) |
| Debug | Settings → Diagnostics — resizable performance monitor with per-stream health, codec, gap colors, CPU/GPU load, RAM/VRAM, and temperatures; status bar while open. Close with the window button. |
| Log | Settings → Diagnostics — in-app log console (Windows release builds hide the OS console). Optional `citadel.log` file is also here. |
| PTZ pan / tilt | Sidebar pad (including diagonals), or arrow keys while that camera is fullscreen |
| PTZ zoom | Sidebar `−` / `+`, or `=` / `+` / PageUp in; `-` / PageDown out |
| PTZ focus | Sidebar **F−** / **F+**, DualShock L1/R1, or `,` / `.` |
| PTZ home | Sidebar `H` |
| PTZ presets | Sidebar **Presets** — click a preset to go there |
| PTZ patrols | Sidebar **Patrols** — shown when the selected camera has patrols; click to start |
| PTZ park action | Sidebar **Park On/Off** — idle return to preset/patrol (NVR `PTZCtrlProxy` `parkaction`); click to toggle |
| PTZ (DualShock 4) | Left stick pan/tilt (D-pad too in camera fullscreen); L2/R2 zoom; L1/R1 focus; D-pad on the grid moves selection and steps into the next or previous camera view past the last or first row; Cross/X = select (camera fullscreen); Triangle = back from camera FS, or toggle OS fullscreen on the grid; Square = patrol 1 |

With **`[nvr]`**, video still comes from the NVR. PTZ uses the NVR
(`PUT /ISAPI/ContentMgmt/PTZCtrlProxy/channels/{channel}/continuous`) and
falls back to camera ISAPI (`http://{camera}:80/ISAPI/PTZCtrl/…`) if the NVR
route fails. While a stick or pad is held, the same pan/tilt/zoom XML is
re-sent about every 400 ms so the dome keeps moving. Digest is warmed when
you **select** a camera. Speeds default to move 30 / zoom 25. Every camera
is PTZ unless it sets `ptz = false`.

**Fullscreen** keeps that camera’s grid/substream running and opens a second
**direct main-stream** pipeline (same `url` rewritten to `…01`) at decode
width 1280 on software / Auto hardware, or the screen’s long edge on NVDEC. Pipelines always use `appsink sync=false` with a ~450–500 ms RTSP
jitterbuffer (no `videorate`); grid panes cap size/fps by layout. Exit fullscreen
drops the HD pipeline and shows the still-live substream.

## Notes

- Only cameras in the active view are decoded. **Background streams** (Settings → Display, default on) keeps the grid live during camera fullscreen so exit is instant. The selected camera’s substream stays up either way; HD is an extra fullscreen pipeline. Turn background streams off to stop hidden streams and save CPU/GPU.
- Prefer substreams (`stream = "sub"`, `/…02`) for grid viewing.
- Dense grids (3×3+) always use substreams and a moderate decode width (e.g. 5×5 → 352 px, 6×5 → 288 px) so OSD timestamps stay readable. Camera fullscreen opens a separate main-stream pipeline for that camera.
- Default RTSP transport is **UDP** (LAN-friendly) unless you set `protocols` in config. On failure, reconnects alternate to **TCP** when protocols are not pinned. Some Hikvision cams return SETUP **500** with TCP interleaved — pin `protocols = "udp"` in `cameras.toml` if needed.
- Default video decode is **software** (`avdec_*`), with the same 1×1 / fullscreen widths as v0.3.14 (640 / 1280). NVDEC can decode 1×1 and fullscreen at the monitor’s long edge. Use `RUSTCAMS_DECODE=hw` for DXVA (Windows) or V4L2 (Raspberry Pi); compare hitch with `stutter-stats.log` (`gap_ms`).
- **Low performance** (Settings → Display) is for older PCs: smaller decode widths, a customisable grid FPS cap (default 10), cheaper scaling, hidden streams stopped, UI animation off. Settings → Diagnostics → **Write citadel.log** records startup, decoder, and H.264 vs H.265 codec mix when you need a file to send. Software H.265 (`avdec_h265`) costs more CPU than H.264.
- Opening many streams to one camera IP can hit its concurrent-session limit; use fewer slots or substreams only.
- In NVR mode, concurrent viewers hit **one** NVR. Prefer substreams and fewer slots; the NVR’s own session limits still apply.

Pipeline details: [docs/streaming.md](docs/streaming.md).

## Production (LAN kiosk)

This is a local viewer, not a network service. Treat the workstation as part of the camera system.

- Dedicated OS account; auto-lock the screen; do not run as Administrator/root.
- Copy `cameras.example.toml` to `cameras.toml` (gitignored). On Linux the app writes that file as mode `600`; keep `~/.config/citadel-cctv/` at `700`. On Windows, restrict the folder to your user (`icacls`).
- Autostart with an explicit path (`rustcams /path/to/cameras.toml`) so a `cameras.toml` a few directories above the binary cannot be picked up by accident.
- Isolate cameras on their own VLAN. Pin `protocols = "tcp"` in `cameras.toml` if that L2 is not fully trusted (default UDP is sniffable).
- Leave Debug overlay, stutter-stats.log, citadel.log, and `GST_DEBUG` off on the kiosk.
- Before a release: `cargo audit`. GitHub Releases must not include a real `cameras.toml`.

