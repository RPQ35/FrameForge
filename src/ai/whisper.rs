use crate::ai::models::{models_dir, AiModelKind};
use crate::media::ffmpeg::{configure_subprocess, FfmpegEngine};
use crate::project::model::{CaptionSegment, TextBlock};
use crate::text::captions::parse_whisper_json;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct WhisperEngine;

#[derive(Clone, Debug)]
pub struct TranscribeResult {
    pub segments: Vec<CaptionSegment>,
    pub used_whisper_model: bool,
    pub status_message: String,
}

impl WhisperEngine {
    pub fn default_model_path() -> PathBuf {
        AiModelKind::WhisperBaseEn.local_path()
    }

    pub fn is_model_available() -> bool {
        AiModelKind::WhisperBaseEn.is_installed()
    }

    pub fn find_whisper_cli() -> Option<PathBuf> {
        let names = ["whisper-cli.exe", "whisper.exe", "main.exe"];
        for n in names {
            let in_models = models_dir().join(n);
            if in_models.exists() {
                return Some(in_models);
            }
            if let Ok(mut exe_dir) = std::env::current_exe() {
                exe_dir.pop();
                let next = exe_dir.join(n);
                if next.exists() {
                    return Some(next);
                }
            }
        }
        for n in ["whisper-cli", "whisper"] {
            let mut probe = Command::new("where");
            configure_subprocess(&mut probe);
            if let Ok(out) = probe.arg(n).output() {
                if out.status.success() {
                    if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                        let p = PathBuf::from(line.trim());
                        if p.exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
        None
    }

    /// Runs Auto Captions on any audio/video media file.
    /// Extracts 16kHz mono PCM WAV via FFmpeg, runs local whisper.cpp when installed,
    /// and otherwise falls back cleanly to Windows SAPI / speech-activity segmentation
    /// while reporting clear model-unavailable status.
    pub fn transcribe_media_to_captions(
        media_path: &Path,
        work_dir: &Path,
    ) -> Result<TranscribeResult, String> {
        let _ = std::fs::create_dir_all(work_dir);
        let wav_16k = work_dir.join("whisper_16k.wav");
        let out = FfmpegEngine::extract_whisper_wav_command(media_path, &wav_16k)
            .output()
            .map_err(|e| format!("Failed extracting audio for captions: {}", e))?;
        if !out.status.success() || !wav_16k.exists() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!(
                "Audio extraction failed: {}",
                err.lines().last().unwrap_or("ffmpeg error")
            ));
        }

        // Path A: Full local whisper.cpp binary + ggml-base.en.bin model
        if Self::is_model_available() {
            if let Some(cli) = Self::find_whisper_cli() {
                let prefix = work_dir.join("whisper_out");
                let json_file = work_dir.join("whisper_out.json");
                let _ = std::fs::remove_file(&json_file);
                let mut cmd = Command::new(&cli);
                configure_subprocess(&mut cmd);
                cmd.arg("-m")
                    .arg(Self::default_model_path())
                    .arg("-f")
                    .arg(&wav_16k)
                    .args(["-oj", "-of"])
                    .arg(&prefix);
                if let Ok(res) = cmd.output() {
                    if res.status.success() && json_file.exists() {
                        if let Ok(json_str) = std::fs::read_to_string(&json_file) {
                            let segs = parse_whisper_json(&json_str)?;
                            if !segs.is_empty() {
                                return Ok(TranscribeResult {
                                    segments: segs,
                                    used_whisper_model: true,
                                    status_message: "Transcribed cleanly with local Whisper base.en".to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }

        // Path B: Windows SAPI SpeechRecognitionEngine or energy VAD segmentation fallback
        let sapi_text = try_windows_sapi_recognize_wav(&wav_16k);
        let segs = segment_16k_wav_vad(&wav_16k, sapi_text.as_deref())?;
        let status_message = if Self::is_model_available() {
            "whisper-cli.exe not found; generated speech-timed caption segments (model unavailable)".to_string()
        } else {
            "Whisper model unavailable — generated timed speech-activity caption blocks (download Whisper model in AI Settings for verbatim AI)".to_string()
        };
        Ok(TranscribeResult {
            segments: segs,
            used_whisper_model: false,
            status_message,
        })
    }
}

fn try_windows_sapi_recognize_wav(wav_path: &Path) -> Option<String> {
    let wav_esc = wav_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; \
         $rec = New-Object System.Speech.Recognition.SpeechRecognitionEngine; \
         $rec.InitialSilenceTimeout = [TimeSpan]::FromSeconds(2); \
         $rec.BabbleTimeout = [TimeSpan]::FromSeconds(2); \
         $rec.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar)); \
         $rec.SetInputToWaveFile('{}'); \
         $r = $rec.Recognize([TimeSpan]::FromSeconds(4)); \
         $rec.Dispose(); \
         if ($null -ne $r) {{ $r.Text }}",
        wav_esc
    );
    let mut cmd = Command::new("powershell");
    configure_subprocess(&mut cmd);
    let mut child = cmd
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let out = child.wait_with_output().ok()?;
                let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
                return if txt.is_empty() { None } else { Some(txt) };
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => return None,
        }
    }
}

pub fn segment_16k_wav_vad(
    wav_path: &Path,
    recognized_text: Option<&str>,
) -> Result<Vec<CaptionSegment>, String> {
    let bytes = std::fs::read(wav_path).map_err(|e| format!("Failed reading WAV: {}", e))?;
    if bytes.len() < 44 {
        return Err("Extracted WAV header too small".to_string());
    }
    // Locate "data" chunk cleanly
    let mut pos = 12usize;
    let mut data_slice = &bytes[44..];
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let sz = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        if id == b"data" {
            let end = (pos + 8 + sz).min(bytes.len());
            data_slice = &bytes[pos + 8..end];
            break;
        }
        pos = pos.saturating_add(8 + sz + (sz & 1));
    }

    let sample_rate = 16_000usize;
    let hop_samples = sample_rate / 20; // 50ms windows
    let samples: Vec<f32> = data_slice
        .as_chunks::<2>().0.iter()
        .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
        .collect();

    if samples.is_empty() {
        return Ok(Vec::new());
    }

    let mut energies = Vec::new();
    for chunk in samples.chunks(hop_samples) {
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len().max(1) as f32).sqrt();
        energies.push(rms);
    }

    let peak_rms = energies.iter().copied().fold(0.0f32, f32::max);
    let thresh = (peak_rms * 0.14).max(0.015);
    let hangover_windows = 5usize; // 250ms gap bridge

    let mut ranges_us: Vec<(i64, i64)> = Vec::new();
    let mut in_speech = false;
    let mut start_win = 0usize;
    let mut silence_cnt = 0usize;

    for (wi, &e) in energies.iter().enumerate() {
        if e >= thresh {
            if !in_speech {
                in_speech = true;
                start_win = wi;
            }
            silence_cnt = 0;
        } else if in_speech {
            silence_cnt += 1;
            if silence_cnt >= hangover_windows {
                let end_win = (wi + 1 - silence_cnt).max(start_win + 1);
                let s_us = (start_win as i64) * 50_000;
                let e_us = (end_win as i64) * 50_000;
                if e_us - s_us >= 250_000 {
                    ranges_us.push((s_us, e_us));
                }
                in_speech = false;
                silence_cnt = 0;
            }
        }
    }
    if in_speech {
        let s_us = (start_win as i64) * 50_000;
        let e_us = ((energies.len() as i64) * 50_000).max(s_us + 500_000);
        ranges_us.push((s_us, e_us));
    }

    if ranges_us.is_empty() {
        let total_us = ((samples.len() as f64 / sample_rate as f64) * 1_000_000.0) as i64;
        ranges_us.push((0, total_us.max(1_000_000)));
    }

    let words: Vec<&str> = recognized_text
        .unwrap_or("")
        .split_whitespace()
        .collect();

    let mut segments = Vec::with_capacity(ranges_us.len());
    let default_style = TextBlock {
        font_id: "NotoSans".to_string(),
        size: 44.0,
        background_color: Some([0.05, 0.06, 0.08, 0.78]),
        background_radius: 8.0,
        background_padding: 12.0,
        ..Default::default()
    };

    let n = ranges_us.len();
    let mut word_cursor = 0usize;
    for (idx, (s_us, e_us)) in ranges_us.into_iter().enumerate() {
        let line_text = if !words.is_empty() {
            let remaining_segs = (n - idx).max(1);
            let remaining_words = words.len().saturating_sub(word_cursor);
            let take = remaining_words.div_ceil(remaining_segs).max(if remaining_words > 0 { 1 } else { 0 });
            let slice = &words[word_cursor..(word_cursor + take).min(words.len())];
            word_cursor = (word_cursor + take).min(words.len());
            if slice.is_empty() {
                format!("Caption Segment {}", idx + 1)
            } else {
                slice.join(" ")
            }
        } else {
            format!("[Speech Segment {}]", idx + 1)
        };
        segments.push(CaptionSegment {
            start_us: s_us,
            end_us: e_us,
            text: line_text,
            style: default_style.clone(),
        });
    }

    Ok(segments)
}
