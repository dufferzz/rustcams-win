# Streaming: connection to display

How Citadel CCTV (rustcams) takes an RTSP camera from config to pixels on screen.

Video is **RTSP only**. HTTP is used for Hikvision NVR discovery (ISAPI), PTZ, and optional gate/door open (`PUT /ISAPI/AccessControl/RemoteControl/door/{id}`), not for media. The UI is **eframe/egui + glow (OpenGL)**. In **NVDEC** mode, frames stay on the GPU through display when CUDA–GL interop is available. Software and Auto hardware still upload CPU RGBA as egui textures.

---

## Big picture

```
cameras.toml  →  resolve URLs
      ↓
ViewerApp::desired_streams()   (layout / HD / fullscreen tiers)
      ↓
StreamManager::sync_active()   (start / stop / reconnect pipelines)
      ↓
Per camera GStreamer pipeline:
  rtspsrc → rtph26xdepay → h26xparse → decoder
    → [optional CUDA / D3D11 postproc when HW decode]
    → NVDEC GPU display: queue → appsink (CUDA RGBA)
    → otherwise: queue → videoconvert → videoscale → capsfilter(RGBA) → appsink
      ↓
appsink callback: keyframe gate → keep CUDA buffer, or copy RGBA → latest-frame ring
      ↓
UI thread (~16 ms): CUDA → GL texture, or ColorImage → TextureHandle
      ↓
paint grid / fullscreen cell → egui painter.image()
```

| Stage | Owner | Main files |
|-------|--------|------------|
| Config / URLs | `ViewerApp` + config resolve | `config.rs`, `nvr.rs` |
| Which streams to run | UI each frame | `app/mod.rs` |
| Pipeline lifecycle | `StreamManager` | `stream.rs` |
| Explicit decode linking | GStreamer pad-added | `gst_link.rs`, `gst_env.rs` |
| Texture upload + paint | UI thread | `app/mod.rs`, `app/ui.rs` |

There is **no Tokio/async runtime** for video. Sync Rust on the UI thread drives sync/upload; GStreamer uses its own streaming/decode threads for the pipeline and appsink callback.

---

## 1. Bootstrap

On startup (`main.rs` → `ViewerApp::new` → `StreamManager::new`):

1. `configure_bundled_gstreamer()` points at the exe-adjacent `gstreamer/` tree (packaged builds). On Linux it also prepends the bundled lib directory to `LD_LIBRARY_PATH` and uses a private registry under `~/.cache/citadel-cctv/`, so AppImage plugins load the bundled GStreamer libraries instead of the host copies.
2. `gst::init()`.
3. Hardware decoder ranks are adjusted (`prefer_hardware_decoders`) and D3D11 postproc availability is probed (`d3d11_postproc_available`).

See `gst_env.rs`.

**Default decode path is software (`avdec_h264` / `avdec_h265`).** DXVA/`d3d11h264dec` caused ~300–900 ms emit gaps around GOP boundaries on this workload; libav is smoother. Settings → **Display → Decoder** can select **NVDEC** (NVIDIA) or **Auto hardware**. `RUSTCAMS_DECODE=nvdec` / `hw` / `sw` overrides the saved setting.

---

## 2. Establishing the RTSP URL

Media never opens a custom TCP stack for video. The app resolves an RTSP URL, then hands it to GStreamer’s `rtspsrc`.

### Direct mode (`[nvr]` absent)

Each `[[cameras]]` entry supplies `url = "rtsp://..."`. Resolve produces a `CameraConfig` with:

- `url` — used for the grid
- `direct_url` — often a rewrite toward the camera’s main stream (used in fullscreen when set)
- optional `protocols` (`udp` / `tcp` / `udp+tcp`)

### Hikvision NVR mode (`[nvr]` present and `enabled = true`)

1. HTTP digest `GET` to  
   `http://{host}:{http_port}/ISAPI/ContentMgmt/InputProxy/channels`
