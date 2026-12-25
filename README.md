# FrameForge — Native Windows 11 Pro Video Editor

A high-performance, offline-first, native Windows 11 desktop video editor built in safe, modern Rust (edition 2021). FrameForge delivers a full professional NLE feature surface with zero web wrappers, zero Electron/Tauri, unlimited 4K/60 exports, hardware acceleration, and an original dark pro-editing aesthetic.

---

## 1. Key Features
- **100% Native Desktop Architecture**: Safe, blazingly fast Rust 2021 + eframe/egui.
- **Hardware GPU Compositor**: wgpu + WGSL shaders with SIMD safe CPU compositor fallback.
- **Subprocess Media Engine**: FFmpeg 9.0.2 & FFprobe subprocess pipes for rock-solid stability and frame-accurate decoding/encoding.
- **Professional Timeline Editing**: Unlimited multi-track editing (Video, Audio, Text, Stickers, Adjustment layers), magnetic snapping, ripple editing, slip/slide tools, and markers.
- **Transform & Animation Engine**: Full keyframing for all properties (position, scale, rotation, opacity, volume, effect parameters) with smooth easing curves (Bézier, Ease-In/Out).
- **Speed Curve Editor**: Dynamic speed ramping with custom curve graphs and pitch-preserved audio resampling via `rubato`.
- **Audio Suite**: Stereo 48kHz internal engine with 3-band parametric EQ, spectral denoise, gain normalization, Schroeder reverb, and pitch shifting.
- **Color Grading & 3D LUTs**: Full primary grading (exposure, contrast, saturation, temperature, tint, vignette) + 20 built-in professional 3D `.cube` LUT looks.
- **Sticker & Title System**: 22+ original vector stickers + typography engine with per-block styling and text animations.
- **Offline AI Workflows**: Auto captions (Whisper) and person background matting with graceful on-demand model download UI.
- **Unlimited Export Engine**: MP4, MOV, GIF, WAV, MP3 with hardware autodetect (NVIDIA NVENC, AMD AMF, Intel QSV) and software fallback (libx264/libx265).

---

## 2. Prerequisites
1. **Windows 11 x64** (or Windows 10 x64)
2. **Rust Toolchain**: Rust 2021 (1.80+ or 1.100+) with MSVC toolchain (`x86_64-pc-windows-msvc`).
   Install via `rustup-init.exe`:
   ```powershell
   winget install Rustlang.Rustup
   ```
3. **Visual Studio C++ Build Tools**: MSVC compiler and linker (`cl.exe`, `link.exe`).
4. **FFmpeg**: Bundled automatically in `dist/ffmpeg/` or installed via winget:
   ```powershell
   winget install Gyan.FFmpeg.Essentials
   ```

---

## 3. Building & Running

### Development Run
To run the editor directly in debug mode:
```powershell
cargo run --bin FrameForge
```

### Production Release Build
To compile the optimized release binary:
```powershell
cargo build --release
```
The compiled binary will be placed at:
`target\release\FrameForge.exe`

### Full Distribution Package (`build.ps1`)
To assemble a self-contained distribution package with executable, bundled FFmpeg, assets, and documentation:
```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```
The packaged build will be created at `dist\FrameForge\`.

---

## 4. Architecture & Module Tree
```
src/
  main.rs            — Application entry, window creation, panic hook, crash logger
  app.rs             — AppState, command dispatch, undo/redo stack, keyboard shortcuts
  project/           — Project data model (.ffproj), serialization, autosave (every 60s)
  media/             — FFprobe metadata probe, thumbnail extraction, proxy server, cache
  playback/          — Playhead state, J-K-L shuttle, frame server, audio cpal output
  render/            — Compositor trait, GpuCompositor (wgpu), CpuCompositor, keyframes, LUTs
  effects/           — Effect registry, video shaders, audio filters, transitions
  timeline/          — Timeline panel, track headers, ruler, clip editing, snapping engine
  text/              — Text blocks, typography, subtitles (SRT/ASS), SAPI Text-to-Speech
  stickers/          — Bundled vector sticker library and animated GIF support
  ai/                — Whisper auto-captions, ONNX matting, motion tracker, video stabilizer
  export/            — Multi-format exporter (NVENC, AMF, QSV, libx264), 2-pass GIF engine
  record/            — Microphone voiceover capture with live audio level meter
  ui/                — Theme tokens, toast notifications, panel layouts, shortcut overlays
  util/              — Timecode formatting (HH:MM:SS:FF) and units
```

---

## 5. Keyboard Shortcuts
Press `?` or `F1` inside the application anytime to view the searchable shortcut overlay. Full reference is also available in [SHORTCUTS.md](SHORTCUTS.md).

| Key | Action |
| :--- | :--- |
| `Space` | Play / Pause timeline playback |
| `J` / `K` / `L` | Shuttle reverse / pause / forward |
| `Left` / `Right` | Step 1 frame backward / forward |
| `Shift + Left/Right` | Step 10 frames backward / forward |
| `S` | Split clip at playhead position |
| `Delete` | Ripple delete clip and close gap |
| `Alt + Delete` | Lift delete clip leaving empty gap |
| `M` | Add marker at playhead |
| `Ctrl + Z` / `Ctrl + Y` | Instant undo / redo (200 step depth) |
| `Ctrl + S` | Save project snapshot |
| `Ctrl + I` | Import media files |
| `Ctrl + E` | Export video master |
| `G` | Toggle safe area guides |
| `N` | Toggle magnetic snapping |

---

## 6. Offline AI Models
AI features store models in `%LOCALAPPDATA%\FrameForge\models`:
- **Auto-Captions**: `ggml-base.en.bin` (Whisper model)
- **Background Removal**: `rmbg-1.4.onnx` (Person segmentation model)

If a model is missing upon first use, FrameForge provides an automatic download dialog. If download fails or the machine is offline, the rest of the application remains fully functional.

---

## 7. Troubleshooting & Logs
- **Crash Logs**: Captured automatically with stack trace at `%LOCALAPPDATA%\FrameForge\crash.log`.
- **Media Cache**: Managed at `%LOCALAPPDATA%\FrameForge\cache` with automatic LRU eviction capped at 20GB (configurable in Preferences).
- **FFmpeg Discovery**: FrameForge checks `dist/ffmpeg/`, next to `FrameForge.exe`, WinGet packages, and system `PATH`.
