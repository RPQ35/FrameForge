use crate::media::ffmpeg::FfmpegEngine;
use crate::media::probe::probe_file;
use crate::media::proxy::generate_proxy;
use crate::media::thumbnail::{
    extract_waveform_peaks, generate_contact_sheet, generate_thumbnail, read_raw_audio_f32_stereo,
};
use crate::project::model::{MediaAsset, MediaKind};
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::path::PathBuf;
use std::thread;

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum BgJob {
    ImportMedia {
        path: PathBuf,
        cache_dir: PathBuf,
        auto_proxy: bool,
    },
    ReplaceMedia {
        asset_id: String,
        new_path: PathBuf,
        cache_dir: PathBuf,
        auto_proxy: bool,
    },
    GenerateProxy {
        asset_id: String,
        path: PathBuf,
        cache_dir: PathBuf,
    },
    DecodeAudioPcm {
        asset_id: String,
        path: PathBuf,
    },
    ExtractAudio {
        src_clip_id: String,
        src_path: PathBuf,
        out_wav: PathBuf,
        timeline_start_us: i64,
    },
    ReverseClip {
        src_clip_id: String,
        src_path: PathBuf,
        has_audio: bool,
        out_mp4: PathBuf,
    },
    GenerateTts {
        text: String,
        voice: String,
        rate: i32,
        out_wav: PathBuf,
        timeline_start_us: i64,
    },
    AutoCaptions {
        media_path: PathBuf,
        timeline_offset_us: i64,
        work_dir: PathBuf,
    },
    MotionTrack {
        src_clip_id: String,
        asset: MediaAsset,
        start_us: i64,
        end_us: i64,
        norm_roi: [f32; 4],
    },
    StabilizeClip {
        src_clip_id: String,
        src_path: PathBuf,
        out_mp4: PathBuf,
        smoothness: u32,
    },
}

#[derive(Debug, Clone)]
pub enum BgEvent {
    MediaImported(Result<MediaAsset, String>),
    ExtractedAudioReady {
        src_clip_id: String,
        timeline_start_us: i64,
        asset: MediaAsset,
    },
    TtsAudioReady {
        timeline_start_us: i64,
        asset: MediaAsset,
    },
    AutoCaptionsReady {
        segments: Vec<crate::project::model::CaptionSegment>,
        status_message: String,
    },
    MotionTrackReady {
        src_clip_id: String,
        points: Vec<crate::ai::TrackedPoint>,
    },
    StabilizedMediaReady {
        src_clip_id: String,
        asset: MediaAsset,
    },
    ReversedMediaReady {
        src_clip_id: String,
        asset: MediaAsset,
    },
    MediaReplaced {
        asset_id: String,
        result: Result<MediaAsset, String>,
    },
    ThumbnailReady {
        asset_id: String,
        thumb_path: PathBuf,
        contact_sheet_path: Option<PathBuf>,
    },
    WaveformReady {
        asset_id: String,
        waveform_path: PathBuf,
        peaks: Vec<[f32; 2]>,
    },
    AudioPcmReady {
        asset_id: String,
        samples: Vec<f32>,
    },
    ProxyReady {
        asset_id: String,
        proxy_path: PathBuf,
    },
    TaskProgress {
        label: String,
        progress: f32,
    },
    ToastInfo(String),
    ToastSuccess(String),
    ToastError(String),
}

pub struct BackgroundWorker {
    pub tx: Sender<BgJob>,
    pub rx: Receiver<BgEvent>,
}