2. Parse XML channels; match `[[cameras]]` overrides by channel, host+lens, or name.
3. Build the grid RTSP URL:

   ```
   rtsp://user:pass@NVR:{rtsp_port}/Streaming/Channels/{channelId*100 + streamDigit}
   ```

   Stream digits: `1` = main, `2` = sub, `3` = third (`nvr::build_rtsp_url`).

4. Fullscreen keeps the grid/substream pipeline and opens a second HD stream, preferring `direct_url` (camera LAN main stream) when available.
5. PTZ in NVR mode `PUT`s `/ISAPI/ContentMgmt/PTZCtrlProxy/channels/{InputProxy id}/continuous` (same as Hikvision’s NVR proxy). Park On/Off uses `GET`/`PUT` `…/parkaction` on that same proxy (camera `PTZCtrl` only if the proxy call fails). Direct mode uses camera `http://{cam}:80/ISAPI/PTZCtrl/…`. The worker re-sends the continuous XML about every 400 ms while the stick/pad is held (Hikvision expires a move in ~1 s). Manual focus is `PUT /ISAPI/System/Video/inputs/channels/{ch}/focus` (`FocusData`), not the continuous PTZ XML.

### Stream digit rewriting

`nvr::rewrite_stream_digit` rewrites the last digit of `/Streaming/Channels/N` to the tier’s `StreamType` (main/sub/third). That is how layout/HD changes quality without rebuilding the whole camera list.

---

## 3. Deciding what to decode

Every UI frame (`eframe::App::update`):

1. Focus / minimize + `pause_when_unfocused` → whether streams are **active**.
2. `sync_streams(active)` → `streams.sync_active(&desired)`.
3. `update_textures(ctx)`.
4. Paint grid or fullscreen.

### `StreamRequest`

Built in `ViewerApp::desired_streams()` (`app/mod.rs`):

| Field | Meaning |
|-------|---------|
| `id` | Camera id |
| `url` | Final RTSP URL (after digit rewrite) |
| `protocols` | Optional transport override |
| `max_width` | Cap after scale (height capped to same value) |
| `max_fps` | Tier hint (substream fps); not a `videorate` element |

### Which cameras get pipelines

- Normally: every slotted camera in the **active view**.
- **Background streams** (Settings → Display, default **on**): camera fullscreen keeps the rest of the grid decoding, so leaving fullscreen is instant.
- The selected camera’s grid/substream also stays up in fullscreen. HD is a second pipeline (`{camera}#fullscreen`). Exit drops only that HD stream.
- With background streams **off**, 1×1 layout or camera fullscreen decode only the visible camera(s); hidden streams stop and reconnect on exit. The selected camera’s substream still stays up.

### Quality tiers (`stream_tier`)

| Context | max_width | max_fps | Stream |
|---------|-----------|---------|--------|
| Camera fullscreen | 1280 (NVDEC: screen long edge) | 30 | Main (second pipeline) |
| 1×1 HD | 1280 (NVDEC: screen long edge) | 30 | Main |
| 1×1 | 640 (NVDEC: screen long edge) | 15 | Sub |
| Two HD / Sub | 960@20 / 640@15 | Main / Sub |
| 2×2 HD / Sub | 640@15 | Main / Sub |
| 3×3 | 480 @ 15 | **Sub only** |
| 4×4 | 400 @ 15 | **Sub only** |
| 5×5 | 352 @ 15 | **Sub only** |
| 6×5 | 288 @ 15 | **Sub only** |
| 6×6 | 288 @ 15 | **Sub only** |

These are the **defaults**. Software and Auto hardware keep the v0.3.14 1×1 / fullscreen widths (640 / 1280) and a 1920 cap. NVDEC seeds 1×1 and camera fullscreen from the monitor’s long edge and allows up to 7680. Settings → **Grid decode width** (saved in `ui.toml`) overrides `max_width` per layout. Type a value, then press Enter or **Apply decode widths**. Settings → **Low performance** caps widths and fps (grid FPS cap is customisable, default 10), uses nearest-neighbour scale, limits decoder threads, stops hidden streams, and paints at ~30 Hz.

