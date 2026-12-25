use crate::media::ffmpeg::configure_subprocess;
use crossbeam_channel::Sender;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AiModelKind {
    WhisperBaseEn,
    Rmbg14Onnx,
}

impl AiModelKind {
    pub fn display_name(&self) -> &'static str {
        match self {
            AiModelKind::WhisperBaseEn => "Whisper Base.en (Auto Captions)",
            AiModelKind::Rmbg14Onnx => "RMBG-1.4 ONNX (Auto Cutout)",
        }
    }

    pub fn filename(&self) -> &'static str {
        match self {
            AiModelKind::WhisperBaseEn => "ggml-base.en.bin",
            AiModelKind::Rmbg14Onnx => "rmbg-1.4.onnx",
        }
    }

    pub fn download_url(&self) -> &'static str {
        match self {
            AiModelKind::WhisperBaseEn => {
                "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin"
            }
            AiModelKind::Rmbg14Onnx => {
                "https://huggingface.co/briaai/RMBG-1.4/resolve/main/onnx/model.onnx"
            }
        }
    }

    pub fn approx_size_mb(&self) -> u32 {
        match self {
            AiModelKind::WhisperBaseEn => 142,
            AiModelKind::Rmbg14Onnx => 176,
        }
    }

    pub fn local_path(&self) -> PathBuf {
        models_dir().join(self.filename())
    }

    pub fn is_installed(&self) -> bool {
        let p = self.local_path();
        if let Ok(meta) = std::fs::metadata(&p) {
            meta.len() > 1024
        } else {
            false
        }
    }
}

pub fn models_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("FrameForge").join("models")
    } else {
        PathBuf::from("models")
    }
}

#[derive(Clone, Debug)]
pub enum ModelDownloadMsg {
    Progress { kind: AiModelKind, pct: f32, status: String },
    Finished { kind: AiModelKind, ok: bool, message: String },
}

pub fn spawn_model_download(
    kind: AiModelKind,
    tx: Sender<ModelDownloadMsg>,
    cancel_flag: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name(format!("frameforge-dl-{}", kind.filename()))
        .spawn(move || {
            let dir = models_dir();
            if let Err(e) = std::fs::create_dir_all(&dir) {
                let _ = tx.send(ModelDownloadMsg::Finished {
                    kind,
                    ok: false,
                    message: format!("Cannot create models directory: {}", e),
                });
                return;
            }
            let target = kind.local_path();
            let tmp = dir.join(format!("{}.downloading", kind.filename()));
            let _ = std::fs::remove_file(&tmp);

            let _ = tx.send(ModelDownloadMsg::Progress {
                kind,
                pct: 0.05,
                status: format!("Connecting to Hugging Face for {}...", kind.filename()),
            });

            if cancel_flag.load(Ordering::Relaxed) {
                let _ = tx.send(ModelDownloadMsg::Finished {
                    kind,
                    ok: false,
                    message: "Download cancelled".to_string(),
                });
                return;
            }

            let url_esc = kind.download_url().replace('\'', "''");
            let tmp_esc = tmp.to_string_lossy().replace('\'', "''");
            let script = format!(
                "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
                 $wc = New-Object System.Net.WebClient; \
                 $wc.Headers.Add('User-Agent', 'FrameForge/1.0'); \
                 $wc.DownloadFile('{}', '{}');",
                url_esc, tmp_esc
            );
            let mut cmd = Command::new("powershell");
            configure_subprocess(&mut cmd);
            let out = cmd
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .output();

            if cancel_flag.load(Ordering::Relaxed) {
                let _ = std::fs::remove_file(&tmp);
                let _ = tx.send(ModelDownloadMsg::Finished {
                    kind,
                    ok: false,
                    message: "Download cancelled".to_string(),
                });
                return;
            }

            match out {
                Ok(res) if res.status.success() && tmp.exists() => {
                    let _ = std::fs::remove_file(&target);
                    if let Err(e) = std::fs::rename(&tmp, &target) {
                        let _ = std::fs::remove_file(&tmp);
                        let _ = tx.send(ModelDownloadMsg::Finished {
                            kind,
                            ok: false,
                            message: format!("Failed saving model: {}", e),
                        });
                    } else {
                        let _ = tx.send(ModelDownloadMsg::Progress {
                            kind,
                            pct: 1.0,
                            status: "Installed".to_string(),
                        });
                        let _ = tx.send(ModelDownloadMsg::Finished {
                            kind,
                            ok: true,
                            message: format!("Downloaded {} cleanly", kind.filename()),
                        });
                    }
                }
                Ok(res) => {
                    let _ = std::fs::remove_file(&tmp);
                    let err = String::from_utf8_lossy(&res.stderr);
                    let last = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("Network or TLS error");
                    let _ = tx.send(ModelDownloadMsg::Finished {
                        kind,
                        ok: false,
                        message: format!("Model unavailable (download failed: {})", last.trim()),
                    });
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    let _ = tx.send(ModelDownloadMsg::Finished {
                        kind,
                        ok: false,
                        message: format!("Model unavailable (spawn error: {})", e),
                    });
                }
            }
        })
        .ok();
}
