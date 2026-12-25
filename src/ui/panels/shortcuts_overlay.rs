use egui::{Color32, Vec2};
use std::collections::HashMap;

#[derive(Default)]
pub struct ShortcutsOverlay {
    pub is_open: bool,
    pub search_query: String,
}


impl ShortcutsOverlay {
    pub fn show(&mut self, ctx: &egui::Context, custom: &HashMap<String, String>) {
        if !self.is_open {
            return;
        }

        let key_for = |id: &str, def: &str| -> String {
            custom
                .get(id)
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| def.to_string())
        };

        let mut open = self.is_open;
        egui::Window::new("Keyboard Shortcuts & Gestures")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(Vec2::new(660.0, 580.0))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Search:");
                    ui.text_edit_singleline(&mut self.search_query);
                    if ui.button("Clear").clicked() {
                        self.search_query.clear();
                    }
                });

                ui.separator();

                let shortcuts: Vec<(&str, String, &str)> = vec![
                    ("Playback", key_for("play_pause", "Space"), "Play / Pause timeline playback"),
                    (
                        "Playback",
                        format!(
                            "{} / {} / {}",
                            key_for("shuttle_rev", "J"),
                            key_for("shuttle_stop", "K"),
                            key_for("shuttle_fwd", "L")
                        ),
                        "Shuttle reverse / stop / shuttle forward",
                    ),
                    ("Playback", "Left / Right".to_string(), "Step 1 frame backward / forward"),
                    ("Playback", "Shift + Left / Right".to_string(), "Step 10 frames backward / forward"),
                    ("Playback", "Home / End".to_string(), "Jump to timeline start / end"),
                    (
                        "Playback",
                        format!("{} / {}", key_for("in_point", "I"), key_for("out_point", "O")),
                        "Set work area in / out points",
                    ),
                    ("Playback", key_for("fullscreen", "F"), "Toggle full screen preview"),
                    ("Playback", key_for("guides", "G"), "Toggle safe-area guides"),
                    ("Tools", key_for("tool_select", "V"), "Selection tool"),
                    ("Tools", key_for("tool_blade", "B"), "Blade / split tool"),
                    ("Tools", key_for("tool_slip", "Y"), "Slip edit tool"),
                    ("Tools", key_for("tool_slide", "U"), "Slide edit tool"),
                    ("Tools", key_for("tool_zoom", "Z"), "Zoom edit tool (Click zoom in, Alt+Click out)"),
                    ("Tools", key_for("snap", "N"), "Toggle magnetic snapping"),
                    ("Tools", "Shift + Drag".to_string(), "Bypass snapping temporarily"),
                    ("Tools", "1 .. 8".to_string(), "Switch Browser tabs (Media..LUTs)"),
                    ("Tools", "9".to_string(), "Focus Inspector Color Grading tab"),
                    ("Editing", key_for("split", "S"), "Split clip at playhead"),
                    ("Editing", "Delete".to_string(), "Ripple delete (close gap)"),
                    ("Editing", "Alt + Delete".to_string(), "Lift delete (leave gap)"),
                    ("Editing", "Ctrl + D".to_string(), "Duplicate clip at playhead"),
                    ("Editing", "Ctrl + C / Ctrl + V".to_string(), "Copy / Paste selected clip"),
                    ("Editing", "Ctrl + A".to_string(), "Select all timeline clips"),
                    ("Editing", "Alt + Drag / Ctrl + Drag".to_string(), "Retime clip / Duplicate clip"),
                    (
                        "Editing",
                        format!("{} / {}", key_for("trim_head", "["), key_for("trim_tail", "]")),
                        "Trim in / out to playhead",
                    ),
                    ("Editing", key_for("marker", "M"), "Add marker at playhead"),
                    ("Navigation", "Ctrl + Wheel".to_string(), "Zoom timeline in / out"),
                    (
                        "Navigation",
                        format!("{} / {}", key_for("zoom_in", "="), key_for("zoom_out", "-")),
                        "Zoom timeline in / out",
                    ),
                    ("Project", "Ctrl + N".to_string(), "New project dialog"),
                    ("Project", "Ctrl + O".to_string(), "Open project file"),
                    ("Project", "Ctrl + S".to_string(), "Save project"),
                    ("Project", "Ctrl + Shift + S".to_string(), "Save project as..."),
                    ("Project", "Ctrl + I".to_string(), "Import media assets"),
                    ("Project", "Ctrl + E".to_string(), "Export video"),
                    ("Project", "Ctrl + Z / Ctrl + Y".to_string(), "Undo / Redo action"),
                    (
                        "General",
                        format!("? / {}", key_for("help_overlay", "F1")),
                        "Show / hide this shortcuts cheat-sheet",
                    ),
                ];

                let query = self.search_query.to_lowercase();
                let scroll_max_h = (ctx.screen_rect().height() - 260.0).clamp(200.0, 420.0);
                egui::ScrollArea::vertical()
                    .id_source("shortcuts_overlay_scroll")
                    .max_height(scroll_max_h)
                    .show(ui, |ui| {
                    egui::Grid::new("shortcuts_grid")
                        .striped(true)
                        .min_col_width(120.0)
                        .spacing(Vec2::new(16.0, 8.0))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("Category").strong().color(Color32::from_rgb(0xF2, 0xA0, 0x3D)));
                            ui.label(egui::RichText::new("Key").strong().color(Color32::from_rgb(0xF2, 0xA0, 0x3D)));
                            ui.label(egui::RichText::new("Description").strong().color(Color32::from_rgb(0xF2, 0xA0, 0x3D)));
                            ui.end_row();

                            for (cat, key, desc) in &shortcuts {
                                if !query.is_empty()
                                    && !cat.to_lowercase().contains(&query)
                                    && !key.to_lowercase().contains(&query)
                                    && !desc.to_lowercase().contains(&query)
                                {
                                    continue;
                                }

                                ui.label(*cat);
                                ui.label(egui::RichText::new(key).strong().color(Color32::from_rgb(0xE8, 0xEA, 0xED)));
                                ui.label(*desc);
                                ui.end_row();
                            }
                        });
                });
                ui.add_space(6.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        self.is_open = false;
                    }
                });
            });

        self.is_open = self.is_open && open;
    }
}
