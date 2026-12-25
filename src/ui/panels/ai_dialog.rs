use crate::ai::models::{models_dir, spawn_model_download, AiModelKind, ModelDownloadMsg};
use crossbeam_channel::{unbounded, Receiver, Sender};
use egui::{Color32, ProgressBar, RichText, Ui};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub enum AiDialogAction {
    RunAutoCaptions,
}

pub struct AiModelsDialog {
    pub open: bool,
    pub progress: HashMap<AiModelKind, (f32, String)>,
    pub active_downloads: HashMap<AiModelKind, Arc<AtomicBool>>,
    pub tx: Sender<ModelDownloadMsg>,
    pub rx: Receiver<ModelDownloadMsg>,
}

impl Default for AiModelsDialog {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            open: false,
            progress: HashMap::new(),
            active_downloads: HashMap::new(),
            tx,
            rx,
        }
    }
}

impl AiModelsDialog {
    pub fn show(&mut self, ctx: &egui::Context) -> Vec<AiDialogAction> {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                ModelDownloadMsg::Progress { kind, pct, status } => {
                    self.progress.insert(kind, (pct, status));
                }
                ModelDownloadMsg::Finished { kind, ok, message } => {
                    self.active_downloads.remove(&kind);
                    let pct = if ok { 1.0 } else { 0.0 };
                    self.progress.insert(kind, (pct, message));
                }
            }
        }

        let mut actions = Vec::new();
        if !self.open {
            return actions;
        }

        let mut keep_open = self.open;
        egui::Window::new("AI Models & Smart Tools")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!(
                        "Models folder: {}",
                        models_dir().to_string_lossy()
                    ))
                    .small()
                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                );
                ui.add_space(6.0);

                for kind in [AiModelKind::WhisperBaseEn, AiModelKind::Rmbg14Onnx] {
                    self.show_model_row(ui, kind);
                    ui.add_space(6.0);
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Open Models Folder").clicked() {
                        let dir = models_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                    }
                    if ui.button("Generate Auto Captions Now").clicked() {
                        actions.push(AiDialogAction::RunAutoCaptions);
                        self.open = false;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.open = false;
                        }
                    });
                });
            });
        self.open = self.open && keep_open;
        actions
    }

    fn show_model_row(&mut self, ui: &mut Ui, kind: AiModelKind) {
        let installed = kind.is_installed();
        let is_downloading = self.active_downloads.contains_key(&kind);

        egui::Frame::none()
            .fill(Color32::from_rgb(0x22, 0x25, 0x2C))
            .rounding(6.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(kind.display_name()).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if installed {
                            ui.label(RichText::new("INSTALLED").color(Color32::from_rgb(0x4C, 0xAF, 0x50)).strong());
                        } else {
                            ui.label(RichText::new("MODEL UNAVAILABLE").color(Color32::from_rgb(0xF2, 0xA0, 0x3D)).strong());
                        }
                    });
                });
                ui.label(
                    RichText::new(format!("{} (~{} MB) — {}", kind.filename(), kind.approx_size_mb(), kind.download_url()))
                        .small()
                        .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                );
                if let Some((pct, msg)) = self.progress.get(&kind) {
                    ui.add(ProgressBar::new(*pct).text(msg));
                }
                ui.horizontal(|ui| {
                    if is_downloading {
                        if ui.button("Cancel Download").clicked() {
                            if let Some(flag) = self.active_downloads.get(&kind) {
                                flag.store(true, Ordering::Relaxed);
                            }
                        }
                    } else {
                        let lbl = if installed { "Re-download Model" } else { "Download from Hugging Face" };
                        if ui.button(lbl).clicked() {
                            let flag = Arc::new(AtomicBool::new(false));
                            self.active_downloads.insert(kind, Arc::clone(&flag));
                            self.progress.insert(kind, (0.02, "Starting download...".to_string()));
                            spawn_model_download(kind, self.tx.clone(), flag);
                        }
                    }
                });
            });
    }
}
