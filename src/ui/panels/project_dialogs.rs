use crate::media::FfmpegEngine;
use crate::project::model::{Project, TimelineSettings};
use egui::{Color32, RichText, Vec2};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectPreset {
    Fhd60,
    Fhd30,
    Uhd30,
    Uhd60,
    Vertical1080x1920,
    Square1080x1080,
    Custom,
}

pub struct NewProjectDialog {
    pub is_open: bool,
    pub name: String,
    pub preset: ProjectPreset,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub bg_color: [f32; 4],
}

impl Default for NewProjectDialog {
    fn default() -> Self {
        Self {
            is_open: false,
            name: "Untitled Project".to_string(),
            preset: ProjectPreset::Fhd30,
            width: 1920,
            height: 1080,
            fps: 30.0,
            bg_color: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl NewProjectDialog {
    pub fn apply_preset(&mut self, preset: ProjectPreset) {
        self.preset = preset;
        match preset {
            ProjectPreset::Fhd60 => {
                self.width = 1920;
                self.height = 1080;
                self.fps = 60.0;
            }
            ProjectPreset::Fhd30 => {
                self.width = 1920;
                self.height = 1080;
                self.fps = 30.0;
            }
            ProjectPreset::Uhd30 => {
                self.width = 3840;
                self.height = 2160;
                self.fps = 30.0;
            }
            ProjectPreset::Uhd60 => {
                self.width = 3840;
                self.height = 2160;
                self.fps = 60.0;
            }
            ProjectPreset::Vertical1080x1920 => {
                self.width = 1080;
                self.height = 1920;
                self.fps = 30.0;
            }
            ProjectPreset::Square1080x1080 => {
                self.width = 1080;
                self.height = 1080;
                self.fps = 30.0;
            }
            ProjectPreset::Custom => {}
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<Project> {
        if !self.is_open {
            return None;
        }

        let mut created_project = None;
        let mut open = self.is_open;
        egui::Window::new("New FrameForge Project")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size(Vec2::new(460.0, 340.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Project Name:");
                    ui.text_edit_singleline(&mut self.name);
                });

                ui.add_space(8.0);
                ui.label(RichText::new("Format Preset:").strong());
                ui.horizontal_wrapped(|ui| {
                    for (p, label) in [
                        (ProjectPreset::Fhd60, "1080p 60fps"),
                        (ProjectPreset::Fhd30, "1080p 30fps"),
                        (ProjectPreset::Uhd30, "4K 30fps"),
                        (ProjectPreset::Uhd60, "4K 60fps"),
                        (ProjectPreset::Vertical1080x1920, "Vertical 9:16"),
                        (ProjectPreset::Square1080x1080, "Square 1:1"),
                        (ProjectPreset::Custom, "Custom"),
                    ] {
                        if ui.selectable_label(self.preset == p, label).clicked() {
                            self.apply_preset(p);
                        }
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Width:");
                    if ui.add(egui::DragValue::new(&mut self.width).range(320..=7680)).changed() {
                        self.preset = ProjectPreset::Custom;
                    }
                    ui.label("Height:");
                    if ui.add(egui::DragValue::new(&mut self.height).range(240..=4320)).changed() {
                        self.preset = ProjectPreset::Custom;
                    }
                    ui.label("FPS:");
                    if ui.add(egui::DragValue::new(&mut self.fps).range(1.0..=120.0)).changed() {
                        self.preset = ProjectPreset::Custom;
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Canvas Background:");
                    let mut rgb = [self.bg_color[0], self.bg_color[1], self.bg_color[2]];
                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                        self.bg_color = [rgb[0], rgb[1], rgb[2], 1.0];
                    }
                });

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("Create Project").strong().color(Color32::from_rgb(0xF2, 0xA0, 0x3D)))
                        .clicked()
                    {
                        let proj = Project {
                            name: if self.name.trim().is_empty() {
                                "Untitled Project".to_string()
                            } else {
                                self.name.trim().to_string()
                            },
                            settings: TimelineSettings {
                                width: self.width,
                                height: self.height,
                                fps: self.fps,
                                background_color: self.bg_color,
                            },
                            ..Default::default()
                        };
                        created_project = Some(proj);
                        self.is_open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        self.is_open = false;
                    }
                });
            });

        self.is_open = self.is_open && open;
        created_project
    }
}

pub enum CrashRecoveryChoice {
    None,
    Recover,
    Discard,
}

#[derive(Default)]
pub struct CrashRecoveryDialog {
    pub is_open: bool,
}


impl CrashRecoveryDialog {
    pub fn show(&mut self, ctx: &egui::Context) -> CrashRecoveryChoice {
        if !self.is_open {
            return CrashRecoveryChoice::None;
        }
        let mut choice = CrashRecoveryChoice::None;
        egui::Window::new("Crash Recovery Available")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("FrameForge detected an unsaved autosave snapshot from an unexpected shutdown.");
                ui.label("Would you like to recover your previous session?");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(RichText::new("Recover Session").strong().color(Color32::from_rgb(0xF2, 0xA0, 0x3D)))
                        .clicked()
                    {
                        choice = CrashRecoveryChoice::Recover;
                        self.is_open = false;
                    }
                    if ui.button("Discard & Start Fresh").clicked() {
                        choice = CrashRecoveryChoice::Discard;
                        self.is_open = false;
                    }
                });
            });
        choice
    }
}

