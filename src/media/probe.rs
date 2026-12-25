use crate::media::ffmpeg::FfmpegEngine;
use crate::project::model::{MediaAsset, MediaKind};
use serde_json::Value;
use std::path::Path;

pub fn probe_file(path: &Path) -> Result<MediaAsset, String> {
    if !path.exists() {
        return Err(format!("File does not exist: {}", path.display()));
    }

    let mut cmd = FfmpegEngine::probe_command(path);
    let output = cmd.output().map_err(|e| format!("Failed to run ffprobe: {}", e))?;

    if !output.status.success() {
        let err_str = String::from_utf8_lossy(&output.stderr);
        let first_line = err_str.lines().next().unwrap_or(&err_str);
        return Err(format!("ffprobe error on {}: {}", path.display(), first_line));
    }

    let json_text = String::from_utf8_lossy(&output.stdout);
    let v: Value = serde_json::from_str(&json_text).map_err(|e| format!("ffprobe JSON parse error: {}", e))?;

    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut fps = 30.0f64;
    let mut has_audio = false;
    let mut codec = "unknown".to_string();
    let mut audio_codec = "unknown".to_string();
    let mut duration_sec = 0.0f64;
    let mut is_video = false;
    let mut is_audio = false;
    let mut sample_rate = 48000u32;
    let mut channels = 2u16;

    if let Some(format_obj) = v.get("format") {
        if let Some(d_str) = format_obj.get("duration").and_then(|d| d.as_str()) {
            if let Ok(d) = d_str.parse::<f64>() {
                duration_sec = d;
            }
        }
    }

    if let Some(streams) = v.get("streams").and_then(|s| s.as_array()) {
        for s in streams {
            let codec_type = s.get("codec_type").and_then(|t| t.as_str()).unwrap_or("");
            if codec_type == "video" {
                is_video = true;
                if let Some(w) = s.get("width").and_then(|w| w.as_u64()) {
                    width = w as u32;
                }
                if let Some(h) = s.get("height").and_then(|h| h.as_u64()) {
                    height = h as u32;
                }
                if let Some(c) = s.get("codec_name").and_then(|c| c.as_str()) {
                    codec = c.to_string();
                }
                if let Some(r_fps) = s.get("r_frame_rate").and_then(|r| r.as_str()) {
                    let parts: Vec<&str> = r_fps.split('/').collect();
                    if parts.len() == 2 {
                        if let (Ok(num), Ok(den)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                            if den > 0.0 {
                                fps = num / den;
                            }
                        }
                    }
                }
                if duration_sec <= 0.0 {
                    if let Some(d_str) = s.get("duration").and_then(|d| d.as_str()) {
                        if let Ok(d) = d_str.parse::<f64>() {
                            duration_sec = d;
                        }
                    }
                }
            } else if codec_type == "audio" {
                has_audio = true;
                is_audio = true;
                if let Some(c) = s.get("codec_name").and_then(|c| c.as_str()) {
                    audio_codec = c.to_string();
                }
                if let Some(sr_str) = s.get("sample_rate").and_then(|r| r.as_str()) {
                    if let Ok(sr) = sr_str.parse::<u32>() {
                        sample_rate = sr;
                    }
                }
                if let Some(ch) = s.get("channels").and_then(|c| c.as_u64()) {
                    channels = ch as u16;
                }
                if duration_sec <= 0.0 {
                    if let Some(d_str) = s.get("duration").and_then(|d| d.as_str()) {
                        if let Ok(d) = d_str.parse::<f64>() {
                            duration_sec = d;
                        }
                    }
                }
            }
        }
    }

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let kind = if ext == "gif" {
        if duration_sec <= 0.0 {
            duration_sec = 3.0;
        }
        MediaKind::GIF
    } else if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") {
        duration_sec = 5.0; // Default still image duration on timeline
        MediaKind::Image
    } else if is_video {
        if duration_sec <= 0.0 {
            duration_sec = 5.0;
        }
        MediaKind::Video
    } else if is_audio {
        codec = audio_codec;
        width = 0;
        height = 0;
        fps = 0.0;
        MediaKind::Audio
    } else {
        MediaKind::Video
    };

    let duration_us = (duration_sec * 1_000_000.0) as i64;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Media")
        .to_string();

    Ok(MediaAsset {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        path: path.to_path_buf(),
        kind,
        duration_us,
        width,
        height,
        fps,
        has_audio,
        codec,
        sample_rate,
        channels,
        thumbnail_path: None,
        contact_sheet_path: None,
        waveform_path: None,
        proxy_path: None,
    })
}
