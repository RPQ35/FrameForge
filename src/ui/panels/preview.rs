use crate::playback::ShuttleSpeed;
use crate::render::{compute_histogram_64, CompositedFrame};
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewQuality {
    Full,
    Half,
    Quarter,
}

impl PreviewQuality {
    pub fn scale_divisor(&self) -> u32 {
        match self {
            PreviewQuality::Full => 1,
            PreviewQuality::Half => 2,
            PreviewQuality::Quarter => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushRefineMode {
    Off,
    Add,
    Erase,
}

#[derive(Clone, Debug)]
pub enum PreviewAction {
    TogglePlay,
    StepFrames(i64),
    JumpStart,
    JumpEnd,
    ScrubDeltaSec(f32),
    ToggleFullscreen,
    DragSelectedPosition { dx_pct: f32, dy_pct: f32 },
    SetSelectedAnchor { ax: f32, ay: f32 },
    EyedropColor([f32; 3]),
    BrushStroke { u: f32, v: f32, radius_norm: f32, add: bool },
}

pub struct PreviewPanel {
    pub is_playing: bool,
    pub shuttle: ShuttleSpeed,
    pub quality: PreviewQuality,
    pub auto_dropped_quality: bool,
    pub show_safe_guides: bool,
    pub show_grid_overlay: bool,
    pub show_transform_gizmo: bool,
    pub show_split_compare: bool,
    pub split_position: f32, // 0.0 .. 1.0
    pub current_timecode: String,
    pub current_texture: Option<TextureHandle>,
    pub fullscreen: bool,
    pub eyedropper_active: bool,
    pub brush_mode: BrushRefineMode,
    pub brush_radius_norm: f32,
    pub last_frame_rgba: Vec<u8>,
    pub last_frame_w: u32,
    pub last_frame_h: u32,
    pub last_histogram: ([u32; 64], [u32; 64], [u32; 64], [u32; 64]),
}

impl Default for PreviewPanel {
    fn default() -> Self {
        Self {
            is_playing: false,
            shuttle: ShuttleSpeed::Pause,
            quality: PreviewQuality::Half,
            auto_dropped_quality: false,
            show_safe_guides: false,
            show_grid_overlay: false,
            show_transform_gizmo: true,
            show_split_compare: false,
            split_position: 0.5,
            current_timecode: "00:00:00:00".to_string(),
            current_texture: None,
            fullscreen: false,
            eyedropper_active: false,
            brush_mode: BrushRefineMode::Off,
            brush_radius_norm: 0.06,
            last_frame_rgba: Vec::new(),
            last_frame_w: 0,
            last_frame_h: 0,
            last_histogram: ([0; 64], [0; 64], [0; 64], [0; 64]),
        }
    }
}

impl PreviewPanel {
    pub fn update_frame(&mut self, ctx: &egui::Context, frame: &CompositedFrame) {
        self.last_frame_w = frame.width;
        self.last_frame_h = frame.height;
        self.last_frame_rgba = frame.rgba_data.clone();
        self.last_histogram = compute_histogram_64(&frame.rgba_data);

        let size = [frame.width as usize, frame.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &frame.rgba_data);
        if let Some(ref mut tex) = self.current_texture {
            tex.set(image, egui::TextureOptions::LINEAR);
        } else {
            self.current_texture = Some(ctx.load_texture(
                "preview_composited_frame",
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
    }

    pub fn show_with_gizmo(
        &mut self,
        ui: &mut Ui,
        aspect_w: u32,
        aspect_h: u32,
        selected_transform: Option<crate::project::model::Transform>,
    ) -> Vec<PreviewAction> {
        let mut actions = Vec::new();
        ui.vertical(|ui| {
            // Preview Canvas Viewport (reserve space for wrapped transport bar at bottom)
            let available_size = ui.available_size();
            let transport_reserved = if available_size.x < 680.0 { 64.0 } else { 36.0 };
            let canvas_height = (available_size.y - transport_reserved - 6.0).max(120.0);
            let canvas_width = available_size.x.max(120.0);

            let (response, painter) =
                ui.allocate_painter(Vec2::new(canvas_width, canvas_height), Sense::click_and_drag());
            let rect = response.rect;

            // Letterbox background canvas
            painter.rect_filled(rect, 4.0, Color32::BLACK);
            painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)));

            // Aspect-fitted monitor frame centered inside rect with letterboxing
            let target_aspect = if aspect_h > 0 {
                aspect_w as f32 / aspect_h as f32
            } else {
                16.0 / 9.0
            };
            let max_w = (rect.width() - 8.0).max(16.0);
            let max_h = (rect.height() - 8.0).max(16.0);
            let mut monitor_w = max_w;
            let mut monitor_h = monitor_w / target_aspect;

            if monitor_h > max_h {
                monitor_h = max_h;
                monitor_w = monitor_h * target_aspect;
            }

            let monitor_rect = Rect::from_center_size(rect.center(), Vec2::new(monitor_w, monitor_h));
            painter.rect_filled(monitor_rect, 2.0, Color32::from_rgb(0x0B, 0x0D, 0x10));
            painter.rect_stroke(
                monitor_rect,
                2.0,
                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0x2A, 0x2E, 0x37, 160)),
            );

            // Blit composited texture
            if let Some(ref tex) = self.current_texture {
                painter.image(
                    tex.id(),
                    monitor_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                painter.text(
                    monitor_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{}x{}", aspect_w, aspect_h),
                    egui::FontId::proportional(14.0),
                    Color32::from_rgb(0x5A, 0x60, 0x6A),
                );
            }

            // Eyedropper OR Brush Mask Refine OR Before/After OR Transform Gizmo OR Scrubbing
            if self.brush_mode != BrushRefineMode::Off {
                if let Some(pos) = response.hover_pos().or(response.interact_pointer_pos()) {
                    if monitor_rect.contains(pos) {
                        let rad_px = self.brush_radius_norm * monitor_rect.width().max(monitor_rect.height());
                        let col = if self.brush_mode == BrushRefineMode::Add {
                            Color32::from_rgb(0x4C, 0xAF, 0x50)
                        } else {
                            Color32::from_rgb(0xE5, 0x48, 0x4D)
                        };
                        painter.circle_stroke(pos, rad_px.max(4.0), Stroke::new(1.5_f32, col));
                    }
                }
                if response.clicked() || response.dragged() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        if monitor_rect.contains(pos) {
                            let u = ((pos.x - monitor_rect.min.x) / monitor_rect.width()).clamp(0.0, 1.0);
                            let v = ((pos.y - monitor_rect.min.y) / monitor_rect.height()).clamp(0.0, 1.0);
                            actions.push(PreviewAction::BrushStroke {
                                u,
                                v,
                                radius_norm: self.brush_radius_norm,
                                add: self.brush_mode == BrushRefineMode::Add,
                            });
                        }
                    }
                }
            } else if self.eyedropper_active {
                let sample_at = |pos: Pos2| -> Option<[u8; 3]> {
                    if !monitor_rect.contains(pos) || self.last_frame_w == 0 || self.last_frame_h == 0 {
                        return None;
                    }
                    let u = ((pos.x - monitor_rect.min.x) / monitor_rect.width()).clamp(0.0, 0.999);
                    let v = ((pos.y - monitor_rect.min.y) / monitor_rect.height()).clamp(0.0, 0.999);
                    let px_x = (u * self.last_frame_w as f32) as usize;
                    let px_y = (v * self.last_frame_h as f32) as usize;
                    let idx = (px_y * self.last_frame_w as usize + px_x) * 4;
                    if idx + 2 < self.last_frame_rgba.len() {
                        Some([
                            self.last_frame_rgba[idx],
                            self.last_frame_rgba[idx + 1],
                            self.last_frame_rgba[idx + 2],
                        ])
                    } else {
                        None
                    }
                };

                painter.text(
                    Pos2::new(monitor_rect.min.x + 8.0, monitor_rect.min.y + 8.0),
                    egui::Align2::LEFT_TOP,
                    "EYEDROPPER: Click video to pick Chroma Key color (Esc cancels)",
                    egui::FontId::proportional(11.5),
                    Color32::from_rgb(0xF2, 0xA0, 0x3D),
                );

                if let Some(pos) = response.hover_pos().or(response.interact_pointer_pos()) {
                    if monitor_rect.contains(pos) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                        if let Some([r, g, b]) = sample_at(pos) {
                            let swatch_pos = pos + Vec2::new(16.0, -16.0);
                            painter.circle_filled(swatch_pos, 9.0, Color32::from_rgb(r, g, b));
                            painter.circle_stroke(swatch_pos, 9.0, Stroke::new(1.5_f32, Color32::WHITE));
                        }
                    }
                }

                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.eyedropper_active = false;
                } else if response.clicked()
                    || (response.hovered() && ui.input(|i| i.pointer.primary_released()))
                {
                    if let Some(pos) = response
                        .interact_pointer_pos()
                        .or_else(|| response.hover_pos())
                    {
                        if let Some([r, g, b]) = sample_at(pos) {
                            actions.push(PreviewAction::EyedropColor([
                                r as f32 / 255.0,
                                g as f32 / 255.0,
                                b as f32 / 255.0,
                            ]));
                            self.eyedropper_active = false;
                        }
                    }
                }
            } else if self.show_split_compare {
                let split_x = monitor_rect.min.x + monitor_rect.width() * self.split_position;
                painter.line_segment(
                    [Pos2::new(split_x, monitor_rect.min.y), Pos2::new(split_x, monitor_rect.max.y)],
                    Stroke::new(2.0_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                );
                if response.dragged() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        self.split_position = ((pos.x - monitor_rect.min.x) / monitor_rect.width()).clamp(0.05, 0.95);
                    }
                }
            } else if self.show_transform_gizmo && selected_transform.is_some() {
                let tf = selected_transform.unwrap();
                let center_x = monitor_rect.center().x + (tf.x * 0.01) * monitor_rect.width();
                let center_y = monitor_rect.center().y + (tf.y * 0.01) * monitor_rect.height();
                let box_w = monitor_rect.width() * tf.scale_x.abs();
                let box_h = monitor_rect.height() * tf.scale_y.abs();
                let gizmo_rect = Rect::from_center_size(Pos2::new(center_x, center_y), Vec2::new(box_w, box_h));
                painter.rect_stroke(gizmo_rect, 0.0, Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(242, 160, 61, 200)));