Fullscreen HD prefers `direct_url` with protocols cleared (UDP default unless `protocols` is set). The grid/substream keeps the NVR/grid URL and configured protocols.

HD is only offered for layouts One / Two / Grid2; denser grids force substream + the pixel budgets above.

---

## 4. Pipeline graph

Built in `start_pipeline` (`stream.rs`). One pipeline per active camera.

**No `decodebin` and no `videorate`.** Linking is explicit on `rtspsrc` pad-added (`gst_link::link_explicit_video`).

```
[Network RTSP]
      │
   rtspsrc
      │ pad-added (H264 / H265 RTP)
   rtph264depay / rtph265depay
      → h264parse / h265parse
      → decoder
           default: avdec_h264 / avdec_h265
           Settings NVDEC / RUSTCAMS_DECODE=nvdec: nvh264dec / nvcudah264dec
           Settings Auto hardware / RUSTCAMS_DECODE=hw: d3d11h264dec / … (MF / NV / V4L2 fallbacks)
      │
      ├── NVDEC + CUDA scale + CUDA–GL: cudaconvert → cudascale → caps(CUDA RGBA) → queue → appsink
      ├── NVDEC + CUDA scale (needs NVRTC): cudaconvert → cudascale → caps(RGBA) → cudadownload
      ├── NVDEC + cudadownload: cudadownload (CPU convert/scale after)
      ├── NVDEC fallback / HW + D3D11 plugins: d3d11convert → d3d11scale → caps(RGBA) → d3d11download
      └── else: direct link from decoder
      ▼
 queue (leaky downstream, max 4 buffers)
      → videoconvert → videoscale → capsfilter (RGBA, ≤ max w/h)
      → appsink
```

### `rtspsrc` knobs (hardcoded)

| Property | Value |
|----------|--------|
| `latency` | 450 ms (≤640 px) / 500 ms (wider) — smooths GOP/jitter |
| `protocols` | udp or tcp (or multi-protocol override from config) |
| `drop-on-latency` | **false** (dropping on latency clipped around IDRs → hitch) |
| `do-retransmission` | false |
| `do-rtsp-keep-alive` | true |
| `timeout` / `tcp-timeout` | 5 s |

### Decode / display knobs

- **Scale method:** `nearest-neighbour` if `max_width ≤ 400`, else `bilinear`.
- **Clock sync on appsink:** always `sync=false`. Clock sync held frames then dropped late ones in bursts (~GOP hitch).
- **appsink:** `max-buffers=1`, `drop=true`, `max-lateness=-1`, `qos=false`.
- **H.264 hardware decoder (`nvh264dec` / `d3d11h264dec`):** `compliance=flexible`, and `max-display-delay=0` when the property exists. Hikvision Main-profile SPS often leaves `bitstream_restriction` unset, so the default AUTO mode infers a DPB-sized reorder window and holds ~5–8 pictures (about 300–500 ms at 15 fps) before output. Flexible uses very-low-latency DPB bumping so frames leave as soon as they are decoded. Software `avdec_h264` does not use this DPB path.
- **Keyframe gate:** after connect/reconnect, delta/corrupt buffers are dropped until the first keyframe (queue probe + appsink). Upstream `ForceKeyUnit` is sent to request an IDR ASAP.
- **Audio:** RTSP audio pads (`application/x-rtp, media=audio`) are not decoded for video. They are linked to `fakesink` so `rtspsrc` does not stall (`gst_link::is_rtp_or_raw_audio_caps`).

### Decoder selection (`gst_link.rs` / Settings / env)

Settings → Display → **Decoder** is saved in `ui.toml` as `decode_backend`. `RUSTCAMS_DECODE` overrides that when set.