impl BackgroundWorker {
    pub fn spawn() -> Self {
        let (job_tx, job_rx) = unbounded::<BgJob>();
        let (evt_tx, evt_rx) = unbounded::<BgEvent>();

        thread::Builder::new()
            .name("frameforge-bg-worker".to_string())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    match job {
                        BgJob::ImportMedia {
                            path,
                            cache_dir,
                            auto_proxy,
                        } => {
                            let _ = evt_tx.send(BgEvent::TaskProgress {
                                label: format!(
                                    "Probing {}",
                                    path.file_name().and_then(|n| n.to_str()).unwrap_or("media")
                                ),
                                progress: 0.2,
                            });
                            match probe_file(&path) {
                                Ok(asset) => {
                                    let id = asset.id.clone();
                                    let kind = asset.kind;
                                    let dur_sec = (asset.duration_us as f64) / 1_000_000.0;
                                    let has_audio = asset.has_audio;
                                    let width = asset.width;
                                    let height = asset.height;

                                    let _ = evt_tx.send(BgEvent::MediaImported(Ok(asset)));

                                    // Thumbnails & contact sheets
                                    if matches!(kind, MediaKind::Video | MediaKind::Image | MediaKind::GIF) {
                                        let thumb_path = cache_dir.join("thumbs").join(format!("{}.jpg", id));
                                        let seek_sec = if kind == MediaKind::Video && dur_sec > 1.0 {
                                            (dur_sec * 0.15).min(5.0)
                                        } else {
                                            0.0
                                        };
                                        if let Ok(()) = generate_thumbnail(&path, seek_sec, &thumb_path) {
                                            let sheet_path = if kind == MediaKind::Video && dur_sec >= 0.5 {
                                                let p = cache_dir.join("sheets").join(format!("{}_sheet.jpg", id));
                                                if generate_contact_sheet(&path, dur_sec, &p).is_ok() {
                                                    Some(p)
                                                } else {
                                                    None
                                                }
                                            } else {
                                                None
                                            };
                                            let _ = evt_tx.send(BgEvent::ThumbnailReady {
                                                asset_id: id.clone(),
                                                thumb_path,
                                                contact_sheet_path: sheet_path,
                                            });
                                        }
                                    }

                                    // Waveform peaks + playback PCM
                                    if has_audio || kind == MediaKind::Audio {
                                        let wave_path = cache_dir.join("waveforms").join(format!("{}.json", id));
                                        if let Ok(peaks) = extract_waveform_peaks(&path, &wave_path, 256) {
                                            let _ = evt_tx.send(BgEvent::WaveformReady {
                                                asset_id: id.clone(),
                                                waveform_path: wave_path,
                                                peaks,
                                            });
                                        }
                                        if let Ok(samples) = read_raw_audio_f32_stereo(&path, 0.0) {
                                            let _ = evt_tx.send(BgEvent::AudioPcmReady {
                                                asset_id: id.clone(),
                                                samples,
                                            });
                                        }
                                    }

                                    // Auto-proxy for >1080p video
                                    if auto_proxy && kind == MediaKind::Video && (width > 1920 || height > 1080) {
                                        let _ = evt_tx.send(BgEvent::ToastInfo(format!(
                                            "Generating 540p proxy for {}x{} source...",
                                            width, height
                                        )));
                                        let proxy_path = cache_dir.join("proxies").join(format!("{}_540p.mp4", id));
                                        match generate_proxy(&path, &proxy_path) {
                                            Ok(()) => {
                                                let _ = evt_tx.send(BgEvent::ProxyReady {
                                                    asset_id: id,
                                                    proxy_path,
                                                });
                                                let _ = evt_tx.send(BgEvent::ToastSuccess("540p proxy ready".to_string()));
                                            }
                                            Err(e) => {
                                                let _ = evt_tx.send(BgEvent::ToastError(format!("Proxy error: {}", e)));
                                            }
                                        }
                                    }
                                    let _ = evt_tx.send(BgEvent::TaskProgress {
                                        label: String::new(),
                                        progress: 1.0,
                                    });
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::MediaImported(Err(e.clone())));
                                    let _ = evt_tx.send(BgEvent::ToastError(e));
                                }
                            }
                        }
                        BgJob::ReplaceMedia {
                            asset_id,
                            new_path,
                            cache_dir,
                            auto_proxy,
                        } => match probe_file(&new_path) {
                            Ok(mut new_asset) => {
                                new_asset.id = asset_id.clone();
                                let kind = new_asset.kind;
                                let dur_sec = (new_asset.duration_us as f64) / 1_000_000.0;
                                let has_audio = new_asset.has_audio;
                                let width = new_asset.width;
                                let height = new_asset.height;

                                let _ = evt_tx.send(BgEvent::MediaReplaced {
                                    asset_id: asset_id.clone(),
                                    result: Ok(new_asset),
                                });

                                if matches!(kind, MediaKind::Video | MediaKind::Image | MediaKind::GIF) {
                                    let thumb_path = cache_dir.join("thumbs").join(format!("{}.jpg", asset_id));
                                    let seek_sec = if kind == MediaKind::Video && dur_sec > 1.0 {
                                        (dur_sec * 0.15).min(5.0)
                                    } else {
                                        0.0
                                    };
                                    if generate_thumbnail(&new_path, seek_sec, &thumb_path).is_ok() {
                                        let sheet_path = if kind == MediaKind::Video && dur_sec >= 0.5 {
                                            let p = cache_dir.join("sheets").join(format!("{}_sheet.jpg", asset_id));
                                            if generate_contact_sheet(&new_path, dur_sec, &p).is_ok() {
                                                Some(p)
                                            } else {
                                                None
                                            }
                                        } else {
                                            None
                                        };
                                        let _ = evt_tx.send(BgEvent::ThumbnailReady {
                                            asset_id: asset_id.clone(),
                                            thumb_path,
                                            contact_sheet_path: sheet_path,
                                        });
                                    }
                                }

                                if has_audio || kind == MediaKind::Audio {
                                    let wave_path = cache_dir.join("waveforms").join(format!("{}.json", asset_id));
                                    if let Ok(peaks) = extract_waveform_peaks(&new_path, &wave_path, 256) {
                                        let _ = evt_tx.send(BgEvent::WaveformReady {
                                            asset_id: asset_id.clone(),
                                            waveform_path: wave_path,
                                            peaks,
                                        });
                                    }
                                    if let Ok(samples) = read_raw_audio_f32_stereo(&new_path, 0.0) {
                                        let _ = evt_tx.send(BgEvent::AudioPcmReady {
                                            asset_id: asset_id.clone(),
                                            samples,
                                        });
                                    }
                                }

                                if auto_proxy && kind == MediaKind::Video && (width > 1920 || height > 1080) {
                                    let proxy_path = cache_dir.join("proxies").join(format!("{}_540p.mp4", asset_id));
                                    if generate_proxy(&new_path, &proxy_path).is_ok() {
                                        let _ = evt_tx.send(BgEvent::ProxyReady {
                                            asset_id,
                                            proxy_path,
                                        });
                                    }
                                }
                            }
                            Err(e) => {
                                let _ = evt_tx.send(BgEvent::MediaReplaced {
                                    asset_id,
                                    result: Err(e.clone()),
                                });
                                let _ = evt_tx.send(BgEvent::ToastError(e));
                            }
                        },
                        BgJob::GenerateProxy {
                            asset_id,
                            path,
                            cache_dir,
                        } => {
                            let proxy_path = cache_dir.join("proxies").join(format!("{}_540p.mp4", asset_id));
                            match generate_proxy(&path, &proxy_path) {
                                Ok(()) => {
                                    let _ = evt_tx.send(BgEvent::ProxyReady {
                                        asset_id,
                                        proxy_path,
                                    });
                                    let _ = evt_tx.send(BgEvent::ToastSuccess("Proxy generated".to_string()));
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Proxy error: {}", e)));
                                }
                            }
                        }
                        BgJob::DecodeAudioPcm { asset_id, path } => {
                            if let Ok(samples) = read_raw_audio_f32_stereo(&path, 0.0) {
                                let _ = evt_tx.send(BgEvent::AudioPcmReady { asset_id, samples });
                            }
                        }
                        BgJob::ExtractAudio {
                            src_clip_id,
                            src_path,
                            out_wav,
                            timeline_start_us,
                        } => {
                            if let Some(p) = out_wav.parent() {
                                let _ = std::fs::create_dir_all(p);
                            }
                            let mut cmd = FfmpegEngine::extract_audio_command(&src_path, &out_wav);
                            match cmd.output() {
                                Ok(out) if out.status.success() => {
                                    if let Ok(asset) = probe_file(&out_wav) {
                                        if let Ok(samples) = read_raw_audio_f32_stereo(&out_wav, 0.0) {
                                            let _ = evt_tx.send(BgEvent::AudioPcmReady {
                                                asset_id: asset.id.clone(),
                                                samples,
                                            });
                                        }
                                        let _ = evt_tx.send(BgEvent::ExtractedAudioReady {
                                            src_clip_id,
                                            timeline_start_us,
                                            asset,
                                        });
                                        let _ = evt_tx.send(BgEvent::ToastSuccess("Audio extracted to new track".to_string()));
                                    }
                                }
                                Ok(out) => {
                                    let err = String::from_utf8_lossy(&out.stderr);
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Extract audio failed: {}", err.lines().last().unwrap_or(""))));
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Extract audio spawn error: {}", e)));
                                }
                            }
                        }
                        BgJob::ReverseClip {
                            src_clip_id,
                            src_path,
                            has_audio,
                            out_mp4,
                        } => {
                            if let Some(p) = out_mp4.parent() {
                                let _ = std::fs::create_dir_all(p);
                            }
                            let mut cmd = FfmpegEngine::reverse_clip_command(&src_path, has_audio, &out_mp4);
                            match cmd.output() {
                                Ok(out) if out.status.success() => {
                                    if let Ok(asset) = probe_file(&out_mp4) {
                                        let _ = evt_tx.send(BgEvent::ReversedMediaReady {
                                            src_clip_id,
                                            asset,
                                        });
                                        let _ = evt_tx.send(BgEvent::ToastSuccess("Reversed clip media ready".to_string()));
                                    }
                                }
                                Ok(out) => {
                                    let err = String::from_utf8_lossy(&out.stderr);
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Reverse clip failed: {}", err.lines().last().unwrap_or(""))));
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Reverse clip spawn error: {}", e)));
                                }
                            }
                        }
                        BgJob::GenerateTts {
                            text,
                            voice,
                            rate,
                            out_wav,
                            timeline_start_us,
                        } => {
                            let voice_opt = if voice.trim().is_empty() {
                                None
                            } else {
                                Some(voice.as_str())
                            };
                            match crate::text::tts::generate_tts_speech_with_voice(
                                &text,
                                &out_wav,
                                voice_opt,
                                rate,
                            ) {
                                Ok(()) => {
                                    if let Ok(asset) = probe_file(&out_wav) {
                                        if let Ok(samples) = read_raw_audio_f32_stereo(&out_wav, 0.0) {
                                            let _ = evt_tx.send(BgEvent::AudioPcmReady {
                                                asset_id: asset.id.clone(),
                                                samples,
                                            });
                                        }
                                        let _ = evt_tx.send(BgEvent::TtsAudioReady {
                                            timeline_start_us,
                                            asset,
                                        });
                                        let _ = evt_tx.send(BgEvent::ToastSuccess("TTS speech generated".to_string()));
                                    } else {
                                        let _ = evt_tx.send(BgEvent::ToastError("TTS probe failed".to_string()));
                                    }
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("TTS failed: {}", e)));
                                }
                            }
                        }
                        BgJob::AutoCaptions {
                            media_path,
                            timeline_offset_us,
                            work_dir,
                        } => {
                            let _ = evt_tx.send(BgEvent::TaskProgress {
                                label: "Generating auto captions...".to_string(),
                                progress: 0.25,
                            });
                            match crate::ai::WhisperEngine::transcribe_media_to_captions(&media_path, &work_dir) {
                                Ok(mut res) => {
                                    for seg in &mut res.segments {
                                        seg.start_us += timeline_offset_us;
                                        seg.end_us += timeline_offset_us;
                                    }
                                    let prefix = if res.used_whisper_model {
                                        "[Whisper] "
                                    } else {
                                        "[Speech VAD] "
                                    };
                                    let _ = evt_tx.send(BgEvent::AutoCaptionsReady {
                                        segments: res.segments,
                                        status_message: format!("{}{}", prefix, res.status_message),
                                    });
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Auto captions failed: {}", e)));
                                }
                            }
                            let _ = evt_tx.send(BgEvent::TaskProgress {
                                label: String::new(),
                                progress: 1.0,
                            });
                        }
                        BgJob::MotionTrack {
                            src_clip_id,
                            asset,
                            start_us,
                            end_us,
                            norm_roi,
                        } => {
                            let _ = evt_tx.send(BgEvent::TaskProgress {
                                label: "Running MAD motion tracker...".to_string(),
                                progress: 0.3,
                            });
                            match crate::ai::MotionTracker::track_clip_region(
                                &asset,
                                start_us,
                                end_us,
                                100_000,
                                norm_roi,
                                28,
                            ) {
                                Ok(points) => {
                                    let cnt = points.len();
                                    let _ = evt_tx.send(BgEvent::MotionTrackReady { src_clip_id, points });
                                    let _ = evt_tx.send(BgEvent::ToastSuccess(format!(
                                        "Motion track complete ({} keyframes)",
                                        cnt
                                    )));
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Motion track failed: {}", e)));
                                }
                            }
                            let _ = evt_tx.send(BgEvent::TaskProgress {
                                label: String::new(),
                                progress: 1.0,
                            });
                        }
                        BgJob::StabilizeClip {
                            src_clip_id,
                            src_path,
                            out_mp4,
                            smoothness,
                        } => {
                            let _ = evt_tx.send(BgEvent::TaskProgress {
                                label: "Stabilizing video (2-pass vidstab)...".to_string(),
                                progress: 0.3,
                            });
                            match crate::ai::Stabilizer::stabilize_video(&src_path, &out_mp4, smoothness) {
                                Ok(()) => {
                                    if let Ok(asset) = probe_file(&out_mp4) {
                                        let _ = evt_tx.send(BgEvent::StabilizedMediaReady {
                                            src_clip_id,
                                            asset,
                                        });
                                        let _ = evt_tx.send(BgEvent::ToastSuccess("Clip stabilized cleanly".to_string()));
                                    } else {
                                        let _ = evt_tx.send(BgEvent::ToastError("Stabilized clip probe failed".to_string()));
                                    }
                                }
                                Err(e) => {
                                    let _ = evt_tx.send(BgEvent::ToastError(format!("Stabilize failed: {}", e)));
                                }
                            }
                            let _ = evt_tx.send(BgEvent::TaskProgress {
                                label: String::new(),
                                progress: 1.0,
                            });
                        }
                    }
                }
            })
            .expect("Failed to spawn FrameForge background worker thread");

        Self {
            tx: job_tx,
            rx: evt_rx,
        }
    }
}
