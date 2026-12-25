use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn get_ffmpeg() -> PathBuf {
    if Path::new("dist/ffmpeg/ffmpeg.exe").exists() {
        PathBuf::from("dist/ffmpeg/ffmpeg.exe")
    } else {
        PathBuf::from("ffmpeg.exe")
    }
}

fn main() {
    println!("Generating FrameForge Test Media Assets...");
    fs::create_dir_all("assets/test").unwrap();
    let ffmpeg = get_ffmpeg();

    // 1. Sync Test Video: testsrc2 with timecode + 1000Hz sine audio (5 seconds, 1080p, 30fps)
    println!("Generating sync_test.mp4...");
    let _ = Command::new(&ffmpeg)
        .args([
            "-y",
            "-f", "lavfi",
            "-i", "testsrc2=size=1920x1080:rate=30",
            "-f", "lavfi",
            "-i", "sine=frequency=1000:sample_rate=48000",
            "-t", "5",
            "-c:v", "libx264",
            "-preset", "ultrafast",
            "-pix_fmt", "yuv420p",
            "-c:a", "aac",
            "-b:a", "192k",
            "assets/test/sync_test.mp4",
        ])
        .output();

    // 2. 4K UHD Test Clip (3840x2160, 3 seconds) for proxy generation testing
    println!("Generating 4k_clip.mp4...");
    let _ = Command::new(&ffmpeg)
        .args([
            "-y",
            "-f", "lavfi",
            "-i", "testsrc2=size=3840x2160:rate=30",
            "-t", "3",
            "-c:v", "libx264",
            "-preset", "ultrafast",
            "-pix_fmt", "yuv420p",
            "-an",
            "assets/test/4k_clip.mp4",
        ])
        .output();

    // 3. Green Screen Clip (green background with moving shape for chroma key)
    println!("Generating green_screen.mp4...");
    let _ = Command::new(&ffmpeg)
        .args([
            "-y",
            "-f", "lavfi",
            "-i", "color=c=0x00FF00:s=1280x720:d=4:r=30",
            "-f", "lavfi",
            "-i", "testsrc2=s=320x240:d=4:r=30",
            "-filter_complex", "[0:v][1:v]overlay=x='(W-w)*t/4':y='(H-h)/2'[out]",
            "-map", "[out]",
            "-c:v", "libx264",
            "-preset", "ultrafast",
            "-pix_fmt", "yuv420p",
            "assets/test/green_screen.mp4",
        ])
        .output();

    // 4. Speech WAV via Windows PowerShell SAPI System.Speech
    println!("Generating speech.wav via Windows SAPI...");
    let speech_path = Path::new("assets/test/speech.wav");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; \
         $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $synth.SetOutputToWaveFile('{}'); \
         $synth.Speak('Welcome to FrameForge native professional video editor for Windows.'); \
         $synth.Dispose();",
        speech_path.to_string_lossy().replace('\'', "''")
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output();

    // 5. Portrait PNG with distinct subject for matting/cutout
    println!("Generating portrait.png for AI cutout...");
    let size = 512u32;
    let mut img = image::RgbaImage::new(size, size);
    for y in 0..size {
        for x in 0..size {
            // Background: studio grey gradient
            let bg = (60.0 + (y as f32 / size as f32) * 50.0) as u8;
            img.put_pixel(x, y, image::Rgba([bg, bg, bg, 255]));

            // Head and shoulders portrait silhouette
            let cx = x as f32 - 256.0;
            let cy_head = y as f32 - 190.0;
            let head_dist = (cx * cx + cy_head * cy_head).sqrt();

            let cy_body = y as f32 - 400.0;
            let body_dist = ((cx * cx) / 1.8 + cy_body * cy_body).sqrt();

            if head_dist <= 80.0 {
                // Head
                img.put_pixel(x, y, image::Rgba([225, 175, 140, 255]));
            } else if body_dist <= 160.0 && y >= 250 {
                // Torso / shirt
                img.put_pixel(x, y, image::Rgba([35, 65, 110, 255]));
            }
        }
    }
    img.save("assets/test/portrait.png").unwrap();

    println!("All test assets generated successfully in assets/test/!");
}
