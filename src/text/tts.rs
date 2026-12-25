use crate::media::ffmpeg::configure_subprocess;
use std::path::Path;
use std::process::Command;

pub fn list_sapi_voices() -> Vec<String> {
    let script = "Add-Type -AssemblyName System.Speech; \
                  $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
                  $s.GetInstalledVoices() | ForEach-Object { $_.VoiceInfo.Name }; \
                  $s.Dispose();";
    let mut cmd = Command::new("powershell");
    configure_subprocess(&mut cmd);
    if let Ok(out) = cmd
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
    {
        if out.status.success() {
            let voices: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if !voices.is_empty() {
                return voices;
            }
        }
    }
    vec!["Default System Voice".to_string()]
}

pub fn generate_tts_speech(text: &str, out_wav_path: &Path, rate: i32) -> Result<(), String> {
    generate_tts_speech_with_voice(text, out_wav_path, None, rate)
}

pub fn generate_tts_speech_with_voice(
    text: &str,
    out_wav_path: &Path,
    voice: Option<&str>,
    rate: i32,
) -> Result<(), String> {
    if let Some(parent) = out_wav_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let escaped_text = text.replace('"', "\\\"").replace('\'', "''");
    let escaped_path = out_wav_path.to_string_lossy().replace('\'', "''");
    let voice_stmt = match voice {
        Some(v) if !v.is_empty() && v != "Default System Voice" => {
            format!("$synth.SelectVoice('{}'); ", v.replace('\'', "''"))
        }
        _ => String::new(),
    };

    let script = format!(
        "Add-Type -AssemblyName System.Speech; \
         $synth = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         {}\
         $synth.Rate = {}; \
         $synth.SetOutputToWaveFile('{}'); \
         $synth.Speak('{}'); \
         $synth.Dispose();",
        voice_stmt,
        rate.clamp(-10, 10),
        escaped_path,
        escaped_text
    );

    let mut cmd = Command::new("powershell");
    configure_subprocess(&mut cmd);
    let output = cmd
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| format!("Failed to spawn powershell for TTS: {}", e))?;

    if !output.status.success() {
        let err_str = String::from_utf8_lossy(&output.stderr);
        return Err(format!("TTS synthesis error: {}", err_str));
    }

    Ok(())
}
