use crate::media::ffmpeg::FfmpegEngine;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct GifExporter;

impl GifExporter {
    pub fn export_gif_twopass(
        raw_frames: &[u8],
        width: u32,
        height: u32,
        fps: f64,
        out_gif_path: &Path,
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<(), String> {
        let palette_path = std::env::temp_dir().join(format!(
            "ff_palette_{}.png",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));

        let check_cancel = || -> bool {
            cancel_flag
                .map(|c| c.load(Ordering::Relaxed))
                .unwrap_or(false)
        };

        // Pass 1: palettegen
        let mut pass1 = FfmpegEngine::gif_pass1_command(width, height, fps, &palette_path);
        let mut child1 = pass1
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("GIF Pass 1 spawn failed: {}", e))?;
        if let Some(mut stdin) = child1.stdin.take() {
            for chunk in raw_frames.chunks((width * height * 4) as usize) {
                if check_cancel() {
                    drop(stdin);
                    let _ = child1.kill();
                    let _ = child1.wait();
                    let _ = std::fs::remove_file(&palette_path);
                    return Err("GIF export cancelled".to_string());
                }
                let _ = stdin.write_all(chunk);
            }
        }
        let out1 = child1
            .wait_with_output()
            .map_err(|e| format!("GIF Pass 1 wait failed: {}", e))?;
        if !out1.status.success() {
            let err = String::from_utf8_lossy(&out1.stderr);
            let _ = std::fs::remove_file(&palette_path);
            return Err(format!(
                "GIF palettegen pass failed: {}",
                err.lines().last().unwrap_or("")
            ));
        }

        if check_cancel() {
            let _ = std::fs::remove_file(&palette_path);
            return Err("GIF export cancelled".to_string());
        }

        // Pass 2: paletteuse
        let mut pass2 =
            FfmpegEngine::gif_pass2_command(width, height, fps, &palette_path, out_gif_path);
        let mut child2 = pass2
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("GIF Pass 2 spawn failed: {}", e))?;
        if let Some(mut stdin) = child2.stdin.take() {
            for chunk in raw_frames.chunks((width * height * 4) as usize) {
                if check_cancel() {
                    drop(stdin);
                    let _ = child2.kill();
                    let _ = child2.wait();
                    let _ = std::fs::remove_file(&palette_path);
                    let _ = std::fs::remove_file(out_gif_path);
                    return Err("GIF export cancelled".to_string());
                }
                let _ = stdin.write_all(chunk);
            }
        }
        let out2 = child2
            .wait_with_output()
            .map_err(|e| format!("GIF Pass 2 wait failed: {}", e))?;
        let _ = std::fs::remove_file(&palette_path);
        if !out2.status.success() {
            let _ = std::fs::remove_file(out_gif_path);
            let err = String::from_utf8_lossy(&out2.stderr);
            return Err(format!(
                "GIF paletteuse pass failed: {}",
                err.lines().last().unwrap_or("")
            ));
        }

        Ok(())
    }
}
