use crate::media::ffmpeg::{configure_subprocess, FfmpegEngine};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

static VIDSTAB_AVAILABLE: OnceLock<bool> = OnceLock::new();

pub struct Stabilizer;

impl Stabilizer {
    pub fn is_vidstab_available() -> bool {
        *VIDSTAB_AVAILABLE.get_or_init(|| {
            let mut cmd = Command::new(FfmpegEngine::ffmpeg_path());
            configure_subprocess(&mut cmd);
            if let Ok(out) = cmd.args(["-filters"]).output() {
                let s = String::from_utf8_lossy(&out.stdout);
                return s.contains("vidstabdetect") && s.contains("vidstabtransform");
            }
            false
        })
    }

    pub fn stabilize_video(input: &Path, output: &Path, smoothness: u32) -> Result<(), String> {
        if !Self::is_vidstab_available() {
            return Err("Stabilization unavailable in this FFmpeg build".to_string());
        }
        if let Some(p) = output.parent() {
            let _ = std::fs::create_dir_all(p);
        }

        let trf_path = std::env::temp_dir().join(format!(
            "ff_stab_{}.trf",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let escaped_trf = trf_path
            .to_string_lossy()
            .replace('\\', "/")
            .replace(':', "\\:");

        // Pass 1: vidstabdetect
        let detect_vf = format!("vidstabdetect=shakiness=5:accuracy=15:result='{}'", escaped_trf);
        let mut pass1 = Command::new(FfmpegEngine::ffmpeg_path());
        configure_subprocess(&mut pass1);
        pass1
            .arg("-y")
            .arg("-i")
            .arg(input)
            .args(["-vf", &detect_vf, "-f", "null", "-"]);
        let res1 = pass1.output().map_err(|e| format!("Pass 1 failed: {}", e))?;
        if !res1.status.success() {
            let _ = std::fs::remove_file(&trf_path);
            let err = String::from_utf8_lossy(&res1.stderr);
            return Err(format!(
                "Pass 1 vidstabdetect failed: {}",
                err.lines().last().unwrap_or("")
            ));
        }

        // Pass 2: vidstabtransform
        let transform_vf = format!(
            "vidstabtransform=smoothing={}:input='{}'",
            smoothness.clamp(1, 60),
            escaped_trf
        );
        let mut pass2 = Command::new(FfmpegEngine::ffmpeg_path());
        configure_subprocess(&mut pass2);
        pass2
            .arg("-y")
            .arg("-i")
            .arg(input)
            .args([
                "-vf",
                &transform_vf,
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "copy",
            ])
            .arg(output);
        let res2 = pass2.output().map_err(|e| format!("Pass 2 failed: {}", e))?;
        let _ = std::fs::remove_file(&trf_path);
        if !res2.status.success() {
            let err = String::from_utf8_lossy(&res2.stderr);
            return Err(format!(
                "Pass 2 vidstabtransform failed: {}",
                err.lines().last().unwrap_or("")
            ));
        }

        Ok(())
    }
}
