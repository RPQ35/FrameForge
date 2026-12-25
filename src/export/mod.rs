pub mod gif;

pub use gif::GifExporter;

use crate::media::ffmpeg::FfmpegEngine;
use crate::playback::audio_out::AudioEngine;
use crate::playback::engine::render_timeline_frame_with_caches;
use crate::playback::frame_source::FrameDecoderPool;
use crate::project::model::Project;
use crate::record::voiceover::write_stereo_f32_to_wav_16bit;
use crate::render::{Compositor, CpuCompositor, CubeLut, GpuCompositor};
use crate::stickers::StickerCache;
use crate::text::FontCache;
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Mp4,
    Mov,
    Gif,
    Wav,
    Mp3,
}

impl ExportFormat {
    pub fn ext(&self) -> &'static str {
        match self {
            ExportFormat::Mp4 => "mp4",
            ExportFormat::Mov => "mov",
            ExportFormat::Gif => "gif",
            ExportFormat::Wav => "wav",
            ExportFormat::Mp3 => "mp3",
        }
    }

    pub fn is_audio_only(&self) -> bool {
        matches!(self, ExportFormat::Wav | ExportFormat::Mp3)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportRange {
    EntireProject,
    WorkArea,
}

#[derive(Clone, Debug)]
pub struct ExportSettings {
    pub format: ExportFormat,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video_codec: String,
    pub quality_crf: u32,
    pub video_bitrate_kbps: Option<u32>,
    pub audio_codec: String,
    pub audio_bitrate_kbps: u32,
    pub export_range: ExportRange,
    pub output_path: PathBuf,
    pub use_gpu_compositor: bool,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            format: ExportFormat::Mp4,
            width: 1920,
            height: 1080,
            fps: 30.0,
            video_codec: "auto".to_string(),
            quality_crf: 18,
            video_bitrate_kbps: None,
            audio_codec: "aac".to_string(),
            audio_bitrate_kbps: 320,
            export_range: ExportRange::EntireProject,
            output_path: PathBuf::from("FrameForge_Export.mp4"),
            use_gpu_compositor: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportError {
    pub message: String,
    pub stderr_line: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ExportProgress {
    pub frames_done: u64,
    pub total_frames: u64,
    pub progress: f32,
    pub elapsed_sec: f64,
    pub eta_sec: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchItemStatus {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct BatchExportItem {
    pub id: String,
    pub label: String,
    pub project: Project,
    pub settings: ExportSettings,
    pub in_us: Option<i64>,
    pub out_us: Option<i64>,
    pub status: BatchItemStatus,
    pub progress: f32,
    pub error: Option<String>,
}

pub fn project_end_us(project: &Project) -> i64 {
    project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .map(|c| c.timeline_start_us + c.duration_us)
        .max()
        .unwrap_or(5_000_000)
        .max(100_000)
}

pub fn resolve_export_range_us(
    project: &Project,
    range: ExportRange,
    in_us: Option<i64>,
    out_us: Option<i64>,
) -> (i64, i64) {
    let proj_end = project_end_us(project);
    match range {
        ExportRange::EntireProject => (0, proj_end),
        ExportRange::WorkArea => {
            let s = in_us.unwrap_or(0).clamp(0, proj_end);
            let e = out_us.unwrap_or(proj_end).clamp(s + 100_000, proj_end.max(s + 100_000));
            (s, e)
        }
    }
}

pub fn estimate_export_size_mb(duration_sec: f64, settings: &ExportSettings) -> f64 {
    let dur = duration_sec.max(0.1);
    let audio_kbps = settings.audio_bitrate_kbps as f64;
    if settings.format.is_audio_only() {
        let kbps = if settings.format == ExportFormat::Wav {
            1536.0
        } else {
            audio_kbps
        };
        return (kbps * dur) / 8192.0;
    }
    if settings.format == ExportFormat::Gif {
        let px_factor = ((settings.width * settings.height) as f64) / (640.0 * 360.0);
        return (dur * 1.2 * px_factor).max(0.2);
    }
    let video_kbps = if let Some(v) = settings.video_bitrate_kbps {
        v as f64
    } else {
        let res_factor = ((settings.width * settings.height) as f64) / (1920.0 * 1080.0);
        let q_factor = 2.0_f64.powf((23.0 - settings.quality_crf as f64) / 6.0);
        let fps_factor = (settings.fps / 30.0).clamp(0.4, 4.0);
        (8000.0 * res_factor * q_factor * fps_factor).clamp(500.0, 120_000.0)
    };
    ((video_kbps + audio_kbps) * dur) / 8192.0
}

pub fn resolve_export_codec(requested: &str, available_encoders: &[String]) -> String {
    if requested != "auto" && !requested.is_empty() {
        return requested.to_string();
    }
    for pref in ["h264_nvenc", "h264_amf", "h264_qsv"] {
        if available_encoders.iter().any(|e| e == pref) {
            return pref.to_string();
        }
    }
    "libx264".to_string()
}

pub fn run_export_blocking(
    project: &Project,
    settings: &ExportSettings,
    in_us: Option<i64>,
    out_us: Option<i64>,
    progress_tx: Option<&Sender<ExportProgress>>,
    cancel_flag: &AtomicBool,
) -> Result<PathBuf, ExportError> {
    if let Some(parent) = settings.output_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }

    let (start_us, end_us) =
        resolve_export_range_us(project, settings.export_range, in_us, out_us);
    let dur_sec = ((end_us - start_us).max(100_000) as f64) / 1_000_000.0;
    let fps = settings.fps.clamp(1.0, 120.0);
    let total_frames = ((dur_sec * fps).ceil() as u64).max(1);
    let w = (settings.width.max(2) / 2) * 2;
    let h = (settings.height.max(2) / 2) * 2;
    let t_start = Instant::now();

    if cancel_flag.load(Ordering::Relaxed) {
        return Err(ExportError {
            message: "Export cancelled".to_string(),
            stderr_line: None,
        });
    }

    // 1. Offline Audio Mixdown to temporary WAV
    let tmp_wav = std::env::temp_dir().join(format!(
        "ff_export_mix_{}.wav",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let mixed_f32 = AudioEngine::mix_timeline_audio_offline(project, start_us, end_us);
    if let Err(e) = write_stereo_f32_to_wav_16bit(&tmp_wav, &mixed_f32, 48000) {
        return Err(ExportError {
            message: format!("Audio mixdown failed: {}", e),
            stderr_line: None,
        });
    }

    if settings.format.is_audio_only() {
        let is_mp3 = settings.format == ExportFormat::Mp3;
        let mut cmd = FfmpegEngine::audio_only_encode_command(
            &tmp_wav,
            &settings.output_path,
            is_mp3,
            settings.audio_bitrate_kbps,
        );
        let out = cmd.output().map_err(|e| ExportError {
            message: format!("Failed spawning audio encoder: {}", e),
            stderr_line: None,
        });
        let _ = std::fs::remove_file(&tmp_wav);
        let out = out?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&settings.output_path);
            let err_s = String::from_utf8_lossy(&out.stderr);
            let last = err_s.lines().rfind(|l| !l.trim().is_empty()).map(|s| s.to_string());
            return Err(ExportError {
                message: "Audio export failed".to_string(),
                stderr_line: last,
            });
        }
        if let Some(tx) = progress_tx {
            let _ = tx.send(ExportProgress {
                frames_done: total_frames,
                total_frames,
                progress: 1.0,
                elapsed_sec: t_start.elapsed().as_secs_f64(),
                eta_sec: 0.0,
            });
        }
        return Ok(settings.output_path.clone());
    }

    let mut pool = FrameDecoderPool::default();
    let mut gpu_comp = if settings.use_gpu_compositor {
        Some(GpuCompositor::new())
    } else {
        None
    };
    let mut cpu_comp = CpuCompositor::new();
    let mut lut_cache: HashMap<String, CubeLut> = HashMap::new();
    let mut font_cache = FontCache::new();
    let mut sticker_cache = StickerCache::new();

    if settings.format == ExportFormat::Gif {
        let gif_fps = fps.min(15.0);
        let gif_frames = ((dur_sec * gif_fps).ceil() as u64).max(1);
        let mut raw_buf = Vec::with_capacity((w * h * 4) as usize * gif_frames as usize);
        for fi in 0..gif_frames {
            if cancel_flag.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&tmp_wav);
                return Err(ExportError {
                    message: "Export cancelled".to_string(),
                    stderr_line: None,
                });
            }
            let t_us = start_us + ((fi as f64 / gif_fps) * 1_000_000.0).round() as i64;
            let comp: &mut dyn Compositor = if let Some(ref mut g) = gpu_comp {
                g
            } else {
                &mut cpu_comp
            };
            let frame = render_timeline_frame_with_caches(
                project,
                t_us,
                w,
                h,
                false,
                true,
                &mut pool,
                comp,
                &mut lut_cache,
                &mut font_cache,
                &mut sticker_cache,
            )
            .map_err(|e| ExportError {
                message: e,
                stderr_line: None,
            })?;
            raw_buf.extend_from_slice(&frame.rgba_data);
            if let Some(tx) = progress_tx {
                let elapsed = t_start.elapsed().as_secs_f64();
                let frac = (fi + 1) as f32 / gif_frames as f32 * 0.8;
                let eta = if fi > 0 {
                    elapsed * ((gif_frames - fi - 1) as f64 / (fi + 1) as f64)
                } else {
                    0.0
                };
                let _ = tx.send(ExportProgress {
                    frames_done: fi + 1,
                    total_frames: gif_frames,
                    progress: frac,
                    elapsed_sec: elapsed,
                    eta_sec: eta,
                });
            }
        }
        let _ = std::fs::remove_file(&tmp_wav);
        GifExporter::export_gif_twopass(
            &raw_buf,
            w,
            h,
            gif_fps,
            &settings.output_path,
            Some(cancel_flag),
        )
        .map_err(|e| ExportError {
            message: e,
            stderr_line: None,
        })?;
        if let Some(tx) = progress_tx {
            let _ = tx.send(ExportProgress {
                frames_done: gif_frames,
                total_frames: gif_frames,
                progress: 1.0,
                elapsed_sec: t_start.elapsed().as_secs_f64(),
                eta_sec: 0.0,
            });
        }
        return Ok(settings.output_path.clone());
    }

    // 2. Video Export (MP4 / MOV) — streaming rawvideo pipe (zero full-timeline buffering)
    let avail_hw = FfmpegEngine::detect_hardware_encoders();
    let chosen_codec = resolve_export_codec(&settings.video_codec, &avail_hw);

    let res = run_video_pipe_encode(
        project,
        settings,
        start_us,
        total_frames,
        w,
        h,
        fps,
        &tmp_wav,
        &chosen_codec,
        &mut pool,
        &mut gpu_comp,
        &mut cpu_comp,
        &mut lut_cache,
        &mut font_cache,
        &mut sticker_cache,
        progress_tx,
        cancel_flag,
        t_start,
    );

    let final_res = match res {
        Ok(p) => Ok(p),
        Err(err)
            if settings.video_codec == "auto"
                && chosen_codec != "libx264"
                && !cancel_flag.load(Ordering::Relaxed) =>
        {
            log::warn!(
                "Hardware encoder {} failed ({}), falling back cleanly to libx264",
                chosen_codec,
                err.message
            );
            run_video_pipe_encode(
                project,
                settings,
                start_us,
                total_frames,
                w,
                h,
                fps,
                &tmp_wav,
                "libx264",
                &mut pool,
                &mut gpu_comp,
                &mut cpu_comp,
                &mut lut_cache,
                &mut font_cache,
                &mut sticker_cache,
                progress_tx,
                cancel_flag,
                t_start,
            )
        }
        Err(err) => Err(err),
    };
    let _ = std::fs::remove_file(&tmp_wav);
    final_res
}

#[allow(clippy::too_many_arguments)]
fn run_video_pipe_encode(
    project: &Project,
    settings: &ExportSettings,
    start_us: i64,
    total_frames: u64,
    w: u32,
    h: u32,
    fps: f64,
    tmp_wav: &Path,
    chosen_codec: &str,
    pool: &mut FrameDecoderPool,
    gpu_comp: &mut Option<GpuCompositor>,
    cpu_comp: &mut CpuCompositor,
    lut_cache: &mut HashMap<String, CubeLut>,
    font_cache: &mut FontCache,
    sticker_cache: &mut StickerCache,
    progress_tx: Option<&Sender<ExportProgress>>,
    cancel_flag: &AtomicBool,
    t_start: Instant,
) -> Result<PathBuf, ExportError> {
    let mut cmd = FfmpegEngine::export_encode_command_full(
        w,
        h,
        fps,
        tmp_wav,
        &settings.output_path,
        chosen_codec,
        settings.quality_crf,
        settings.video_bitrate_kbps,
        &settings.audio_codec,
        settings.audio_bitrate_kbps,
    );
    let mut child = cmd
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ExportError {
            message: format!("Failed to spawn ffmpeg exporter: {}", e),
            stderr_line: None,
        })?;

    let mut stdin = child.stdin.take();
    let stderr_handle = child.stderr.take().map(|mut err_pipe| {
        thread::spawn(move || {
            let mut s = String::new();
            let _ = err_pipe.read_to_string(&mut s);
            s
        })
    });

    for fi in 0..total_frames {
        if cancel_flag.load(Ordering::Relaxed) {
            drop(stdin.take());
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&settings.output_path);
            return Err(ExportError {
                message: "Export cancelled by user (partial files deleted)".to_string(),
                stderr_line: None,
            });
        }

        let t_us = start_us + ((fi as f64 / fps) * 1_000_000.0).round() as i64;
        let comp: &mut dyn Compositor = if let Some(ref mut g) = gpu_comp {
            g
        } else {
            cpu_comp
        };
        let frame = render_timeline_frame_with_caches(
            project,
            t_us,
            w,
            h,
            false,
            true,
            pool,
            comp,
            lut_cache,
            font_cache,
            sticker_cache,
        )
        .map_err(|e| {
            drop(stdin.take());
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&settings.output_path);
            ExportError {
                message: format!("Frame render failed at frame {}: {}", fi, e),
                stderr_line: None,
            }
        })?;

        if let Some(ref mut pipe) = stdin {
            if let Err(e) = pipe.write_all(&frame.rgba_data) {
                drop(stdin.take());
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_file(&settings.output_path);
                let stderr_text = stderr_handle
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                let last_line = stderr_text
                    .lines()
                    .rfind(|l| !l.trim().is_empty())
                    .map(|s| s.to_string());
                return Err(ExportError {
                    message: format!("FFmpeg pipe write failed at frame {}: {}", fi, e),
                    stderr_line: last_line,
                });
            }
        }

        if let Some(tx) = progress_tx {
            if fi % 2 == 0 || fi + 1 == total_frames {
                let done = fi + 1;
                let elapsed = t_start.elapsed().as_secs_f64();
                let eta = if done > 1 {
                    elapsed * ((total_frames - done) as f64 / done as f64)
                } else {
                    0.0
                };
                let _ = tx.send(ExportProgress {
                    frames_done: done,
                    total_frames,
                    progress: done as f32 / total_frames as f32,
                    elapsed_sec: elapsed,
                    eta_sec: eta,
                });
            }
        }
    }

    drop(stdin);
    let status = child.wait().map_err(|e| ExportError {
        message: format!("FFmpeg wait failed: {}", e),
        stderr_line: None,
    })?;
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success() {
        let _ = std::fs::remove_file(&settings.output_path);
        let last_line = stderr_text
            .lines()
            .rfind(|l| !l.trim().is_empty())
            .map(|s| s.to_string());
        return Err(ExportError {
            message: format!("FFmpeg exited with status {}", status),
            stderr_line: last_line,
        });
    }

    Ok(settings.output_path.clone())
}

