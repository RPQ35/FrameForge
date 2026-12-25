use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub fn configure_subprocess(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub struct FfmpegEngine;

impl FfmpegEngine {
    pub fn supported_extensions() -> &'static [&'static str] {
        &[
            "mp4", "mov", "mkv", "avi", "webm", "gif", "jpg", "jpeg", "png", "webp", "wav", "mp3",
            "aac", "flac", "m4a",
        ]
    }

    pub fn is_supported_media_file(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| Self::supported_extensions().contains(&e.to_lowercase().as_str()))
            .unwrap_or(false)
    }
    pub fn ffmpeg_path() -> PathBuf {
        // 1. Check bundled dist/ffmpeg/ffmpeg.exe
        let bundled = PathBuf::from("dist/ffmpeg/ffmpeg.exe");
        if bundled.exists() {
            return bundled;
        }

        // 2. Check executable directory
        if let Ok(mut exe_dir) = std::env::current_exe() {
            exe_dir.pop();
            let next_to_exe = exe_dir.join("ffmpeg.exe");
            if next_to_exe.exists() {
                return next_to_exe;
            }
            let sub_dist = exe_dir.join("ffmpeg").join("ffmpeg.exe");
            if sub_dist.exists() {
                return sub_dist;
            }
        }

        // 3. Check WinGet Gyan.FFmpeg installation directory
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let winget_links = PathBuf::from(&local_app_data).join("Microsoft\\WinGet\\Links\\ffmpeg.exe");
            if winget_links.exists() {
                return winget_links;
            }

            let winget_pkg = PathBuf::from(&local_app_data)
                .join("Microsoft\\WinGet\\Packages\\Gyan.FFmpeg.Essentials_Microsoft.Winget.Source_8wekyb3d8bbwe\\ffmpeg-9.0.2-essentials_build\\bin\\ffmpeg.exe");
            if winget_pkg.exists() {
                return winget_pkg;
            }
        }

        // 4. Default to PATH
        PathBuf::from("ffmpeg.exe")
    }

    pub fn ffprobe_path() -> PathBuf {
        let bundled = PathBuf::from("dist/ffmpeg/ffprobe.exe");
        if bundled.exists() {
            return bundled;
        }

        if let Ok(mut exe_dir) = std::env::current_exe() {
            exe_dir.pop();
            let next_to_exe = exe_dir.join("ffprobe.exe");
            if next_to_exe.exists() {
                return next_to_exe;
            }
        }

        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let winget_links = PathBuf::from(&local_app_data).join("Microsoft\\WinGet\\Links\\ffprobe.exe");
            if winget_links.exists() {
                return winget_links;
            }

            let winget_pkg = PathBuf::from(&local_app_data)
                .join("Microsoft\\WinGet\\Packages\\Gyan.FFmpeg.Essentials_Microsoft.Winget.Source_8wekyb3d8bbwe\\ffmpeg-9.0.2-essentials_build\\bin\\ffprobe.exe");
            if winget_pkg.exists() {
                return winget_pkg;
            }
        }

        PathBuf::from("ffprobe.exe")
    }

    pub fn probe_command(file: &Path) -> Command {
        let mut cmd = Command::new(Self::ffprobe_path());
        configure_subprocess(&mut cmd);
        cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
            .arg(file);
        cmd
    }

    pub fn thumbnail_command(file: &Path, time_sec: f64, out_jpg: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y")
            .arg("-ss")
            .arg(format!("{:.3}", time_sec))
            .arg("-i")
            .arg(file)
            .args(["-frames:v", "1", "-vf", "scale=320:-2"])
            .arg(out_jpg);
        cmd
    }

    pub fn contact_sheet_command(file: &Path, duration_sec: f64, out_jpg: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        let safe_dur = duration_sec.max(0.5);
        // Sample 10 frames evenly across duration into a 5x2 grid of 160x90 tiles
        let target_fps = 10.0 / safe_dur;
        let vf = format!(
            "fps={:.6},scale=160:90:force_original_aspect_ratio=decrease,pad=160:90:(ow-iw)/2:(oh-ih)/2:color=#14161A,tile=5x2",
            target_fps
        );
        cmd.arg("-y")
            .arg("-i")
            .arg(file)
            .args(["-frames:v", "1", "-vf", &vf])
            .arg(out_jpg);
        cmd
    }

    pub fn proxy_command(file: &Path, out_mp4: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y")
            .arg("-i")
            .arg(file)
            .args(["-vf", "scale=-2:540", "-c:v", "libx264", "-preset", "veryfast", "-crf", "28", "-c:a", "aac", "-b:a", "128k"])
            .arg(out_mp4);
        cmd
    }

    pub fn frame_server_command(file: &Path, start_sec: f64, width: u32, height: u32) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        let scale_filter = format!("scale={}:{}:flags=lanczos,format=rgba", width, height);
        cmd.arg("-ss")
            .arg(format!("{:.3}", start_sec))
            .arg("-i")
            .arg(file)
            .arg("-an")
            .args(["-vf", &scale_filter, "-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
        cmd
    }

    pub fn audio_pcm_command(file: &Path, start_sec: f64) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-ss")
            .arg(format!("{:.3}", start_sec))
            .arg("-i")
            .arg(file)
            .args(["-vn", "-f", "f32le", "-ac", "2", "-ar", "48000", "-"]);
        cmd
    }

    pub fn waveform_pcm_command(file: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-i")
            .arg(file)
            .args(["-vn", "-f", "f32le", "-ac", "1", "-ar", "8000", "-"]);
        cmd
    }

    pub fn extract_audio_command(file: &Path, out_wav: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y")
            .arg("-i")
            .arg(file)
            .args(["-vn", "-acodec", "pcm_s16le", "-ar", "48000", "-ac", "2"])
            .arg(out_wav);
        cmd
    }

    pub fn reverse_clip_command(file: &Path, has_audio: bool, out_mp4: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y").arg("-i").arg(file).args(["-vf", "reverse"]);
        if has_audio {
            cmd.args(["-af", "areverse", "-c:a", "aac", "-b:a", "192k"]);
        } else {
            cmd.arg("-an");
        }
        cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p"])
            .arg(out_mp4);
        cmd
    }

    #[allow(clippy::too_many_arguments)]
    pub fn export_encode_command_full(
        width: u32,
        height: u32,
        fps: f64,
        audio_wav: &Path,
        out_file: &Path,
        codec: &str,
        quality_crf: u32,
        video_bitrate_kbps: Option<u32>,
        audio_codec: &str,
        audio_bitrate_kbps: u32,
    ) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y")
            .args(["-f", "rawvideo", "-pixel_format", "rgba"])
            .args(["-video_size", &format!("{}x{}", width, height)])
            .args(["-framerate", &format!("{:.3}", fps)])
            .args(["-i", "-"])
            .args(["-i"])
            .arg(audio_wav);

        let crf_str = quality_crf.to_string();
        match codec {
            "h264_nvenc" => {
                cmd.args(["-c:v", "h264_nvenc", "-preset", "p5", "-pix_fmt", "yuv420p"]);
                if let Some(kbps) = video_bitrate_kbps {
                    cmd.args(["-b:v", &format!("{}k", kbps)]);
                } else {
                    cmd.args(["-rc", "vbr", "-cq", &crf_str]);
                }
            }
            "hevc_nvenc" => {
                cmd.args(["-c:v", "hevc_nvenc", "-preset", "p5", "-pix_fmt", "yuv420p"]);
                if let Some(kbps) = video_bitrate_kbps {
                    cmd.args(["-b:v", &format!("{}k", kbps)]);
                } else {
                    cmd.args(["-rc", "vbr", "-cq", &crf_str]);
                }
            }
            "h264_amf" => {
                cmd.args(["-c:v", "h264_amf", "-quality", "quality", "-pix_fmt", "yuv420p"]);
                if let Some(kbps) = video_bitrate_kbps {
                    cmd.args(["-b:v", &format!("{}k", kbps)]);
                }
            }
            "h264_qsv" => {
                cmd.args(["-c:v", "h264_qsv", "-pix_fmt", "nv12"]);
                if let Some(kbps) = video_bitrate_kbps {
                    cmd.args(["-b:v", &format!("{}k", kbps)]);
                } else {
                    cmd.args(["-global_quality", &crf_str]);
                }
            }
            "libx265" => {
                cmd.args(["-c:v", "libx265", "-preset", "veryfast", "-pix_fmt", "yuv420p"]);
                if let Some(kbps) = video_bitrate_kbps {
                    cmd.args(["-b:v", &format!("{}k", kbps)]);
                } else {
                    cmd.args(["-crf", &crf_str]);
                }
            }
            "prores" => {
                cmd.args(["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le"]);
            }
            "vp9" => {
                cmd.args(["-c:v", "libvpx-vp9", "-pix_fmt", "yuv420p"]);
                if let Some(kbps) = video_bitrate_kbps {
                    cmd.args(["-b:v", &format!("{}k", kbps)]);
                } else {
                    cmd.args(["-crf", &crf_str, "-b:v", "0"]);
                }
            }
            _ => {
                cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p"]);
                if let Some(kbps) = video_bitrate_kbps {
                    cmd.args(["-b:v", &format!("{}k", kbps)]);
                } else {
                    cmd.args(["-crf", &crf_str]);
                }
            }
        }

        // BT.709 color tagging
        cmd.args(["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]);

        let ab_str = format!("{}k", audio_bitrate_kbps.clamp(64, 320));
        match audio_codec {
            "pcm" => {
                cmd.args(["-c:a", "pcm_s16le"]);
            }
            "mp3" => {
                cmd.args(["-c:a", "libmp3lame", "-b:a", &ab_str]);
            }
            _ => {
                cmd.args(["-c:a", "aac", "-b:a", &ab_str]);
            }
        }

        let is_mp4_or_mov = out_file
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("mp4") || e.eq_ignore_ascii_case("mov"))
            .unwrap_or(true);
        if is_mp4_or_mov {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.arg(out_file);
        cmd
    }

    pub fn audio_only_encode_command(
        audio_wav: &Path,
        out_file: &Path,
        is_mp3: bool,
        bitrate_kbps: u32,
    ) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y").arg("-i").arg(audio_wav);
        if is_mp3 {
            cmd.args([
                "-c:a",
                "libmp3lame",
                "-b:a",
                &format!("{}k", bitrate_kbps.clamp(64, 320)),
            ]);
        } else {
            cmd.args(["-c:a", "pcm_s16le"]);
        }
        cmd.arg(out_file);
        cmd
    }

    pub fn gif_pass1_command(width: u32, height: u32, fps: f64, palette_png: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y")
            .args(["-f", "rawvideo", "-pixel_format", "rgba"])
            .args(["-video_size", &format!("{}x{}", width, height)])
            .args(["-framerate", &format!("{:.3}", fps)])
            .args(["-i", "-", "-vf", "fps=15,scale=flags=lanczos,palettegen=max_colors=128"])
            .arg(palette_png);
        cmd
    }

    pub fn gif_pass2_command(width: u32, height: u32, fps: f64, palette_png: &Path, out_gif: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y")
            .args(["-f", "rawvideo", "-pixel_format", "rgba"])
            .args(["-video_size", &format!("{}x{}", width, height)])
            .args(["-framerate", &format!("{:.3}", fps)])
            .args(["-i", "-"])
            .args(["-i"])
            .arg(palette_png)
            .args(["-lavfi", "fps=15,scale=flags=lanczos [x]; [x][1:v] paletteuse=dither=bayer"])
            .arg(out_gif);
        cmd
    }

    pub fn extract_whisper_wav_command(input: &Path, out_wav: &Path) -> Command {
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        cmd.arg("-y")
            .arg("-i")
            .arg(input)
            .args(["-vn", "-acodec", "pcm_s16le", "-ar", "16000", "-ac", "1"])
            .arg(out_wav);
        cmd
    }

    pub fn detect_hardware_encoders() -> Vec<String> {
        let mut encoders = Vec::new();
        let mut cmd = Command::new(Self::ffmpeg_path());
        configure_subprocess(&mut cmd);
        let output = cmd.args(["-encoders"]).output();

        if let Ok(out) = output {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains("h264_nvenc") {
                encoders.push("h264_nvenc".to_string());
            }
            if text.contains("hevc_nvenc") {
                encoders.push("hevc_nvenc".to_string());
            }
            if text.contains("h264_amf") {
                encoders.push("h264_amf".to_string());
            }
            if text.contains("h264_qsv") {
                encoders.push("h264_qsv".to_string());
            }
        }
        encoders.push("libx264".to_string());
        encoders
    }
}
