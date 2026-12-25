# FrameForge — Architectural and Technical Decisions

## 1. Executive Summary & Identity
- **Product Name**: FrameForge
- **Target Platform**: Windows 11 x64 (Native executable: `FrameForge.exe`)
- **Technology Choice**: 100% Native Rust 2021.
- **Brand & Visual Identity**: Distinct, bespoke pro-NLE dark identity:
  - Deep space charcoal background (`#14161A`)
  - Elevated panel canvas (`#1C1F26`)
  - Sleek panel borders (`#2A2E37`)
  - Warm amber primary accent (`#F2A03D`) and hover amber (`#FFB45C`)
  - Clean video track sapphire (`#3D5A80`), audio emerald (`#2F6F5E`), text violet (`#8A5CF5`), sticker ruby (`#C2554F`)
  - Custom geometric logo and custom-drawn vector icons.
  - Zero web technologies, zero Electron/Tauri/CEF.

## 2. UI & Immediate Mode Architecture (eframe + egui)
- **Framework**: `eframe` + `egui` + `egui_extras`.
- **Typography & Font Pipeline**:
  - `Manrope-Regular.ttf` for primary crisp UI labels, numbers, and inspectors.
  - `BebasNeue-Regular.ttf` for punchy header wordmark and timecode displays.
  - `NotoSans-Regular.ttf` for international text and caption preview fallback.
  - All fonts bundled in `assets/fonts/` and loaded dynamically via `egui::FontDefinitions`. No system font guessing.
- **Density & Spacing Scale**:
  - Standardized 12px base spacing grid.
  - 28px standard interactive buttons.
  - 20px collapsed track height, 56px expanded track height with live waveform and thumbnail strip.

## 3. GPU & CPU Compositing Pipeline
- **Compositor Trait**: Both GPU and CPU compositing implement the unified `Compositor` trait:
  ```rust
  pub trait Compositor: Send + Sync {
      fn composite(&mut self, request: &CompositeRequest) -> Result<FrameBuffer, RenderError>;
      fn name(&self) -> &'static str;
  }
  ```
- **GpuCompositor (wgpu + WGSL)**:
  - High-performance wgpu pipeline executing pixel-accurate WGSL shaders for blitting, blend modes, transitions, color grading, LUTs, chroma key, and video effects.
  - Preview presentation integrates via egui texture updates and PaintCallback.
- **CpuCompositor (Safe SIMD Fallback)**:
  - Pure safe Rust CPU fallback that handles full compositing, alpha blending, and software effects so that rendering never fails if GPU initialization is unavailable or disabled in settings.

## 4. Subprocess Media Engine (FFmpeg & FFprobe)
- **Subprocess Architecture**: Under no circumstances is FFmpeg linked as a C library. Subprocess pipes are strictly used for process isolation, stability, and crash resilience.
- **Command Abstraction**: All command invocations are centralized in `src/media/ffmpeg.rs` using strongly-typed builder patterns (`to_command()`).
- **Decoder Pool**: Pooled background decoder threads stream raw RGBA frames over stdout pipe (`-f rawvideo -pix_fmt rgba`) with frame caching and frame-accurate seek.
- **Discovery Strategy**: FrameForge automatically locates FFmpeg binaries via:
  1. Bundled `dist/ffmpeg/` (or directory of `FrameForge.exe`)
  2. WinGet package paths (`%LOCALAPPDATA%\Microsoft\WinGet\Packages\Gyan.FFmpeg...`)
  3. User and system `PATH`.

## 5. Audio Architecture (cpal + rubato)
- **Output Engine**: `cpal` low-latency stream.
- **Sample Representation**: Internal audio pipeline standardizes on `f32` @ 48,000 Hz stereo.
- **Resampling & Pitch**: High-quality sinc resampling via `rubato` for speed shifts with pitch preservation.
- **Metering**: True peak and RMS meters computed from decoded audio buffers.

