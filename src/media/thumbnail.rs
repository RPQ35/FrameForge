use crate::media::ffmpeg::FfmpegEngine;
use std::io::Read;
use std::path::Path;

pub fn generate_thumbnail(media_path: &Path, time_sec: f64, out_path: &Path) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    // Fast path for static images via image crate
    if let Some(ext) = media_path.extension().and_then(|e| e.to_str()).map(|s| s.to_lowercase()) {
        if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
            if let Ok(img) = image::open(media_path) {
                let thumb = img.thumbnail(320, 180);
                if thumb.save(out_path).is_ok() {
                    return Ok(());
                }
            }
        }
    }

    let mut cmd = FfmpegEngine::thumbnail_command(media_path, time_sec, out_path);
    let output = cmd.output().map_err(|e| format!("Failed to spawn ffmpeg: {}", e))?;

    if !output.status.success() {
        let err_str = String::from_utf8_lossy(&output.stderr);
        let first_line = err_str.lines().last().unwrap_or(&err_str);
        return Err(format!("ffmpeg thumbnail failed: {}", first_line));
    }

    Ok(())
}

pub fn generate_contact_sheet(media_path: &Path, duration_sec: f64, out_path: &Path) -> Result<(), String> {
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut cmd = FfmpegEngine::contact_sheet_command(media_path, duration_sec, out_path);
    let output = cmd.output().map_err(|e| format!("Failed to spawn ffmpeg contact sheet: {}", e))?;

    if !output.status.success() {
        let err_str = String::from_utf8_lossy(&output.stderr);
        let first_line = err_str.lines().last().unwrap_or(&err_str);
        return Err(format!("ffmpeg contact sheet failed: {}", first_line));
    }

    Ok(())
}

pub fn extract_waveform_peaks(
    media_path: &Path,
    out_json_path: &Path,
    bucket_count: usize,
) -> Result<Vec<[f32; 2]>, String> {
    if let Some(parent) = out_json_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut cmd = FfmpegEngine::waveform_pcm_command(media_path);
    let output = cmd.output().map_err(|e| format!("Failed to spawn ffmpeg waveform: {}", e))?;

    if !output.status.success() {
        let err_str = String::from_utf8_lossy(&output.stderr);
        let first_line = err_str.lines().last().unwrap_or(&err_str);
        return Err(format!("ffmpeg waveform failed: {}", first_line));
    }

    let bytes = output.stdout;
    let sample_count = bytes.len() / 4;
    if sample_count == 0 {
        return Ok(vec![[0.0, 0.0]; bucket_count.max(1)]);
    }

    let mut samples = Vec::with_capacity(sample_count);
    for chunk in bytes.as_chunks::<4>().0 {
        samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }

    let buckets = bucket_count.max(1);
    let mut peaks = Vec::with_capacity(buckets);
    let step = (samples.len() as f64 / buckets as f64).max(1.0);

    for b in 0..buckets {
        let start = ((b as f64) * step) as usize;
        let end = ((((b + 1) as f64) * step) as usize).min(samples.len());
        let mut min_v = 0.0f32;
        let mut max_v = 0.0f32;
        for &s in &samples[start..end.max(start)] {
            if s < min_v {
                min_v = s;
            }
            if s > max_v {
                max_v = s;
            }
        }
        peaks.push([min_v.clamp(-1.0, 1.0), max_v.clamp(-1.0, 1.0)]);
    }

    if let Ok(json) = serde_json::to_string(&peaks) {
        let _ = std::fs::write(out_json_path, json);
    }

    Ok(peaks)
}

pub fn load_cached_waveform_peaks(json_path: &Path) -> Option<Vec<[f32; 2]>> {
    let data = std::fs::read_to_string(json_path).ok()?;
    serde_json::from_str(&data).ok()
}

pub fn read_raw_audio_f32_stereo(media_path: &Path, start_sec: f64) -> Result<Vec<f32>, String> {
    let mut cmd = FfmpegEngine::audio_pcm_command(media_path, start_sec);
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to decode audio PCM: {}", e))?;

    let mut bytes = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        stdout
            .read_to_end(&mut bytes)
            .map_err(|e| format!("Failed reading audio PCM: {}", e))?;
    }
    let _ = child.wait();

    let mut samples = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.as_chunks::<4>().0 {
        samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(samples)
}
