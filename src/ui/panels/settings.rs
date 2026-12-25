use egui::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppSettings {
    pub cache_directory: PathBuf,
    pub max_cache_size_gb: u32,
    pub default_width: u32,
    pub default_height: u32,
    pub default_fps: f64,
    pub autosave_interval_sec: u32,
    pub auto_generate_proxies: bool,
    pub use_gpu_compositor: bool,
    pub language: String,
    #[serde(default)]
    pub recent_projects: Vec<PathBuf>,
    #[serde(default = "default_win_w")]
    pub window_width: f32,
    #[serde(default = "default_win_h")]
    pub window_height: f32,
    #[serde(default = "default_top_split_ratio")]
    pub top_split_ratio: f32,
    #[serde(default = "default_left_split_ratio")]
    pub left_split_ratio: f32,
    #[serde(default = "default_right_split_ratio")]
    pub right_split_ratio: f32,
    #[serde(default)]
    pub custom_shortcuts: HashMap<String, String>,
}

fn default_win_w() -> f32 {
    1440.0
}

fn default_win_h() -> f32 {
    900.0
}

fn default_top_split_ratio() -> f32 {
    0.60
}

fn default_left_split_ratio() -> f32 {
    0.22
}

fn default_right_split_ratio() -> f32 {
    0.30
}

impl Default for AppSettings {
    fn default() -> Self {
        let default_cache = dirs_or_local();
        Self {
            cache_directory: default_cache,
            max_cache_size_gb: 20,
            default_width: 1920,
            default_height: 1080,
            default_fps: 30.0,
            autosave_interval_sec: 60,
            auto_generate_proxies: true,
            use_gpu_compositor: true,
            language: "English".to_string(),
            recent_projects: Vec::new(),
            window_width: 1440.0,
            window_height: 900.0,
            top_split_ratio: default_top_split_ratio(),
            left_split_ratio: default_left_split_ratio(),
            right_split_ratio: default_right_split_ratio(),
            custom_shortcuts: HashMap::new(),
        }
    }
}

fn dirs_or_local() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local_app_data).join("FrameForge").join("cache")
    } else {
        PathBuf::from(".frameforge_cache")
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let path = Self::settings_file_path();
        if let Ok(data) = std::fs::read_to_string(&path) {
            if let Ok(settings) = serde_json::from_str(&data) {
                return settings;
            }
        }
        let s = Self::default();
        let _ = s.save();
        s
    }

    pub fn save(&self) -> Result<(), std::io::Error> {
        let path = Self::settings_file_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let data = serde_json::to_string_pretty(self)
            .map_err(std::io::Error::other)?;
        std::fs::write(path, data)
    }

    pub fn push_recent_project(&mut self, path: PathBuf) {
        self.recent_projects.retain(|p| p != &path);
        self.recent_projects.insert(0, path);
        if self.recent_projects.len() > 10 {
            self.recent_projects.truncate(10);
        }
        let _ = self.save();
    }

    fn settings_file_path() -> PathBuf {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            PathBuf::from(local_app_data).join("FrameForge").join("settings.json")
        } else {
            PathBuf::from("settings.json")
        }
    }
}

pub struct SettingsDialog {
    pub is_open: bool,
    pub settings: AppSettings,
}

impl Default for SettingsDialog {
    fn default() -> Self {
        Self {
            is_open: false,
            settings: AppSettings::load(),
        }
    }
}

impl SettingsDialog {
    /// Returns true if settings were saved.
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        if !self.is_open {
            return false;
        }

        let mut saved = false;
        let mut open = self.is_open;
        egui::Window::new("FrameForge Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(580.0, 580.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                let body_max_h = (ctx.screen_rect().height() - 240.0).clamp(200.0, 460.0);
                egui::ScrollArea::vertical()
                    .id_source("settings_main_scroll")
                    .max_height(body_max_h)
                    .show(ui, |ui| {
                        ui.heading("General Preferences");
                        ui.separator();

                        ui.horizontal(|ui| {
                            ui.label("Language:");
                            egui::ComboBox::from_id_source("lang_combo")
                                .selected_text(&self.settings.language)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.settings.language, "English".to_string(), "English");
                                });
                        });

                        ui.add_space(8.0);
                        ui.heading("Media & Cache");
                        ui.separator();

