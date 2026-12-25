use crate::export::{
    estimate_export_size_mb, resolve_export_range_us, BatchExportItem, BatchItemStatus,
    ExportError, ExportFormat, ExportRange, ExportSettings, ExportWorker, ExportWorkerCmd,
    ExportWorkerEvent,
};
use crate::media::ffmpeg::FfmpegEngine;
use crate::project::model::Project;
use egui::{Color32, RichText, Vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub enum ExportDialogOutcome {
    None,
    Completed(PathBuf),
    Failed(ExportError),
}

pub struct ExportDialog {
    pub is_open: bool,
    pub format: ExportFormat,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub codec: String,
    pub use_bitrate: bool,
    pub target_bitrate_mbps: f32,
    pub quality_crf: u32,
    pub audio_codec: String,
    pub audio_bitrate_kbps: u32,
    pub export_range: ExportRange,
    pub output_filename: String,
    pub output_folder: PathBuf,
    pub detected_encoders: Vec<String>,
    pub encoders_probed: bool,
    pub is_exporting: bool,
    pub export_progress: f32,
    pub frames_done: u64,
    pub total_frames: u64,
    pub elapsed_sec: f64,
    pub eta_sec: f64,
    pub last_completed_path: Option<PathBuf>,
    pub last_error: Option<ExportError>,
    pub batch_queue: Vec<BatchExportItem>,
    pub cancel_flag: Arc<AtomicBool>,
    pub worker: ExportWorker,
}

impl Default for ExportDialog {
    fn default() -> Self {
        let default_dir = std::env::var("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Videos"))
            .ok()
            .filter(|p| p.exists())
            .unwrap_or_else(|| PathBuf::from("."));

        Self {
            is_open: false,
            format: ExportFormat::Mp4,
            width: 1920,
            height: 1080,
            fps: 30,
            codec: "auto".to_string(),
            use_bitrate: false,
            target_bitrate_mbps: 12.0,
            quality_crf: 18,
            audio_codec: "aac".to_string(),
            audio_bitrate_kbps: 320,
            export_range: ExportRange::EntireProject,
            output_filename: "FrameForge_Export.mp4".to_string(),
            output_folder: default_dir,
            detected_encoders: Vec::new(),
            encoders_probed: false,
            is_exporting: false,
            export_progress: 0.0,
            frames_done: 0,
            total_frames: 150,
            elapsed_sec: 0.0,
            eta_sec: 0.0,
            last_completed_path: None,
            last_error: None,
            batch_queue: Vec::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            worker: ExportWorker::spawn(),
        }
    }
}

impl ExportDialog {
    pub fn build_settings(&self, use_gpu: bool) -> ExportSettings {
        let mut fname = self.output_filename.trim().to_string();
        if fname.is_empty() {
            fname = "FrameForge_Export".to_string();
        }
        let wanted_ext = self.format.ext();
        let mut out_path = self.output_folder.join(&fname);
        if out_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| !e.eq_ignore_ascii_case(wanted_ext))
            .unwrap_or(true)
        {
            out_path.set_extension(wanted_ext);
        }