| Setting / `RUSTCAMS_DECODE` | Behavior |
|-----------------------------|----------|
| Software / unset / `sw` / `software` / `avdec` | Software (`avdec_*`) — **default** |
| NVDEC / `nvdec` / `nv` / `nvidia` | Prefer `nvh264dec` / `nvh265dec` (then `nvcudah264dec` / `nvcudah265dec`), else SW |
| Auto hardware / `hw` / `hardware` / `d3d11` | Prefer `d3d11h264dec` / `d3d11h265dec`, then MF/NV, then V4L2 (`v4l2sl*` / `v4l2h*`), else SW |

When NVDEC is used and `cudaconvert` / `cudascale` exist, frames are converted and scaled on the GPU in `CUDAMemory`. If CUDA–GL interop succeeds, those CUDA RGBA frames go to appsink and the UI copies them into OpenGL textures. That GPU display path is **NVDEC only**. Software and Auto hardware still download / convert on the CPU and upload egui textures. If interop is unavailable, NVDEC falls back to `cudadownload` into the leaky queue. `cudaconvert` / `cudascale` need NVIDIA NVRTC (`nvrtc64_*.dll` on Windows, `libnvrtc.so` on Linux); without it, NVDEC still decodes on the GPU and `cudadownload` copies full frames for CPU convert/scale. Settings → Display shows whether NVRTC / GPU scale / GPU display is active and links to the CUDA Toolkit installer when the library is missing. Restart the app after installing CUDA. If CUDA download is missing, NVDEC tries the D3D11 convert/scale/download path. When D3D11 decode is used and `d3d11convert` / `d3d11scale` / `d3d11download` exist, the same pattern uses `D3D11Memory`. On link failure (or Linux V4L2 without CUDA download), decoder links straight to the queue (CPU convert/scale).

On a **Raspberry Pi 4**, build natively (`scripts/build-on-pi.sh` / `scripts/setup-pi-deps.sh`) and pick **Auto hardware** (or `RUSTCAMS_DECODE=hw`) so the explicit chain can pick VideoCore V4L2 decoders. The UI still needs host Mesa OpenGL/EGL; if the window fails to create, try an X11 session.

`prefer_hardware_decoders` still ranks HW factories above SW for any path that uses ranks; the explicit graph uses Settings / env, not factory rank.

The selected decoder name is stored on the slot and shown in the debug overlay / stutter log (`dec=`).

---

## 5. Frame handoff (appsink → ring)

On GStreamer’s streaming thread, the appsink `new_sample` callback:

1. Pulls the sample; applies keyframe / corrupt filters.
2. Maps plane 0 as readable RGBA.
3. Copies into a contiguous `Vec<u8>` (`copy_rgba_plane`, respects stride).
4. Allocates a global monotonic `seq` and wraps `VideoFrame { width, height, rgba, seq }` in an `Arc`.
5. Stores it in `slot.frame: Arc<Mutex<Option<Arc<VideoFrame>>>>`, replacing any unread frame (**stale**).
6. Only then stores `latest_seq` with `Release` ordering — so the UI never sees a new sequence number paired with old pixels.
7. Updates emit-gap counters (`emit_gap_max_ms`) for stutter diagnosis.

```rust
// Conceptual shape
pub struct VideoFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: FramePixels, // CPU RGBA, or a CUDA buffer in NVDEC GPU display
    pub seq: u64,
}
```

Software and Auto hardware still upload CPU RGBA via egui/glow. NVDEC GPU display copies CUDA frames into OpenGL textures on the UI thread.

---

## 6. Threading model

| Actor | Thread | Responsibility |
|-------|--------|----------------|
| `ViewerApp` | UI / egui (~60 Hz) | Config, views, textures; calls `sync_active` / `frame_if_newer` |
| `StreamManager` | API on UI thread; pipelines live under it | `HashMap` of `SlotState` |
| GStreamer | Internal streaming / decode threads | Elements + appsink callback |
| Bus poll | UI thread inside `sync_active` | Non-blocking `bus.pop()` for Error / Eos |
| `PtzWorker` | Dedicated `ptz-worker` thread | ISAPI HTTP for PTZ (not on the video path) |

Handoff is lock + atomics only: appsink writes the latest frame; UI clones the `Arc` (or `try_unwrap`s it to avoid a pixel copy when unique).

