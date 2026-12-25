use crate::project::model::TrackKind;
use egui::{Color32, RichText, Ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTool {
    Select,
    Blade,
    Slip,
    Slide,
    Zoom,
}

#[derive(Clone, Debug)]
pub enum ToolbarAction {
    SplitAtPlayhead,
    RippleDelete,
    AddMarker,
    PrevMarker,
    NextMarker,
    Undo,
    Redo,
    FitProject,
    AddTrack(TrackKind),
}

pub struct TimelineToolbar {
    pub current_tool: EditTool,
    pub snapping_enabled: bool,
    pub ripple_mode: bool,
    pub overwrite_mode: bool,
    pub zoom_level: f32, // Pixels per second
}

impl Default for TimelineToolbar {
    fn default() -> Self {
        Self {
            current_tool: EditTool::Select,
            snapping_enabled: true,
            ripple_mode: true,
            overwrite_mode: false,
            zoom_level: 50.0,
        }
    }
}

fn toolbar_chip(ui: &mut Ui, active: bool, label: &str, tooltip: &str) -> egui::Response {
    let accent = Color32::from_rgb(0xF2, 0xA0, 0x3D);
    let dark_text = Color32::from_rgb(0x14, 0x16, 0x1A);
    let text_col = if active {
        dark_text
    } else {
        Color32::from_rgb(0xE8, 0xEA, 0xED)
    };
    let fill = if active {
        accent
    } else {
        Color32::from_rgb(0x24, 0x28, 0x32)
    };
    let stroke = if active {
        egui::Stroke::new(1.0_f32, Color32::from_rgb(0xFF, 0xB4, 0x5C))
    } else {
        egui::Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37))
    };

    let btn = egui::Button::new(RichText::new(label).size(12.0).color(text_col))
        .fill(fill)
        .stroke(stroke)
        .rounding(egui::Rounding::same(4.0));
    ui.add(btn).on_hover_text(tooltip)
}

impl TimelineToolbar {
    pub fn show(&mut self, ui: &mut Ui) -> Vec<ToolbarAction> {
        let mut actions = Vec::new();
        ui.scope(|ui| {
            let style = ui.style_mut();
            style.spacing.button_padding = egui::Vec2::new(8.0, 4.0);
            style.spacing.item_spacing = egui::Vec2::new(4.0, 4.0);
            style.visuals.widgets.inactive.rounding = egui::Rounding::same(4.0);
            style.visuals.widgets.hovered.rounding = egui::Rounding::same(4.0);
            style.visuals.widgets.active.rounding = egui::Rounding::same(4.0);
            style.visuals.widgets.hovered.bg_fill =
                Color32::from_rgba_unmultiplied(0xF2, 0xA0, 0x3D, 51);
            style.visuals.widgets.hovered.bg_stroke =
                egui::Stroke::new(1.0_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D));
            style.visuals.widgets.active.bg_fill = Color32::from_rgb(0xF2, 0xA0, 0x3D);
            style.visuals.widgets.active.fg_stroke =
                egui::Stroke::new(1.0_f32, Color32::from_rgb(0x14, 0x16, 0x1A));

            ui.horizontal_wrapped(|ui| {
                // Edit Tools
                if toolbar_chip(ui, self.current_tool == EditTool::Select, "Select (V)", "Select / Move tool (V)").clicked() {
                    self.current_tool = EditTool::Select;
                }
                if toolbar_chip(ui, self.current_tool == EditTool::Blade, "Blade (B)", "Blade split tool (B)").clicked() {
                    self.current_tool = EditTool::Blade;
                }
                if toolbar_chip(ui, self.current_tool == EditTool::Slip, "Slip (Y)", "Slip clip source content (Y)").clicked() {
                    self.current_tool = EditTool::Slip;
                }
                if toolbar_chip(ui, self.current_tool == EditTool::Slide, "Slide (U)", "Slide clip between neighbors (U)").clicked() {
                    self.current_tool = EditTool::Slide;
                }
                if toolbar_chip(ui, self.current_tool == EditTool::Zoom, "Zoom (Z)", "Timeline zoom tool (Z)").clicked() {
                    self.current_tool = EditTool::Zoom;
                }

                ui.separator();

                // Edit Actions
                if toolbar_chip(ui, false, "Split (S)", "Split clip at playhead").clicked() {
                    actions.push(ToolbarAction::SplitAtPlayhead);
                }
                if toolbar_chip(ui, false, "Del", "Ripple Delete selected clip (Del) / Lift (Alt+Del)").clicked() {
                    actions.push(ToolbarAction::RippleDelete);
                }
                if toolbar_chip(ui, false, "Marker (M)", "Add marker at playhead").clicked() {
                    actions.push(ToolbarAction::AddMarker);
                }
                if toolbar_chip(ui, false, "<M", "Previous Marker").clicked() {
                    actions.push(ToolbarAction::PrevMarker);
                }
                if toolbar_chip(ui, false, "M>", "Next Marker").clicked() {
                    actions.push(ToolbarAction::NextMarker);
                }

                ui.separator();

                // Snapping & Edit Modes
                let snap_text = if self.snapping_enabled { "Snap: ON (N)" } else { "Snap: OFF (N)" };
                if toolbar_chip(ui, self.snapping_enabled, snap_text, "Toggle timeline snapping (N)").clicked() {
                    self.snapping_enabled = !self.snapping_enabled;
                }
                if toolbar_chip(ui, self.ripple_mode, "Ripple", "Ripple downstream clips on trim/delete").clicked() {
                    self.ripple_mode = !self.ripple_mode;
                }
                if toolbar_chip(ui, self.overwrite_mode, "Overwrite", "Overwrite overlapped clips on drag").clicked() {
                    self.overwrite_mode = !self.overwrite_mode;
                }

                ui.separator();

                ui.menu_button(RichText::new("+ Track").size(12.0).color(Color32::from_rgb(0xF2, 0xA0, 0x3D)), |ui| {
                    if ui.button("Add Video Track").clicked() {
                        actions.push(ToolbarAction::AddTrack(TrackKind::Video));
                        ui.close_menu();
                    }
                    if ui.button("Add Audio Track").clicked() {
                        actions.push(ToolbarAction::AddTrack(TrackKind::Audio));
                        ui.close_menu();
                    }
                    if ui.button("Add Text Track").clicked() {
                        actions.push(ToolbarAction::AddTrack(TrackKind::Text));
                        ui.close_menu();
                    }
                    if ui.button("Add Sticker Track").clicked() {
                        actions.push(ToolbarAction::AddTrack(TrackKind::Sticker));
                        ui.close_menu();
                    }
                    if ui.button("Add Adjustment Track").clicked() {
                        actions.push(ToolbarAction::AddTrack(TrackKind::Adjustment));
                        ui.close_menu();
                    }
                });

                ui.separator();

                if toolbar_chip(ui, false, "Undo", "Ctrl+Z").clicked() {
                    actions.push(ToolbarAction::Undo);
                }
                if toolbar_chip(ui, false, "Redo", "Ctrl+Y").clicked() {
                    actions.push(ToolbarAction::Redo);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if toolbar_chip(ui, false, "Fit", "Fit timeline to project").clicked() {
                        actions.push(ToolbarAction::FitProject);
                    }
                    ui.add(
                        egui::Slider::new(&mut self.zoom_level, 5.0..=400.0)
                            .logarithmic(true)
                            .text("Zoom"),
                    );
                });
            });
        });
        actions
    }
}