        ExportSettings {
            format: self.format,
            width: self.width,
            height: self.height,
            fps: self.fps as f64,
            video_codec: self.codec.clone(),
            quality_crf: self.quality_crf,
            video_bitrate_kbps: if self.use_bitrate {
                Some((self.target_bitrate_mbps * 1000.0) as u32)
            } else {
                None
            },
            audio_codec: self.audio_codec.clone(),
            audio_bitrate_kbps: self.audio_bitrate_kbps,
            export_range: self.export_range,
            output_path: out_path,
            use_gpu_compositor: use_gpu,
        }
    }

    pub fn sync_from_project(&mut self, project: &Project) {
        self.width = project.settings.width.max(2);
        self.height = project.settings.height.max(2);
        self.fps = (project.settings.fps.round() as u32).clamp(1, 120);
        if !self.encoders_probed {
            self.encoders_probed = true;
            self.detected_encoders = FfmpegEngine::detect_hardware_encoders();
        }
    }

    pub fn poll_worker(&mut self) -> ExportDialogOutcome {
        let mut outcome = ExportDialogOutcome::None;
        while let Ok(evt) = self.worker.rx.try_recv() {
            match evt {
                ExportWorkerEvent::Progress(p) => {
                    self.frames_done = p.frames_done;
                    self.total_frames = p.total_frames;
                    self.export_progress = p.progress;
                    self.elapsed_sec = p.elapsed_sec;
                    self.eta_sec = p.eta_sec;
                }
                ExportWorkerEvent::SingleDone(res) => {
                    self.is_exporting = false;
                    match res {
                        Ok(path) => {
                            self.export_progress = 1.0;
                            self.last_completed_path = Some(path.clone());
                            self.last_error = None;
                            outcome = ExportDialogOutcome::Completed(path);
                        }
                        Err(err) => {
                            self.last_error = Some(err.clone());
                            outcome = ExportDialogOutcome::Failed(err);
                        }
                    }
                }
                ExportWorkerEvent::BatchItemUpdate {
                    id,
                    status,
                    progress,
                    error,
                } => {
                    if let Some(item) = self.batch_queue.iter_mut().find(|i| i.id == id) {
                        item.status = status;
                        item.progress = progress;
                        item.error = error;
                    }
                }
                ExportWorkerEvent::BatchAllDone { completed, failed } => {
                    self.is_exporting = false;
                    if failed == 0 && completed > 0 {
                        if let Some(last) = self.batch_queue.last() {
                            self.last_completed_path = Some(last.settings.output_path.clone());
                            outcome = ExportDialogOutcome::Completed(last.settings.output_path.clone());
                        }
                    } else if failed > 0 {
                        let err = ExportError {
                            message: format!("Batch finished: {} succeeded, {} failed", completed, failed),
                            stderr_line: None,
                        };
                        self.last_error = Some(err.clone());
                        outcome = ExportDialogOutcome::Failed(err);
                    }
                }
            }
        }
        outcome
    }

    pub fn show_with_project(
        &mut self,
        ctx: &egui::Context,
        project: &Project,
        in_us: Option<i64>,
        out_us: Option<i64>,
        use_gpu: bool,
    ) -> ExportDialogOutcome {
        let outcome = self.poll_worker();
        if self.is_exporting {
            ctx.request_repaint();
        }
        if !self.is_open {
            return outcome;
        }

        if !self.encoders_probed {
            self.encoders_probed = true;
            self.detected_encoders = FfmpegEngine::detect_hardware_encoders();
        }

        let mut open = self.is_open;
        egui::Window::new("Export Master — Unlimited 4K/120fps")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(620.0, 620.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_source("export_dialog_scroll")
                    .show(ui, |ui| {
                    ui.heading("Render Settings");
                    ui.separator();

                    ui.horizontal(|ui| {
                        ui.label("Format:");
                        for (fmt, lbl) in [
                            (ExportFormat::Mp4, "MP4"),
                            (ExportFormat::Mov, "MOV"),
                            (ExportFormat::Gif, "GIF"),
                            (ExportFormat::Wav, "WAV"),
                            (ExportFormat::Mp3, "MP3"),
                        ] {
                            if ui.selectable_value(&mut self.format, fmt, lbl).clicked() {
                                let p = PathBuf::from(&self.output_filename);
                                let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("FrameForge_Export");
                                self.output_filename = format!("{}.{}", stem, fmt.ext());
                            }
                        }
                    });

                    ui.add_space(6.0);
                    if !self.format.is_audio_only() {
                        ui.horizontal(|ui| {
                            ui.label("Resolution:");
                            egui::ComboBox::from_id_source("resolution_combo")
                                .selected_text(format!("{}x{}", self.width, self.height))
                                .show_ui(ui, |ui| {
                                    for (rw, rh, lbl) in [
                                        (1920, 1080, "1080p (1920x1080)"),
                                        (3840, 2160, "4K UHD (3840x2160)"),
                                        (1280, 720, "720p HD (1280x720)"),
                                        (1080, 1920, "Vertical 9:16 (1080x1920)"),
                                        (1080, 1080, "Square 1:1 (1080x1080)"),
                                    ] {
                                        if ui.selectable_label(self.width == rw && self.height == rh, lbl).clicked() {
                                            self.width = rw;
                                            self.height = rh;
                                        }
                                    }
                                });
                            ui.add(egui::DragValue::new(&mut self.width).prefix("W:").range(64..=7680));
                            ui.add(egui::DragValue::new(&mut self.height).prefix("H:").range(64..=4320));

                            ui.label("FPS:");
                            ui.add(egui::DragValue::new(&mut self.fps).range(1..=120));
                        });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("Video Codec:");
                            egui::ComboBox::from_id_source("codec_combo")
                                .selected_text(&self.codec)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.codec, "auto".to_string(), "Auto Hardware (Preferred)");
                                    for enc in &self.detected_encoders {
                                        ui.selectable_value(&mut self.codec, enc.clone(), enc);
                                    }
                                    ui.selectable_value(&mut self.codec, "libx265".to_string(), "H.265 (libx265 Software)");
                                    ui.selectable_value(&mut self.codec, "prores".to_string(), "Apple ProRes 422 (MOV)");
                                    ui.selectable_value(&mut self.codec, "vp9".to_string(), "Google VP9");
                                });
                            ui.label(
                                RichText::new(format!("HW: {}", self.detected_encoders.join(", ")))
                                    .small()
                                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                            );
                        });

                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.use_bitrate, "Use Target Bitrate (Mbps)");
                            if self.use_bitrate {
                                ui.add(egui::Slider::new(&mut self.target_bitrate_mbps, 1.0..=80.0).text("Mbps"));
                            } else {
                                ui.add(egui::Slider::new(&mut self.quality_crf, 0..=51).text("CRF (lower = higher quality)"));
                            }
                        });
                    }

                    ui.horizontal(|ui| {
                        ui.label("Audio Codec:");
                        egui::ComboBox::from_id_source("audio_codec_combo")
                            .selected_text(&self.audio_codec)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.audio_codec, "aac".to_string(), "AAC");
                                ui.selectable_value(&mut self.audio_codec, "mp3".to_string(), "MP3");
                                ui.selectable_value(&mut self.audio_codec, "pcm".to_string(), "Uncompressed PCM");
                            });
                        ui.label("Bitrate:");
                        egui::ComboBox::from_id_source("audio_kbps_combo")
                            .selected_text(format!("{} kbps", self.audio_bitrate_kbps))
                            .show_ui(ui, |ui| {
                                for br in [128, 192, 256, 320] {
                                    ui.selectable_value(&mut self.audio_bitrate_kbps, br, format!("{} kbps", br));
                                }
                            });
                    });

                    ui.horizontal(|ui| {
                        ui.label("Export Range:");
                        ui.selectable_value(&mut self.export_range, ExportRange::EntireProject, "Entire Project");
                        ui.selectable_value(&mut self.export_range, ExportRange::WorkArea, "Work Area (In/Out)");
                    });

                    ui.horizontal(|ui| {
                        ui.label("Folder:");
                        let folder_str = self.output_folder.to_string_lossy().to_string();
                        ui.label(RichText::new(folder_str).small());
                        if ui.small_button("Browse...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.output_folder = dir;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Filename:");
                        ui.text_edit_singleline(&mut self.output_filename);
                    });

                    let current_settings = self.build_settings(use_gpu);
                    let (rs, re) = resolve_export_range_us(project, self.export_range, in_us, out_us);
                    let dur_sec = (re - rs) as f64 / 1_000_000.0;
                    let est_mb = estimate_export_size_mb(dur_sec, &current_settings);
                    ui.label(
                        RichText::new(format!(
                            "Duration: {:.2}s | Estimated Size: {:.1} MB | BT.709 Color",
                            dur_sec, est_mb
                        ))
                        .small()
                        .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                    );

                    ui.separator();

                    if self.is_exporting {
                        ui.label(
                            RichText::new(format!(
                                "Exporting Frame {} / {}  |  Elapsed {:.1}s  |  ETA {:.1}s",
                                self.frames_done, self.total_frames, self.elapsed_sec, self.eta_sec
                            ))
                            .strong()
                            .color(Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                        );
                        ui.add(egui::ProgressBar::new(self.export_progress).show_percentage());
                        if ui.button("Cancel Export").clicked() {
                            self.cancel_flag.store(true, Ordering::Relaxed);
                        }
                    } else {
                        ui.horizontal(|ui| {
                            if ui
                                .button(
                                    RichText::new("Start Export")
                                        .strong()
                                        .size(14.0)
                                        .color(Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                                )
                                .clicked()
                            {
                                self.is_exporting = true;
                                self.export_progress = 0.0;
                                self.frames_done = 0;
                                self.last_error = None;
                                self.cancel_flag.store(false, Ordering::Relaxed);
                                let _ = self.worker.tx.send(ExportWorkerCmd::StartSingle {
                                    project: project.clone(),
                                    settings: current_settings.clone(),
                                    in_us,
                                    out_us,
                                    cancel_flag: Arc::clone(&self.cancel_flag),
                                });
                                self.is_open = false;
                            }
                            if ui.button("+ Add to Batch Queue").clicked() {
                                let idx = self.batch_queue.len() + 1;
                                let mut s = current_settings.clone();
                                if let Some(stem) = s.output_path.file_stem().and_then(|x| x.to_str()).map(|x| x.to_string()) {
                                    let ext = s.format.ext();
                                    s.output_path.set_file_name(format!("{}_batch{}.{}", stem, idx, ext));
                                }
                                self.batch_queue.push(BatchExportItem {
                                    id: uuid::Uuid::new_v4().to_string(),
                                    label: format!(
                                        "{} ({}x{} {})",
                                        s.output_path.file_name().and_then(|n| n.to_str()).unwrap_or("Export"),
                                        s.width,
                                        s.height,
                                        s.format.ext().to_uppercase()
                                    ),
                                    project: project.clone(),
                                    settings: s,
                                    in_us,
                                    out_us,
                                    status: BatchItemStatus::Pending,
                                    progress: 0.0,
                                    error: None,
                                });
                            }
                            if ui.button("Close").clicked() {
                                self.is_open = false;
                            }
                        });
                    }

                    if let Some(ref done_path) = self.last_completed_path {
                        if done_path.exists() {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Exported: {}", done_path.to_string_lossy()))
                                        .color(Color32::from_rgb(0x4C, 0xAF, 0x50)),
                                );
                                if ui.small_button("Open File").clicked() {
                                    let _ = std::process::Command::new("cmd")
                                        .args(["/C", "start", "", &done_path.to_string_lossy()])
                                        .spawn();
                                }
                                if ui.small_button("Open Folder").clicked() {
                                    let _ = std::process::Command::new("explorer.exe")
                                        .arg(format!("/select,{}", done_path.to_string_lossy()))
                                        .spawn();
                                }
                            });
                        }
                    }

                    if let Some(ref err) = self.last_error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(format!("Error: {}", err.message)).color(Color32::from_rgb(0xE5, 0x48, 0x4D)));
                        if let Some(ref stderr_line) = err.stderr_line {
                            ui.label(RichText::new(format!("ffmpeg stderr: {}", stderr_line)).small());
                        }
                    }

                    if !self.batch_queue.is_empty() {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Batch Export Queue ({})", self.batch_queue.len())).strong());
                            if !self.is_exporting && ui.small_button("Run Batch Queue").clicked() {
                                self.is_exporting = true;
                                self.cancel_flag.store(false, Ordering::Relaxed);
                                let _ = self.worker.tx.send(ExportWorkerCmd::StartBatch {
                                    items: self.batch_queue.clone(),
                                    cancel_flag: Arc::clone(&self.cancel_flag),
                                });
                            }
                            if !self.is_exporting && ui.small_button("Clear Completed").clicked() {
                                self.batch_queue.retain(|i| i.status != BatchItemStatus::Done);
                            }
                        });
                        let mut remove_idx = None;
                        for (idx, item) in self.batch_queue.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(&item.label);
                                ui.label(format!("{:?} ({:.0}%)", item.status, item.progress * 100.0));
                                if !self.is_exporting && ui.small_button("X").clicked() {
                                    remove_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(idx) = remove_idx {
                            self.batch_queue.remove(idx);
                        }
                    }
                });
            });

        self.is_open = self.is_open && open;
        outcome
    }
}