                // Anchor point handle
                let anchor_pos = Pos2::new(
                    gizmo_rect.min.x + tf.anchor_x * gizmo_rect.width(),
                    gizmo_rect.min.y + tf.anchor_y * gizmo_rect.height(),
                );
                painter.circle_stroke(anchor_pos, 6.0, Stroke::new(1.5_f32, Color32::from_rgb(0xFF, 0xB4, 0x5C)));
                painter.circle_filled(anchor_pos, 2.5, Color32::from_rgb(0xF2, 0xA0, 0x3D));

                if response.dragged() {
                    let delta = response.drag_delta();
                    if ui.input(|i| i.modifiers.alt) {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let ax = ((pos.x - gizmo_rect.min.x) / gizmo_rect.width().max(1.0)).clamp(0.0, 1.0);
                            let ay = ((pos.y - gizmo_rect.min.y) / gizmo_rect.height().max(1.0)).clamp(0.0, 1.0);
                            actions.push(PreviewAction::SetSelectedAnchor { ax, ay });
                        }
                    } else if delta.length_sq() > 0.01 {
                        actions.push(PreviewAction::DragSelectedPosition {
                            dx_pct: (delta.x / monitor_rect.width().max(1.0)) * 100.0,
                            dy_pct: (delta.y / monitor_rect.height().max(1.0)) * 100.0,
                        });
                    }
                }
            } else if response.dragged() {
                // Scrub timeline by dragging horizontally on preview monitor
                let dx = response.drag_delta().x;
                if dx.abs() > 0.1 {
                    actions.push(PreviewAction::ScrubDeltaSec(dx * 0.02));
                }
            }

            if !self.eyedropper_active && response.double_clicked() {
                actions.push(PreviewAction::ToggleFullscreen);
            }

            // Grid overlay
            if self.show_grid_overlay {
                for frac in [1.0 / 3.0, 2.0 / 3.0] {
                    let gx = monitor_rect.min.x + monitor_rect.width() * frac;
                    let gy = monitor_rect.min.y + monitor_rect.height() * frac;
                    painter.line_segment(
                        [Pos2::new(gx, monitor_rect.min.y), Pos2::new(gx, monitor_rect.max.y)],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(232, 234, 237, 80)),
                    );
                    painter.line_segment(
                        [Pos2::new(monitor_rect.min.x, gy), Pos2::new(monitor_rect.max.x, gy)],
                        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(232, 234, 237, 80)),
                    );
                }
            }

            // Safe Area Guides overlay (if enabled)
            if self.show_safe_guides {
                let action_safe = Rect::from_center_size(monitor_rect.center(), monitor_rect.size() * 0.90);
                painter.rect_stroke(action_safe, 0.0, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(242, 160, 61, 100)));

                let title_safe = Rect::from_center_size(monitor_rect.center(), monitor_rect.size() * 0.80);
                painter.rect_stroke(title_safe, 0.0, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(242, 160, 61, 160)));

                let c = monitor_rect.center();
                painter.line_segment([egui::pos2(c.x - 12.0, c.y), egui::pos2(c.x + 12.0, c.y)], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(242, 160, 61, 180)));
                painter.line_segment([egui::pos2(c.x, c.y - 12.0), egui::pos2(c.x, c.y + 12.0)], Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(242, 160, 61, 180)));
            }

            // Quality / Shuttle badges
            if self.shuttle != ShuttleSpeed::Pause && self.shuttle != ShuttleSpeed::Forward1x {
                painter.text(
                    Pos2::new(monitor_rect.min.x + 8.0, monitor_rect.min.y + 8.0),
                    egui::Align2::LEFT_TOP,
                    format!("{:.1}x", self.shuttle.rate()),
                    egui::FontId::proportional(14.0),
                    Color32::from_rgb(0xF2, 0xA0, 0x3D),
                );
            }
            if self.auto_dropped_quality {
                painter.text(
                    Pos2::new(monitor_rect.max.x - 8.0, monitor_rect.min.y + 8.0),
                    egui::Align2::RIGHT_TOP,
                    "AUTO-DROP QUALITY",
                    egui::FontId::proportional(10.0),
                    Color32::from_rgb(0xF2, 0xA0, 0x3D),
                );
            }

            ui.add_space(4.0);

            // Transport Control Bar (wraps cleanly at narrower widths)
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&self.current_timecode)
                        .font(egui::FontId::proportional(16.0))
                        .strong()
                        .color(Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                );
                ui.separator();

                if ui.button("|<").on_hover_text("Jump to Start (Home)").clicked() {
                    actions.push(PreviewAction::JumpStart);
                }
                if ui.button("<").on_hover_text("Step 1 Frame Back (Left)").clicked() {
                    actions.push(PreviewAction::StepFrames(-1));
                }

                let play_icon = if self.is_playing { "||" } else { ">" };
                if ui.button(RichText::new(play_icon).strong()).on_hover_text("Play / Pause (Space)").clicked() {
                    actions.push(PreviewAction::TogglePlay);
                }

                if ui.button(">").on_hover_text("Step 1 Frame Forward (Right)").clicked() {
                    actions.push(PreviewAction::StepFrames(1));
                }
                if ui.button(">|").on_hover_text("Jump to End (End)").clicked() {
                    actions.push(PreviewAction::JumpEnd);
                }

                ui.separator();

                egui::ComboBox::from_id_source("preview_quality")
                    .selected_text(match self.quality {
                        PreviewQuality::Full => "Full",
                        PreviewQuality::Half => "1/2",
                        PreviewQuality::Quarter => "1/4",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.quality, PreviewQuality::Full, "Full Quality");
                        ui.selectable_value(&mut self.quality, PreviewQuality::Half, "1/2 Quality");
                        ui.selectable_value(&mut self.quality, PreviewQuality::Quarter, "1/4 Quality");
                    });

                if ui.selectable_label(self.show_safe_guides, "Guides (G)").clicked() {
                    self.show_safe_guides = !self.show_safe_guides;
                }
                if ui.selectable_label(self.show_grid_overlay, "Grid").clicked() {
                    self.show_grid_overlay = !self.show_grid_overlay;
                }
                if ui.selectable_label(self.show_transform_gizmo, "Gizmo").on_hover_text("Drag clip in preview (Alt+Drag anchor)").clicked() {
                    self.show_transform_gizmo = !self.show_transform_gizmo;
                }
                if ui.selectable_label(self.show_split_compare, "Before/After").on_hover_text("Split screen Before/After color & effects compare").clicked() {
                    self.show_split_compare = !self.show_split_compare;
                }
                if ui.button("Fullscreen (F)").clicked() {
                    actions.push(PreviewAction::ToggleFullscreen);
                }
            });
        });
        actions
    }
}