---

## 7. Display (egui)

`update_textures` (`app/mod.rs`):

1. For each **displayed** camera, call `frame_if_newer(id, tex.seq)`.
2. NVDEC CUDA frames: copy into a GL texture and paint with a glow callback.
3. Otherwise prefer `Arc::try_unwrap` so RGBA ownership moves into the `ColorImage` without cloning; otherwise clone pixels.
4. Transmute RGBA → `Color32` (opaque) → `ColorImage`.
5. `TextureHandle::set` or `ctx.load_texture`.
6. Dense grids (3×3 through 6×6, including 6×5) use `TextureOptions::NEAREST`; others use `LINEAR`.
7. Upload every tile that has a newer frame (uploads are cheap relative to decode).
8. `paint_cell_contents` / `draw_grid` draw GPU textures or `painter.image()` with fit mode Contain / Cover / Fill.

Repaint cadence: ~16 ms when active, ~250 ms when paused.

Cell placeholders: Connecting… / Reconnecting… / Error / Offline / Paused (`app/ui.rs`).

### Stutter / perf logging

While Debug is on (Settings → Diagnostics / `RUSTCAMS_DEBUG=1`), the overlay shows per-stream rates. **Write stutter-stats.log** in Settings (off by default) appends a snapshot every ~2 s next to `cameras.toml`:

- UI / texture FPS and upload cost
- Per cam: `out` / `in` fps, stale, drops, **`gap_ms`** (worst emit spacing), `copy_us`, `dec=`

`gap_ms` is the main hitch metric: with SW decode, steady panes are typically ~100–180 ms at 15 fps; HW decode often showed 300–900 ms around keyframes.

---

## 8. Reconnect and errors

Not a formal state machine — slot flags and timers:

```
Running (pipeline Some)
    → bus Error / Eos
    → stop pipeline
    → failures++
    → maybe flip UDP ↔ TCP
    → schedule_reconnect
No pipeline + reconnect_at ≤ now
    → start_pipeline again
start_pipeline fails
    → schedule_reconnect
```

**Backoff** (`schedule_reconnect`): failures 1 → 2 s, 2 → 5 s, 3–5 → 10 s, else 20 s.

**Transport flip:** only if protocols are **not** pinned to a single mode **and** `failures >= 2`. Multi-protocol config like `udp+tcp` is set directly on `rtspsrc`; reconnect still starts on UDP then can flip.

**Config change** (url / protocols / max_width / max_fps / decoder / low performance): drop GPU textures, wait for the old pipeline to reach Null, reset failures, restart immediately. A pipeline that stays Playing with no frames for 8 s is treated as stalled and reconnected.

**Pause:** optional `stop_all` + clear textures when unfocused/minimized; restart on focus.

Errors are shortened for the UI (`short_error` maps common RTSP/auth failures). Credentials are stripped from logs via `redact_url` / `redact_secrets`.

---

## 9. Multi-camera / views

| Piece | Role |
|-------|------|
| `Layout` | 1, 2 (stacked), 2×2 … 6×6, plus 6×5 (`layout.rs`) |
| `View.slots` | Which camera id sits in which cell (`views.toml`) |
| Active view only | Only that view’s slotted cameras are requested |
| Fullscreen | Double-click / Cross(X) → higher tier (+ direct URL when available); Esc / right-click / Triangle exits. Enter shows the selected camera as 1×1. F11 toggles OS fullscreen |
| Select / PTZ | Click a cell (or library) → amber border; PTZ pad/keys target that camera |
| DnD | Library → cell, cell ↔ cell swap (`app/ui.rs`) |

---

## Ownership summary

```
ViewerApp (UI thread)
  ├── cameras: Vec<CameraConfig>      // resolved URLs / PTZ metadata
  ├── views: ViewStore                // which cam in which cell
  ├── streams: StreamManager          // GStreamer + frame rings
  │     └── slots[id]: SlotState
  │           pipeline, frame ring, latest_seq, error,
  │           transport, reconnect_at, failures, counters
  ├── textures: HashMap<id, TexCache> // egui GPU textures + last seq
  └── ptz: PtzWorker                  // separate thread; selected-camera control
```

