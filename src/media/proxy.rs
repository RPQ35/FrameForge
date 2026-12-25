use crate::media::ffmpeg::FfmpegEngine;
use std::path::Path;

pub fn generate_proxy(media_path: &Path, out_proxy_path: &Path) -> Result<(), String> {
    if let Some(parent) = out_proxy_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut cmd = FfmpegEngine::proxy_command(media_path, out_proxy_path);
    let output = cmd.output().map_err(|e| format!("Failed to spawn ffmpeg: {}", e))?;

    if !output.status.success() {
        let err_str = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg proxy generation failed: {}", err_str));
    }

    Ok(())
}