## 6. Time Representation & Units
- **Master Timecode**: Represented in microseconds (`i64` / `u64`), avoiding floating-point rounding errors when slicing, trimming, or keyframing.
- **Frame Rate Conversion**: Microsecond timestamps seamlessly map to frames at any project frame rate (24, 29.97, 30, 60, 120 fps).
- **Transform Coordinates**: Normalized percentage (-100% .. +100% or 0% .. 100%) for resolution-independent scaling and keyframing across aspect ratio changes.

## 7. Undo/Redo & State Command Pattern
- **Command Stack**: Standardized Command Pattern with depth 200.
- **Persistence**: Project saved as `.ffproj` versioned JSON format.
- **Autosave & Crash Recovery**: Periodic snapshot every 60s in `%LOCALAPPDATA%\FrameForge\autosave.ffproj`. Crash recovery detected on startup.

## 8. Phase 1–11 Implementation Decisions
- **Chroma Key & Compressed Video YCbCr Distance**: Because H.264/YUV420p media introduces luma/chroma quantization around sharp borders, green/blue screen keying operates on weighted YCbCr chromaticity distance rather than naive RGB Euclidean distance, yielding crisp edges without blocking artifacts.
- **Typography & Multilingual Captions**: Replaced naive bitmap fonts with pure-Rust `ab_glyph` rasterization loading bundled `Manrope-Regular.ttf`, `BebasNeue-Regular.ttf`, and `NotoSans-Regular.ttf` plus up to 60 installed Windows `.ttf` fonts, supporting multi-block layout, gradient fills, outline strokes, shadows, rounded pills, all 9 text animations, and SRT/ASS roundtrip.
- **Sticker & Animated GIF Rendering**: Implemented an in-process SVG primitive & path rasterizer (`assets/stickers/` with 22 original vector stickers) alongside `image::codecs::gif::GifDecoder` multi-frame animation synchronized cleanly to timeline playhead microseconds.
- **Offline-First AI Architecture (`ort` / `whisper.cpp` Alternative)**: Rather than coupling build-time compilation to external C++ ONNX Runtime (`ort`) binary downloads that would break offline builds, FrameForge provides (a) a pure-Rust border-sampled foreground matting & decontamination engine with persistent manual brush refinement masks in `%LOCALAPPDATA%\FrameForge\cache\masks\`, and (b) an FFmpeg 16kHz mono extraction + `whisper-cli.exe` JSON parser paired cleanly with Windows SAPI / energy-envelope VAD speech segmentation fallback whenever `%LOCALAPPDATA%\FrameForge\models\ggml-base.en.bin` is unavailable, plus an async Hugging Face download manager UI (`AiModelsDialog`).
- **Motion Tracking & Stabilization**: Template matching (MAD) downscales source frames to 320×180 for fast tracking across consecutive frames and bakes normalized `Transform` keyframes attachable to any overlay/text/sticker clip. Video stabilization runs 2-pass `vidstabdetect`/`vidstabtransform` with Windows path-escaped filter strings and the documented soft-disable guard when an FFmpeg build omits `libvidstab`.
- **Streaming Export & Hardware Encoder Auto-Fallback**: `src/export/mod.rs` streams composited full-resolution RGBA frames directly over stdin pipe (with offline `AudioEngine::mix_timeline_audio_offline` WAV mixdown and BT.709 color tags) so arbitrarily long timelines never buffer in RAM. When `video_codec = "auto"` selects an enumerated hardware encoder (e.g. `h264_nvenc`) on systems without active GPU runtime drivers, it falls back seamlessly to `libx264`. GIF export runs two-pass `palettegen`/`paletteuse` (`GifExporter`). Cancel kills active FFmpeg subprocesses and deletes partial outputs.
- **Media Cache & Customizable Shortcuts**: `MediaCache` tracks disk usage under `%LOCALAPPDATA%\FrameForge\cache` with LRU eviction against configurable gigabyte caps (`settings.json`), displayed live in the timeline status bar. Keyboard shortcuts support per-action rebinding in Settings and live reflection in the `?`/`F1` overlay.