- Connection lifecycle / reconnect → `StreamManager`
- Which URLs and tiers → `ViewerApp`
- Pixel buffer until upload → `Arc<VideoFrame>` in the slot
- GPU texture → egui `TexCache` on the UI thread

---

## Config that affects streaming

### `[nvr]`

`host`, `http_port`, `rtsp_port`, `username`, `password`, `stream` (main/sub/third), `protocols`

### `[[cameras]]`

`id`, `name`, `url`, `channel`, `stream`, `protocols`

### `[viewer]`

`app_name`, `default_layout`, `default_fit`, **`pause_when_unfocused`**

### Runtime UI (not TOML)

- HD toolbar toggle
- Layout buttons
- Camera fullscreen
- Fit: contain / cover / fill
- Decoder, low performance, background streams, grid decode width (`ui.toml`)

### Environment

| Variable | Effect |
|----------|--------|
| `RUSTCAMS_DECODE` | `nvdec` / `hw` / `sw` override Settings → Decoder |
| Settings → Background streams | Keep grid pipelines alive in camera fullscreen (default on; saved in `ui.toml`) |
| `RUSTCAMS_DEBUG` | Perf overlay on at start; periodic `perf *` logs |
| Settings → Diagnostics → **Write citadel.log** | Optional. Writes `citadel.log` next to `cameras.toml` (rotated at 2 MiB). Off by default. Startup, host CPU/RAM, decoder, codec (H.264/H.265), native decode size, time-to-first-frame, codec mix, stream start/fail, reconnects. |
| `RUST_LOG`, `GST_DEBUG` | Module / GStreamer traces. `GST_DEBUG` can include RTSP userinfo — do not enable on a kiosk. |
| Bundled GStreamer | Exe-relative tree on Windows packages |

---

## Edge cases

| Topic | Behavior |
|-------|----------|
| Reconnect | Backoff + UDP↔TCP after repeated failures unless protocols pinned |
| RTSP 500 on some Hikvision cams | Often TCP interleaved issues — pin `protocols = "udp"` |
| Pause when unfocused | Stops all pipelines and clears textures when enabled |
| Audio | Explicitly ignored |
| HTTP video | Not supported |
| Stale frames | Ring overwritten before UI read — counted in debug / stutter log |
| Many streams to one NVR/IP | Session limits can fail; keep grids modest or use substreams |
| Fullscreen vs grid URL | Fullscreen HD may use direct main; the substream stays on the NVR/grid URL |
| Dense grids | Forced substream + max_width above; HD disabled |
| Background streams | Default on: fullscreen keeps the grid decoding so exit is instant. Settings toggle can stop hidden streams instead. The selected camera’s substream stays up either way |
| Green flash on connect | Keyframe gate + ForceKeyUnit |
| Clock sync | Always off on appsink (avoids GOP hitch) |
| HW vs SW stutter | Prefer SW default; use `gap_ms` in `stutter-stats.log` to compare |

---

## Key source index

| Path | Role |
|------|------|
| `src/stream.rs` | `StreamManager`, `SlotState`, `VideoFrame`, pipeline, appsink, reconnect |
| `src/gst_link.rs` | Explicit depay/parse/decode, D3D11 postproc, audio skip |
| `src/gst_env.rs` | Bundled plugins, HW decoder ranks |
| `src/app/mod.rs` | Sync, tiers, texture upload, update loop, stutter log path |
| `src/app/ui.rs` | Grid paint, placeholders, debug overlay, stutter-stats writer |
| `src/config.rs` | TOML → `CameraConfig` |
| `src/nvr.rs` | ISAPI discovery, RTSP URL build/rewrite |
| `src/views.rs`, `src/layout.rs` | Multi-view grid model |
| `src/ptz.rs` | Parallel HTTP control (not decode) |
| `src/main.rs` | eframe entry, config load |