#[allow(clippy::large_enum_variant)]
pub enum ExportWorkerCmd {
    StartSingle {
        project: Project,
        settings: ExportSettings,
        in_us: Option<i64>,
        out_us: Option<i64>,
        cancel_flag: Arc<AtomicBool>,
    },
    StartBatch {
        items: Vec<BatchExportItem>,
        cancel_flag: Arc<AtomicBool>,
    },
}

#[derive(Clone, Debug)]
pub enum ExportWorkerEvent {
    Progress(ExportProgress),
    SingleDone(Result<PathBuf, ExportError>),
    BatchItemUpdate {
        id: String,
        status: BatchItemStatus,
        progress: f32,
        error: Option<String>,
    },
    BatchAllDone {
        completed: usize,
        failed: usize,
    },
}

pub struct ExportWorker {
    pub tx: Sender<ExportWorkerCmd>,
    pub rx: Receiver<ExportWorkerEvent>,
}

impl Default for ExportWorker {
    fn default() -> Self {
        Self::spawn()
    }
}

impl ExportWorker {
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = unbounded::<ExportWorkerCmd>();
        let (evt_tx, evt_rx) = unbounded::<ExportWorkerEvent>();

        thread::Builder::new()
            .name("frameforge-export-worker".to_string())
            .spawn(move || {
                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        ExportWorkerCmd::StartSingle {
                            project,
                            settings,
                            in_us,
                            out_us,
                            cancel_flag,
                        } => {
                            let (ptx, prx) = unbounded::<ExportProgress>();
                            let fwd_evt = evt_tx.clone();
                            let fwd_handle = thread::spawn(move || {
                                while let Ok(p) = prx.recv() {
                                    let _ = fwd_evt.send(ExportWorkerEvent::Progress(p));
                                }
                            });
                            let res = run_export_blocking(
                                &project,
                                &settings,
                                in_us,
                                out_us,
                                Some(&ptx),
                                &cancel_flag,
                            );
                            drop(ptx);
                            let _ = fwd_handle.join();
                            let _ = evt_tx.send(ExportWorkerEvent::SingleDone(res));
                        }
                        ExportWorkerCmd::StartBatch { items, cancel_flag } => {
                            let mut completed = 0usize;
                            let mut failed = 0usize;
                            for item in items {
                                if cancel_flag.load(Ordering::Relaxed) {
                                    let _ = evt_tx.send(ExportWorkerEvent::BatchItemUpdate {
                                        id: item.id,
                                        status: BatchItemStatus::Cancelled,
                                        progress: 0.0,
                                        error: Some("Cancelled".to_string()),
                                    });
                                    continue;
                                }
                                let _ = evt_tx.send(ExportWorkerEvent::BatchItemUpdate {
                                    id: item.id.clone(),
                                    status: BatchItemStatus::Running,
                                    progress: 0.0,
                                    error: None,
                                });
                                let (ptx, prx) = unbounded::<ExportProgress>();
                                let fwd_evt = evt_tx.clone();
                                let item_id = item.id.clone();
                                let fwd_handle = thread::spawn(move || {
                                    while let Ok(p) = prx.recv() {
                                        let _ = fwd_evt.send(ExportWorkerEvent::BatchItemUpdate {
                                            id: item_id.clone(),
                                            status: BatchItemStatus::Running,
                                            progress: p.progress,
                                            error: None,
                                        });
                                        let _ = fwd_evt.send(ExportWorkerEvent::Progress(p));
                                    }
                                });
                                let res = run_export_blocking(
                                    &item.project,
                                    &item.settings,
                                    item.in_us,
                                    item.out_us,
                                    Some(&ptx),
                                    &cancel_flag,
                                );
                                drop(ptx);
                                let _ = fwd_handle.join();
                                match res {
                                    Ok(_) => {
                                        completed += 1;
                                        let _ = evt_tx.send(ExportWorkerEvent::BatchItemUpdate {
                                            id: item.id,
                                            status: BatchItemStatus::Done,
                                            progress: 1.0,
                                            error: None,
                                        });
                                    }
                                    Err(err) => {
                                        failed += 1;
                                        let st = if cancel_flag.load(Ordering::Relaxed) {
                                            BatchItemStatus::Cancelled
                                        } else {
                                            BatchItemStatus::Failed
                                        };
                                        let msg = if let Some(ref line) = err.stderr_line {
                                            format!("{} ({})", err.message, line)
                                        } else {
                                            err.message
                                        };
                                        let _ = evt_tx.send(ExportWorkerEvent::BatchItemUpdate {
                                            id: item.id,
                                            status: st,
                                            progress: 0.0,
                                            error: Some(msg),
                                        });
                                    }
                                }
                            }
                            let _ = evt_tx.send(ExportWorkerEvent::BatchAllDone { completed, failed });
                        }
                    }
                }
            })
            .expect("Failed spawning FrameForge export worker thread");

        Self {
            tx: cmd_tx,
            rx: evt_rx,
        }
    }
}