#[derive(Default)]
pub struct RelinkMediaDialog {
    pub is_open: bool,
    pub missing_asset_ids: Vec<String>,
}


impl RelinkMediaDialog {
    /// Returns list of (asset_id, new_path) selected by user.
    pub fn show(&mut self, ctx: &egui::Context, project: &Project) -> Vec<(String, PathBuf)> {
        if !self.is_open || self.missing_asset_ids.is_empty() {
            return Vec::new();
        }
        let mut relinked = Vec::new();
        let mut open = self.is_open;
        let ids = self.missing_asset_ids.clone();

        egui::Window::new("Missing Media Files — Relink")
            .open(&mut open)
            .collapsible(false)
            .default_size(Vec2::new(560.0, 320.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Some media files referenced by this project could not be found at their saved paths:")
                        .color(Color32::from_rgb(0xE8, 0xEA, 0xED)),
                );
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .id_source("relink_media_scroll")
                    .max_height(200.0)
                    .show(ui, |ui| {
                    for id in &ids {
                        if let Some(asset) = project.media.iter().find(|m| &m.id == id) {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(asset.display_name()).strong());
                                ui.monospace(asset.path.to_string_lossy());
                                if ui.button("Locate...").clicked() {
                                    if let Some(new_path) = rfd::FileDialog::new()
                                        .add_filter("Media Files", FfmpegEngine::supported_extensions())
                                        .pick_file()
                                    {
                                        relinked.push((asset.id.clone(), new_path));
                                    }
                                }
                            });
                        }
                    }
                });
                ui.add_space(8.0);
                if ui.button("Close").clicked() {
                    self.is_open = false;
                }
            });

        self.is_open = self.is_open && open;
        relinked
    }
}

#[derive(Default)]
pub struct ErrorDialog {
    pub is_open: bool,
    pub title: String,
    pub what_failed: String,
    pub stderr_line: Option<String>,
}

impl ErrorDialog {
    pub fn open_error(
        &mut self,
        title: impl Into<String>,
        what_failed: impl Into<String>,
        stderr_line: Option<String>,
    ) {
        self.title = title.into();
        self.what_failed = what_failed.into();
        self.stderr_line = stderr_line;
        self.is_open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.is_open {
            return;
        }
        let mut open = self.is_open;
        let heading = if self.title.is_empty() {
            "Operation Failed".to_string()
        } else {
            self.title.clone()
        };
        egui::Window::new(heading)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(500.0, 220.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(&self.what_failed)
                        .strong()
                        .color(Color32::from_rgb(0xE5, 0x48, 0x4D)),
                );
                if let Some(ref line) = self.stderr_line {
                    ui.add_space(6.0);
                    ui.label("FFmpeg / Subprocess stderr:");
                    egui::Frame::none()
                        .fill(Color32::from_rgb(0x0E, 0x10, 0x13))
                        .rounding(4.0)
                        .inner_margin(8.0)
                        .show(ui, |ui| {
                            ui.monospace(line);
                        });
                }
                ui.add_space(10.0);
                if ui.button("Dismiss").clicked() {
                    self.is_open = false;
                }
            });
        self.is_open = self.is_open && open;
    }
}