                        ui.horizontal(|ui| {
                            ui.label("Cache Path:");
                            ui.monospace(self.settings.cache_directory.to_string_lossy());
                            if ui.small_button("Browse...").clicked() {
                                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                    self.settings.cache_directory = dir;
                                }
                            }
                        });

                        ui.horizontal(|ui| {
                            ui.label("Max Cache Size (GB):");
                            ui.add(egui::DragValue::new(&mut self.settings.max_cache_size_gb).range(1..=100));
                        });

                        if ui.button("Clear Cache Directory").clicked()
                            && self.settings.cache_directory.exists() {
                                let _ = std::fs::remove_dir_all(&self.settings.cache_directory);
                                let _ = std::fs::create_dir_all(&self.settings.cache_directory);
                            }

                        ui.checkbox(&mut self.settings.auto_generate_proxies, "Auto-generate 540p proxies for >1080p media");

                        ui.add_space(8.0);
                        ui.heading("Performance & Compositor");
                        ui.separator();

                        ui.checkbox(&mut self.settings.use_gpu_compositor, "Enable Hardware GPU Compositor (wgpu)");
                        ui.label(
                            egui::RichText::new("If disabled or if GPU init fails, FrameForge automatically falls back to safe SIMD CpuCompositor.")
                                .italics()
                                .size(11.0),
                        );

                        ui.add_space(8.0);
                        ui.heading("Project Defaults & Autosave");
                        ui.separator();

                        ui.horizontal(|ui| {
                            ui.label("Default Resolution:");
                            ui.add(egui::DragValue::new(&mut self.settings.default_width).range(320..=7680));
                            ui.label("x");
                            ui.add(egui::DragValue::new(&mut self.settings.default_height).range(240..=4320));
                            ui.label("FPS:");
                            ui.add(egui::DragValue::new(&mut self.settings.default_fps).range(1.0..=120.0));
                        });

                        ui.horizontal(|ui| {
                            ui.label("Autosave Interval (sec):");
                            ui.add(egui::DragValue::new(&mut self.settings.autosave_interval_sec).range(10..=600));
                        });

                        ui.add_space(8.0);
                        ui.heading("Shortcut Customization (Saved to settings.json)");
                        ui.label(
                            egui::RichText::new("Single-key shortcuts are customizable below; standard system chords (Ctrl+N/O/S/I/E/Z/Y/C/V/D/A, Delete) remain active.")
                                .italics()
                                .size(11.0),
                        );
                        ui.separator();
                        let shortcut_defs: &[(&str, &str, &str)] = &[
                            ("play_pause", "Play / Pause", "Space"),
                            ("shuttle_rev", "Shuttle Reverse", "J"),
                            ("shuttle_stop", "Shuttle Stop", "K"),
                            ("shuttle_fwd", "Shuttle Forward", "L"),
                            ("in_point", "Set In Point", "I"),
                            ("out_point", "Set Out Point", "O"),
                            ("split", "Split at Playhead", "S"),
                            ("marker", "Add Marker", "M"),
                            ("trim_head", "Trim In to Playhead", "["),
                            ("trim_tail", "Trim Out to Playhead", "]"),
                            ("zoom_in", "Zoom Timeline In", "="),
                            ("zoom_out", "Zoom Timeline Out", "-"),
                            ("snap", "Toggle Snapping", "N"),
                            ("guides", "Toggle Safe Guides", "G"),
                            ("fullscreen", "Fullscreen Preview", "F"),
                            ("tool_select", "Select Tool", "V"),
                            ("tool_blade", "Blade Tool", "B"),
                            ("tool_slip", "Slip Tool", "Y"),
                            ("tool_slide", "Slide Tool", "U"),
                            ("tool_zoom", "Zoom Tool", "Z"),
                            ("help_overlay", "Shortcuts Cheat-Sheet", "F1"),
                        ];
                        egui::Grid::new("settings_shortcuts_grid")
                            .striped(true)
                            .num_columns(3)
                            .show(ui, |ui| {
                                ui.strong("Action");
                                ui.strong("Key Binding");
                                ui.strong("Default");
                                ui.end_row();
                                for (id, label, def_key) in shortcut_defs {
                                    ui.label(*label);
                                    let entry = self
                                        .settings
                                        .custom_shortcuts
                                        .entry((*id).to_string())
                                        .or_insert_with(|| (*def_key).to_string());
                                    ui.add(egui::TextEdit::singleline(entry).desired_width(80.0));
                                    ui.label(*def_key);
                                    ui.end_row();
                                }
                            });
                        ui.add_space(6.0);
                        if ui.small_button("Reset Shortcuts to Defaults").clicked() {
                            self.settings.custom_shortcuts.clear();
                        }
                    });

                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Save & Close").clicked() {
                        let _ = self.settings.save();
                        self.is_open = false;
                        saved = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.settings = AppSettings::load();
                        self.is_open = false;
                    }
                });
            });

        self.is_open = self.is_open && open;
        saved
    }
}
