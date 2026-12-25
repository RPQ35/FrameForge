use super::toolbar::{EditTool, TimelineToolbar, ToolbarAction};
use crate::project::model::{Project, TrackKind};
use crate::timeline::magnet::SnapEngine;
use crate::util::time::us_to_timecode;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipDragMode {
    Move,
    TrimHead,
    TrimTail,
    RetimeTail,
    Slip,
    Slide,
}

#[derive(Clone, Debug)]
pub struct ActiveClipDrag {
    pub clip_id: String,
    pub mode: ClipDragMode,
    pub initial_pointer_x: f32,
    pub initial_start_us: i64,
    pub initial_duration_us: i64,
    pub last_applied_delta_us: i64,
    pub undo_pushed: bool,
}

#[derive(Clone, Debug)]
pub enum TimelineAction {
    Toolbar(ToolbarAction),
    SelectClip(Option<String>),
    PlayheadScrubbed(i64),
    ToggleTrackMute(usize),
    ToggleTrackSolo(usize),
    ToggleTrackLock(usize),
    ToggleTrackHidden(usize),
    ToggleTrackCollapsed(usize),
    SetTrackVolume(usize, f32),
    RenameTrack(usize, String),
    MoveTrack(usize, usize),
    DeleteTrack(usize),
    BladeSplit { clip_id: String, time_us: i64 },
    BeginClipEditUndo,
    MoveClip {
        clip_id: String,
        target_track_idx: usize,
        new_start_us: i64,
        overwrite: bool,
    },
    DuplicateClipAt {
        clip_id: String,
        target_track_idx: usize,
        new_start_us: i64,
    },
    TrimClipHead {
        clip_id: String,
        new_start_us: i64,
        ripple: bool,
    },
    TrimClipTail {
        clip_id: String,
        new_end_us: i64,
        ripple: bool,
    },
    RetimeClipTail {
        clip_id: String,
        new_end_us: i64,
    },
    SlipClip {
        clip_id: String,
        delta_us: i64,
    },
    SlideClip {
        clip_id: String,
        delta_us: i64,
    },
    RenameMarker { marker_id: String, name: String },
    DeleteMarker { marker_id: String },
    SplitClipAtTime { clip_id: String, time_us: i64 },
    DeleteClip { clip_id: String, ripple: bool },
    DuplicateClip { clip_id: String },
    SetClipSpeedConstant { clip_id: String, rate: f32 },
    SetClipSpeedCurve { clip_id: String },
    InsertFreezeFrame { clip_id: String },
    ToggleClipReverse { clip_id: String },
    CopyClip { clip_id: String },
    PasteClipAt { track_idx: usize, time_us: i64 },
    ReplaceClipMedia { clip_id: String },
    DetachClipAudio { clip_id: String },
    AddClipToFavorites { clip_id: String },
    InsertMarkerAt { time_us: i64 },
    SelectAllClips,
    AddTrackAt { index: usize, kind: TrackKind },
}

#[derive(Clone, Debug)]
pub enum TimelineContextTarget {
    Clip {
        clip_id: String,
        track_idx: usize,
        time_us: i64,
    },
    Empty {
        track_idx: usize,
        time_us: i64,
    },
}

pub struct TimelinePanel {
    pub toolbar: TimelineToolbar,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub playhead_us: i64,
    pub snap_engine: SnapEngine,
    pub active_snap_us: Option<i64>,
    pub active_drag: Option<ActiveClipDrag>,
    pub renaming_track_idx: Option<usize>,
    pub track_rename_buf: String,
    pub editing_marker_id: Option<String>,
    pub marker_rename_buf: String,
    pub cached_bytes: u64,
    pub max_cache_gb: u32,
    pub has_clipboard: bool,
    pub ctx_menu_target: Option<TimelineContextTarget>,
}

impl Default for TimelinePanel {
    fn default() -> Self {
        Self {
            toolbar: TimelineToolbar::default(),
            scroll_x: 0.0,
            scroll_y: 0.0,
            playhead_us: 0,
            snap_engine: SnapEngine::default(),
            active_snap_us: None,
            active_drag: None,
            renaming_track_idx: None,
            track_rename_buf: String::new(),
            editing_marker_id: None,
            marker_rename_buf: String::new(),
            cached_bytes: 0,
            max_cache_gb: 20,
            has_clipboard: false,
            ctx_menu_target: None,
        }
    }
}

fn style_context_menu(ui: &mut Ui) {
    let style = ui.style_mut();
    let accent = Color32::from_rgb(0xF2, 0xA0, 0x3D);
    let dark = Color32::from_rgb(0x14, 0x16, 0x1A);
    style.visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    style.visuals.widgets.hovered.bg_fill = accent;
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, dark);
    style.visuals.widgets.active.bg_fill = accent;
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, dark);
    style.visuals.selection.bg_fill = accent;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, dark);
}

fn show_track_header_context_menu(
    ui: &mut Ui,
    idx: usize,
    track_count: usize,
    track: &crate::project::model::Track,
    renaming_track_idx: &mut Option<usize>,
    track_rename_buf: &mut String,
    actions: &mut Vec<TimelineAction>,
) {
    style_context_menu(ui);
    ui.set_min_width(170.0);
    if ui.button("Rename Track").clicked() {
        *renaming_track_idx = Some(idx);
        *track_rename_buf = track.name.clone();
        ui.close_menu();
    }
    if ui
        .add_enabled(track_count > 1, egui::Button::new("Delete Track"))
        .clicked()
    {
        actions.push(TimelineAction::DeleteTrack(idx));
        ui.close_menu();
    }
    ui.separator();
    let mute_lbl = if track.muted { "✓ Mute Track" } else { "Mute Track" };
    if ui.button(mute_lbl).clicked() {
        actions.push(TimelineAction::ToggleTrackMute(idx));
        ui.close_menu();
    }
    let solo_lbl = if track.solo { "✓ Solo Track" } else { "Solo Track" };
    if ui.button(solo_lbl).clicked() {
        actions.push(TimelineAction::ToggleTrackSolo(idx));
        ui.close_menu();
    }
    let lock_lbl = if track.locked { "✓ Lock Track" } else { "Lock Track" };
    if ui.button(lock_lbl).clicked() {
        actions.push(TimelineAction::ToggleTrackLock(idx));
        ui.close_menu();
    }
    ui.separator();
    if ui.button("Add Track Above").clicked() {
        actions.push(TimelineAction::AddTrackAt {
            index: idx,
            kind: track.kind,
        });
        ui.close_menu();
    }
    if ui.button("Add Track Below").clicked() {
        actions.push(TimelineAction::AddTrackAt {
            index: idx + 1,
            kind: track.kind,
        });
        ui.close_menu();
    }
}

fn track_toggle_chip(
    ui: &mut Ui,
    active: bool,
    label: &str,
    active_bg: Color32,
    active_fg: Color32,
    tooltip: &str,
) -> egui::Response {
    let fill = if active {
        active_bg
    } else {
        Color32::from_rgb(0x28, 0x2C, 0x36)
    };
    let fg = if active {
        active_fg
    } else {
        Color32::from_rgb(0x9A, 0xA0, 0xAA)
    };
    let stroke = if active {
        Stroke::new(1.0_f32, active_bg)
    } else {
        Stroke::new(1.0_f32, Color32::from_rgb(0x36, 0x3B, 0x46))
    };

    let btn = egui::Button::new(RichText::new(label).size(11.0).strong().color(fg))
        .fill(fill)
        .stroke(stroke)
        .rounding(egui::Rounding::same(4.0))
        .min_size(Vec2::new(24.0, 20.0));
    ui.add_sized(Vec2::new(24.0, 20.0), btn)
        .on_hover_text(tooltip)
}

impl TimelinePanel {
    #[allow(clippy::too_many_arguments)]
    pub fn show_with_project(
        &mut self,
        ui: &mut Ui,
        project: &Project,
        selected_clip_id: Option<&str>,
        _audio_levels: (f32, f32),
        waveform_cache: &HashMap<String, Vec<[f32; 2]>>,
        in_point_us: Option<i64>,
        out_point_us: Option<i64>,
        is_playing: bool,
    ) -> Vec<TimelineAction> {
        let mut actions = Vec::new();
        self.active_snap_us = None;

        ui.vertical(|ui| {
            // 1. Toolbar
            for tb_act in self.toolbar.show(ui) {
                if matches!(tb_act, ToolbarAction::FitProject) {
                    let proj_dur = project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .map(|c| c.timeline_start_us + c.duration_us)
                        .max()
                        .unwrap_or(10_000_000)
                        .max(2_000_000);
                    let avail = (ui.available_width() - 200.0).max(200.0);
                    self.toolbar.zoom_level = (avail / (proj_dur as f32 / 1_000_000.0)).clamp(5.0, 400.0);
                    self.scroll_x = 0.0;
                } else {
                    actions.push(TimelineAction::Toolbar(tb_act));
                }
            }
            ui.separator();

            // 2. Timeline Workspace Area
            let available_height = ui.available_height().max(48.0);
            let available_width = ui.available_width().max(240.0);
            let header_width = 180.0_f32;
            let ruler_height = 28.0_f32;
            const TRACK_ROW_GAP: f32 = 4.0;

            let pps = self.toolbar.zoom_level.max(5.0);
            let track_heights: Vec<f32> = project
                .tracks
                .iter()
                .map(|t| if t.collapsed { 26.0 } else { 58.0 })
                .collect();
            let total_tracks_h: f32 = track_heights.iter().sum::<f32>()
                + (track_heights.len().saturating_sub(1) as f32) * TRACK_ROW_GAP;
            let lanes_visible_h = (available_height - ruler_height).max(20.0);
            let max_scroll_y = (total_tracks_h - lanes_visible_h).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, max_scroll_y);

            ui.horizontal(|ui| {
                // Left: Track Headers (fixed 180px width, synced vertical scroll)
                let (header_col_rect, _) = ui.allocate_exact_size(
                    Vec2::new(header_width, available_height),
                    Sense::hover(),
                );
                if ui.rect_contains_pointer(header_col_rect) && max_scroll_y > 0.0 {
                    let wheel_y = ui.input(|i| i.raw_scroll_delta.y);
                    if wheel_y.abs() > 0.1 {
                        self.scroll_y = (self.scroll_y - wheel_y).clamp(0.0, max_scroll_y);
                    }
                }

                // Corner header box aligned with 28px ruler
                let corner_rect = Rect::from_min_size(
                    header_col_rect.min,
                    Vec2::new(header_width, ruler_height),
                );
                let corner_painter = ui.painter_at(corner_rect);
                corner_painter.rect_filled(corner_rect, 0.0, Color32::from_rgb(0x22, 0x25, 0x2C));
                corner_painter.rect_stroke(
                    corner_rect,
                    0.0,
                    Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)),
                );
                corner_painter.text(
                    Pos2::new(corner_rect.min.x + 8.0, corner_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "TRACKS",
                    egui::FontId::proportional(11.0),
                    Color32::from_rgb(0x9A, 0xA0, 0xAA),
                );

                // Track headers list clipped cleanly beneath the corner box
                let headers_body_rect = Rect::from_min_max(
                    Pos2::new(header_col_rect.min.x, header_col_rect.min.y + ruler_height),
                    header_col_rect.max,
                );
                let mut cur_hy = headers_body_rect.min.y - self.scroll_y;
                ui.allocate_ui_at_rect(headers_body_rect, |ui| {
                    ui.set_clip_rect(headers_body_rect);
                    for (idx, track) in project.tracks.iter().enumerate() {
                        let th = track_heights[idx];
                        let h_rect = Rect::from_min_size(
                            Pos2::new(headers_body_rect.min.x, cur_hy),
                            Vec2::new(header_width, th),
                        );
                        cur_hy += th + TRACK_ROW_GAP;

                        if h_rect.max.y < headers_body_rect.min.y || h_rect.min.y > headers_body_rect.max.y {
                            continue;
                        }

                        let (badge, badge_col) = match track.kind {
                            TrackKind::Video => (format!("V{}", idx + 1), Color32::from_rgb(0x3D, 0x5A, 0x80)),
                            TrackKind::Audio => (format!("A{}", idx + 1), Color32::from_rgb(0x2F, 0x6F, 0x5E)),
                            TrackKind::Text => (format!("T{}", idx + 1), Color32::from_rgb(0x8A, 0x5C, 0xF5)),
                            TrackKind::Sticker => (format!("S{}", idx + 1), Color32::from_rgb(0xC2, 0x55, 0x4F)),
                            TrackKind::Adjustment => (format!("J{}", idx + 1), Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                        };

                        let hdr_bg_resp = ui.interact(
                            h_rect,
                            ui.id().with(("track_hdr_ctx_bg", idx)),
                            Sense::click(),
                        );
                        let mut lbl_ctx_resp: Option<egui::Response> = None;

                        ui.push_id(&track.id, |ui| {
                            ui.allocate_ui_at_rect(h_rect, |ui| {
                            egui::Frame::none()
                                .fill(Color32::from_rgb(0x22, 0x25, 0x2C))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)))
                                .rounding(egui::Rounding::same(3.0))
                                .inner_margin(egui::Margin::symmetric(4.0, 3.0))
                                .show(ui, |ui| {
                                    ui.set_width(header_width - 10.0);
                                    ui.set_height((th - 6.0).max(14.0));
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(2.0, 4.0);

                                        // Top Row: Collapse + Badge + Name + Track Reorder/Delete (fixed 20px height)
                                        ui.allocate_ui_with_layout(
                                            Vec2::new(header_width - 10.0, 20.0),
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                let collapse_lbl = if track.collapsed { ">" } else { "v" };
                                                if ui.small_button(collapse_lbl).clicked() {
                                                    actions.push(TimelineAction::ToggleTrackCollapsed(idx));
                                                }
                                                ui.label(RichText::new(badge).size(11.0).strong().color(badge_col));

                                                let mut right_w = 0.0_f32;
                                                if project.tracks.len() > 1 {
                                                    right_w += 18.0;
                                                }
                                                if idx + 1 < project.tracks.len() {
                                                    right_w += 24.0;
                                                }
                                                if idx > 0 {
                                                    right_w += 24.0;
                                                }
                                                let name_max_w = (ui.available_width() - right_w - 4.0).max(24.0);

                                                if self.renaming_track_idx == Some(idx) {
                                                    let ed = ui.add(
                                                        egui::TextEdit::singleline(&mut self.track_rename_buf)
                                                            .desired_width(name_max_w),
                                                    );
                                                    if ed.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                                        let name = self.track_rename_buf.trim().to_string();
                                                        if !name.is_empty() {
                                                            actions.push(TimelineAction::RenameTrack(idx, name));
                                                        }
                                                        self.renaming_track_idx = None;
                                                    }
                                                } else {
                                                    ui.allocate_ui_with_layout(
                                                        Vec2::new(name_max_w, 18.0),
                                                        egui::Layout::left_to_right(egui::Align::Center),
                                                        |ui| {
                                                            let lbl = ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(&track.name).size(11.5),
                                                                )
                                                                .truncate()
                                                                .sense(Sense::click()),
                                                            );
                                                            if lbl.double_clicked() {
                                                                self.renaming_track_idx = Some(idx);
                                                                self.track_rename_buf = track.name.clone();
                                                            }
                                                            lbl_ctx_resp = Some(lbl);
                                                        },
                                                    );
                                                }

                                                let rem_w = ui.available_width().max(1.0);
                                                ui.allocate_ui_with_layout(
                                                    Vec2::new(rem_w, 20.0),
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        if project.tracks.len() > 1 && ui.small_button("x").on_hover_text("Delete track").clicked() {
                                                            actions.push(TimelineAction::DeleteTrack(idx));
                                                        }
                                                        if idx + 1 < project.tracks.len() && ui.small_button("dn").on_hover_text("Move track down").clicked() {
                                                            actions.push(TimelineAction::MoveTrack(idx, idx + 1));
                                                        }
                                                        if idx > 0 && ui.small_button("up").on_hover_text("Move track up").clicked() {
                                                            actions.push(TimelineAction::MoveTrack(idx, idx - 1));
                                                        }
                                                    },
                                                );
                                            },
                                        );

                                        // Bottom Row: M/S/L/H 24x20 chips + right-aligned draggable dB DragValue (fixed 22px height)
                                        if !track.collapsed {
                                            ui.allocate_ui_with_layout(
                                                Vec2::new(header_width - 10.0, 22.0),
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 2.0;
                                                    if track_toggle_chip(
                                                        ui,
                                                        track.muted,
                                                        "M",
                                                        Color32::from_rgb(0xE5, 0x48, 0x4D),
                                                        Color32::WHITE,
                                                        "Mute track",
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(TimelineAction::ToggleTrackMute(idx));
                                                    }
                                                    if track_toggle_chip(
                                                        ui,
                                                        track.solo,
                                                        "S",
                                                        Color32::from_rgb(0xE5, 0xB8, 0x32),
                                                        Color32::from_rgb(0x14, 0x16, 0x1A),
                                                        "Solo track",
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(TimelineAction::ToggleTrackSolo(idx));
                                                    }
                                                    if track_toggle_chip(
                                                        ui,
                                                        track.locked,
                                                        "L",
                                                        Color32::from_rgb(0x3B, 0x82, 0xF6),
                                                        Color32::WHITE,
                                                        "Lock track",
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(TimelineAction::ToggleTrackLock(idx));
                                                    }
                                                    if track_toggle_chip(
                                                        ui,
                                                        track.hidden,
                                                        "H",
                                                        Color32::from_rgb(0x6E, 0x76, 0x85),
                                                        Color32::WHITE,
                                                        "Hide visual track",
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(TimelineAction::ToggleTrackHidden(idx));
                                                    }

                                                    let rem_w = ui.available_width().max(1.0);
                                                    ui.allocate_ui_with_layout(
                                                        Vec2::new(rem_w, 20.0),
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            if matches!(track.kind, TrackKind::Audio | TrackKind::Video) {
                                                                let mut vol = track.volume_db;
                                                                let dv = egui::DragValue::new(&mut vol)
                                                                    .speed(0.2)
                                                                    .fixed_decimals(1)
                                                                    .range(-60.0..=12.0)
                                                                    .suffix("dB");
                                                                if ui.add_sized(Vec2::new(54.0, 20.0), dv).changed() {
                                                                    actions.push(TimelineAction::SetTrackVolume(idx, vol));
                                                                }
                                                            }
                                                        },
                                                    );
                                                },
                                            );
                                        }
                                    });
                                });
                            });
                        });

                        let track_count = project.tracks.len();
                        hdr_bg_resp.context_menu(|ui| {
                            show_track_header_context_menu(
                                ui,
                                idx,
                                track_count,
                                track,
                                &mut self.renaming_track_idx,
                                &mut self.track_rename_buf,
                                &mut actions,
                            );
                        });
                        if let Some(lbl_resp) = lbl_ctx_resp {
                            lbl_resp.context_menu(|ui| {
                                show_track_header_context_menu(
                                    ui,
                                    idx,
                                    track_count,
                                    track,
                                    &mut self.renaming_track_idx,
                                    &mut self.track_rename_buf,
                                    &mut actions,
                                );
                            });
                        }
                    }
                });

                // Right: Ruler & Track Lanes
                let track_area_width = (available_width - header_width - 6.0).max(120.0);
                let (response, painter) = ui.allocate_painter(
                    Vec2::new(track_area_width, available_height),
                    Sense::click_and_drag(),
                );
                let rect = response.rect;

                // Handle Ctrl+Wheel Zoom & Horizontal Scroll
                if response.hovered() {
                    let (ctrl, shift, scroll_delta) =
                        ui.input(|i| (i.modifiers.command, i.modifiers.shift, i.raw_scroll_delta));
                    if ctrl && scroll_delta.y.abs() > 0.1 {
                        let factor = if scroll_delta.y > 0.0 { 1.15 } else { 1.0 / 1.15 };
                        let old_pps = self.toolbar.zoom_level;
                        let new_pps = (old_pps * factor).clamp(5.0, 400.0);
                        if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                            let rel_x = (pointer.x - rect.min.x).max(0.0);
                            let sec_under_mouse = (rel_x + self.scroll_x) / old_pps;
                            self.toolbar.zoom_level = new_pps;
                            self.scroll_x = (sec_under_mouse * new_pps - rel_x).max(0.0);
                        } else {
                            self.toolbar.zoom_level = new_pps;
                        }
                    } else if shift && scroll_delta.y.abs() > 0.1 {
                        self.scroll_x = (self.scroll_x - scroll_delta.y).max(0.0);
                    } else if scroll_delta.x.abs() > 0.1 {
                        self.scroll_x = (self.scroll_x - scroll_delta.x).max(0.0);
                    } else if scroll_delta.y.abs() > 0.1 {
                        if max_scroll_y > 0.0 {
                            self.scroll_y = (self.scroll_y - scroll_delta.y).clamp(0.0, max_scroll_y);
                        } else {
                            self.scroll_x = (self.scroll_x - scroll_delta.y).max(0.0);
                        }
                    }
                }

                // Auto-scroll centered during playback
                if is_playing {
                    let playhead_px = (self.playhead_us as f32 / 1_000_000.0) * pps;
                    if playhead_px - self.scroll_x > rect.width() * 0.85 || playhead_px < self.scroll_x {
                        self.scroll_x = (playhead_px - rect.width() * 0.25).max(0.0);
                    }
                }

                let ruler_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), ruler_height));
                let lanes_rect = Rect::from_min_max(Pos2::new(rect.min.x, rect.min.y + ruler_height), rect.max);

                painter.rect_filled(ruler_rect, 0.0, Color32::from_rgb(0x22, 0x25, 0x2C));
                painter.rect_stroke(ruler_rect, 0.0, Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)));
                painter.rect_filled(lanes_rect, 0.0, Color32::from_rgb(0x14, 0x16, 0x1A));

                // In/Out Work Area highlight on ruler
                if let (Some(in_us), Some(out_us)) = (in_point_us, out_point_us) {
                    if out_us > in_us {
                        let ix0 = rect.min.x + (in_us as f32 / 1_000_000.0) * pps - self.scroll_x;
                        let ix1 = rect.min.x + (out_us as f32 / 1_000_000.0) * pps - self.scroll_x;
                        let range_rect = Rect::from_min_max(
                            Pos2::new(ix0.max(rect.min.x), ruler_rect.min.y),
                            Pos2::new(ix1.min(rect.max.x), ruler_rect.max.y),
                        );
                        if range_rect.width() > 0.0 {
                            painter.rect_filled(range_rect, 0.0, Color32::from_rgba_unmultiplied(242, 160, 61, 60));
                        }
                    }
                }

                // Ruler ticks: minor ticks every 10 frames, major ticks every 1s (adaptive label density)
                let ruler_painter = ui.painter_at(ruler_rect);
                let fps = project.settings.fps.max(1.0) as f32;
                let minor_step_sec = 10.0 / fps;
                if minor_step_sec * pps >= 4.0 {
                    let start_m = ((self.scroll_x / pps) / minor_step_sec).floor() * minor_step_sec;
                    let end_m = ((self.scroll_x + rect.width()) / pps) + minor_step_sec;
                    let mut mt = start_m.max(0.0);
                    while mt <= end_m {
                        let mx = rect.min.x + mt * pps - self.scroll_x;
                        if mx >= ruler_rect.min.x && mx <= ruler_rect.max.x {
                            ruler_painter.line_segment(
                                [Pos2::new(mx, ruler_rect.max.y - 6.0), Pos2::new(mx, ruler_rect.max.y)],
                                Stroke::new(1.0_f32, Color32::from_rgb(0x4E, 0x54, 0x62)),
                            );
                        }
                        mt += minor_step_sec;
                    }
                }

                let major_step_sec = if pps >= 14.0 { 1.0 } else { 5.0 };
                let label_every_sec = if pps >= 48.0 {
                    1.0
                } else if pps >= 22.0 {
                    2.0
                } else {
                    5.0
                };
                let start_t = ((self.scroll_x / pps) / major_step_sec).floor() * major_step_sec;
                let end_t = ((self.scroll_x + rect.width()) / pps) + major_step_sec;
                let mut t = start_t.max(0.0);
                while t <= end_t {
                    let x = rect.min.x + t * pps - self.scroll_x;
                    if x >= ruler_rect.min.x && x <= ruler_rect.max.x {
                        ruler_painter.line_segment(
                            [Pos2::new(x, ruler_rect.max.y - 13.0), Pos2::new(x, ruler_rect.max.y)],
                            Stroke::new(1.0_f32, Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                        );
                        let sec_round = t.round() as i64;
                        if (sec_round as f32 % label_every_sec).abs() < 0.01 {
                            let lbl = if pps > 150.0 {
                                us_to_timecode((t * 1_000_000.0) as i64, project.settings.fps)
                            } else {
                                format!("{:02}:{:02}", sec_round / 60, sec_round % 60)
                            };
                            ruler_painter.text(
                                Pos2::new(x + 3.0, ruler_rect.min.y + 2.0),
                                egui::Align2::LEFT_TOP,
                                lbl,
                                egui::FontId::proportional(12.0),
                                Color32::from_rgb(0x9A, 0xA0, 0xAA),
                            );
                        }
                    }
                    t += major_step_sec;
                }

                // Beat markers on ruler (subtle cyan ticks)
                for &b_us in &project.beat_markers_us {
                    let bx = rect.min.x + (b_us as f32 / 1_000_000.0) * pps - self.scroll_x;
                    if bx >= rect.min.x && bx <= rect.max.x {
                        painter.line_segment(
                            [Pos2::new(bx, ruler_rect.max.y - 6.0), Pos2::new(bx, ruler_rect.max.y)],
                            Stroke::new(1.5_f32, Color32::from_rgb(0x2F, 0x6F, 0x5E)),
                        );
                    }
                }

                // Project markers on ruler (click to jump, right-click to rename/delete)
                for marker in &project.markers {
                    let mx = rect.min.x + (marker.time_us as f32 / 1_000_000.0) * pps - self.scroll_x;
                    if mx >= rect.min.x && mx <= rect.max.x {
                        let m_col = Color32::from_rgb(
                            (marker.color[0] * 255.0) as u8,
                            (marker.color[1] * 255.0) as u8,
                            (marker.color[2] * 255.0) as u8,
                        );
                        let m_rect = Rect::from_min_size(Pos2::new(mx - 4.0, ruler_rect.min.y + 2.0), Vec2::new(10.0, 12.0));
                        painter.rect_filled(m_rect, 2.0, m_col);
                        painter.text(
                            Pos2::new(mx + 7.0, ruler_rect.min.y + 12.0),
                            egui::Align2::LEFT_TOP,
                            &marker.name,
                            egui::FontId::proportional(9.5),
                            m_col,
                        );
                        let m_resp = ui.interact(m_rect, ui.id().with(&marker.id), Sense::click());
                        if m_resp.double_clicked() {
                            self.editing_marker_id = Some(marker.id.clone());
                            self.marker_rename_buf = marker.name.clone();
                        }
                        m_resp.context_menu(|ui| {
                            if ui.button("Jump to Marker").clicked() {
                                actions.push(TimelineAction::PlayheadScrubbed(marker.time_us));
                                ui.close_menu();
                            }
                            if ui.button("Rename Marker...").clicked() {
                                self.editing_marker_id = Some(marker.id.clone());
                                self.marker_rename_buf = marker.name.clone();
                                ui.close_menu();
                            }
                            if ui.button("Delete Marker").clicked() {
                                actions.push(TimelineAction::DeleteMarker {
                                    marker_id: marker.id.clone(),
                                });
                                ui.close_menu();
                            }
                        });
                    }
                }
                if let Some(ref edit_mid) = self.editing_marker_id.clone() {
                    let mut close_edit = false;
                    egui::Window::new("Rename Marker")
                        .collapsible(false)
                        .resizable(false)
                        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                        .show(ui.ctx(), |ui| {
                            ui.text_edit_singleline(&mut self.marker_rename_buf);
                            ui.horizontal(|ui| {
                                if ui.button("OK").clicked() {
                                    actions.push(TimelineAction::RenameMarker {
                                        marker_id: edit_mid.clone(),
                                        name: self.marker_rename_buf.clone(),
                                    });
                                    close_edit = true;
                                }
                                if ui.button("Cancel").clicked() {
                                    close_edit = true;
                                }
                            });
                        });
                    if close_edit {
                        self.editing_marker_id = None;
                    }
                }

                // Compute track vertical bounds & draw lanes + clips (synced with scroll_y & clipped)
                let lanes_painter = ui.painter_at(lanes_rect);
                let mut track_y_ranges: Vec<(usize, f32, f32)> = Vec::new();
                let mut cur_y = lanes_rect.min.y - self.scroll_y;

                // Collect clip hit geometry for pointer handling
                struct ClipRectInfo {
                    track_idx: usize,
                    clip_id: String,
                    start_us: i64,
                    dur_us: i64,
                    rect: Rect,
                }
                let mut clip_rects = Vec::new();

                for (ti, track) in project.tracks.iter().enumerate() {
                    let th = track_heights[ti];
                    let row_top = cur_y;
                    let row_bot = cur_y + th;
                    track_y_ranges.push((ti, row_top, row_bot));

                    if row_bot >= lanes_rect.min.y && row_top <= lanes_rect.max.y {
                        // Subtle alternating lane background + bottom separator for 4px track gap
                        lanes_painter.rect_filled(
                            Rect::from_min_max(
                                Pos2::new(lanes_rect.min.x, row_top),
                                Pos2::new(lanes_rect.max.x, row_bot),
                            ),
                            0.0,
                            if ti % 2 == 0 {
                                Color32::from_rgb(0x16, 0x18, 0x1D)
                            } else {
                                Color32::from_rgb(0x13, 0x15, 0x19)
                            },
                        );
                        lanes_painter.line_segment(
                            [Pos2::new(rect.min.x, row_bot), Pos2::new(rect.max.x, row_bot)],
                            Stroke::new(1.0_f32, Color32::from_rgb(0x22, 0x25, 0x2C)),
                        );

                        let base_fill = match track.kind {
                            TrackKind::Video => Color32::from_rgb(0x3D, 0x5A, 0x80),
                            TrackKind::Audio => Color32::from_rgb(0x2F, 0x6F, 0x5E),
                            TrackKind::Text => Color32::from_rgb(0x8A, 0x5C, 0xF5),
                            TrackKind::Sticker => Color32::from_rgb(0xC2, 0x55, 0x4F),
                            TrackKind::Adjustment => Color32::from_rgb(0xB8, 0x7A, 0x28),
                        };
                        let clip_fill = if track.muted || track.hidden {
                            base_fill.gamma_multiply(0.55)
                        } else {
                            base_fill
                        };

                        for clip in &track.clips {
                            let x0 = rect.min.x + ((clip.timeline_start_us as f32 / 1_000_000.0) * pps) - self.scroll_x;
                            let w = ((clip.duration_us as f32 / 1_000_000.0) * pps).max(6.0);
                            let c_rect = Rect::from_min_size(Pos2::new(x0, row_top + 4.0), Vec2::new(w, (th - 8.0).max(8.0)));
                            let hit_clipped = c_rect.intersect(lanes_rect);
                            if hit_clipped.height() > 1.0 && hit_clipped.width() > 1.0 {
                                clip_rects.push(ClipRectInfo {
                                    track_idx: ti,
                                    clip_id: clip.id.clone(),
                                    start_us: clip.timeline_start_us,
                                    dur_us: clip.duration_us,
                                    rect: hit_clipped,
                                });
                            }

                            if c_rect.max.x >= rect.min.x && c_rect.min.x <= rect.max.x {
                                let clipped = hit_clipped;
                                if clipped.height() > 1.0 && clipped.width() > 1.0 {
                                    lanes_painter.rect_filled(clipped, 4.0, clip_fill);

                                    // Draw waveform bars on expanded audio / video-with-audio clips
                                    if !track.collapsed {
                                        if let Some(ref aid) = clip.asset_id {
                                            if let Some(peaks) = waveform_cache.get(aid) {
                                                draw_clip_waveform(&lanes_painter, clipped, peaks);
                                            }
                                        }
                                    }

                                    let is_sel = selected_clip_id == Some(clip.id.as_str()) || clip.is_selected;
                                    let border = if is_sel {
                                        Stroke::new(2.0_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D))
                                    } else {
                                        Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37))
                                    };
                                    lanes_painter.rect_stroke(clipped, 4.0, border);

                                    // Trim edge indicators if selected
                                    if is_sel && clipped.width() > 20.0 {
                                        lanes_painter.rect_filled(
                                            Rect::from_min_size(clipped.min, Vec2::new(4.0, clipped.height())),
                                            1.0,
                                            Color32::from_rgb(0xF2, 0xA0, 0x3D),
                                        );
                                        lanes_painter.rect_filled(
                                            Rect::from_min_size(Pos2::new(clipped.max.x - 4.0, clipped.min.y), Vec2::new(4.0, clipped.height())),
                                            1.0,
                                            Color32::from_rgb(0xF2, 0xA0, 0x3D),
                                        );
                                    }

                                    let label = if let Some(ref txt) = clip.text {
                                        txt.blocks.first().map(|b| b.text.clone()).unwrap_or_else(|| "Text".to_string())
                                    } else if let Some(ref st) = clip.sticker {
                                        st.sticker_id.clone()
                                    } else if let Some(ref aid) = clip.asset_id {
                                        project.media.iter().find(|a| &a.id == aid).map(|a| a.display_name()).unwrap_or_else(|| "Clip".to_string())
                                    } else {
                                        "Clip".to_string()
                                    };
                                    let speed_tag = match clip.speed.mode {
                                        crate::project::model::SpeedMode::Constant { rate } if (rate - 1.0).abs() > 0.02 => {
                                            format!(" [{:.2}x]", rate)
                                        }
                                        _ => String::new(),
                                    };
                                    lanes_painter.text(
                                        Pos2::new(clipped.min.x + 6.0, clipped.min.y + 4.0),
                                        egui::Align2::LEFT_TOP,
                                        format!("{}{}", label, speed_tag),
                                        egui::FontId::proportional(11.0),
                                        Color32::WHITE,
                                    );
                                }
                            }
                        }
                    }
                    cur_y += th + TRACK_ROW_GAP;
                }

                // Pointer Interactions (Ruler Scrub, Zoom Tool, Blade Split, Clip Select/Drag/Trim/Slip/Slide)
                let (shift_down, alt_down, ctrl_down) = ui.input(|i| {
                    (i.modifiers.shift, i.modifiers.alt, i.modifiers.command || i.modifiers.ctrl)
                });

                if self.toolbar.current_tool == EditTool::Zoom && response.hovered() {
                    if let Some(hover_pos) = response.hover_pos() {
                        if lanes_rect.contains(hover_pos) {
                            ui.ctx().set_cursor_icon(if alt_down {
                                egui::CursorIcon::ZoomOut
                            } else {
                                egui::CursorIcon::ZoomIn
                            });
                        }
                    }
                }

                if response.clicked() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let pointer_us = (((pos.x - rect.min.x + self.scroll_x) / pps).max(0.0) * 1_000_000.0) as i64;
                        if ruler_rect.contains(pos) {
                            // Jump to marker if clicking near marker
                            let mut snapped_marker = None;
                            for m in &project.markers {
                                if (m.time_us - pointer_us).abs() < SnapEngine::threshold_for_zoom(8.0, pps) {
                                    snapped_marker = Some(m.time_us);
                                    break;
                                }
                            }
                            let target_t = snapped_marker.unwrap_or(pointer_us);
                            self.playhead_us = target_t;
                            actions.push(TimelineAction::PlayheadScrubbed(target_t));
                        } else if self.toolbar.current_tool == EditTool::Zoom {
                            let rel_x = (pos.x - rect.min.x).max(0.0);
                            let old_pps = self.toolbar.zoom_level.max(5.0);
                            let factor = if alt_down { 1.0 / 1.35 } else { 1.35 };
                            let new_pps = (old_pps * factor).clamp(5.0, 400.0);
                            let sec_at_click = (rel_x + self.scroll_x) / old_pps;
                            self.toolbar.zoom_level = new_pps;
                            self.scroll_x = (sec_at_click * new_pps - rel_x).max(0.0);
                        } else if let Some(hit) = clip_rects.iter().find(|cr| cr.rect.contains(pos)) {
                            if self.toolbar.current_tool == EditTool::Blade {
                                actions.push(TimelineAction::BladeSplit {
                                    clip_id: hit.clip_id.clone(),
                                    time_us: pointer_us,
                                });
                            } else {
                                actions.push(TimelineAction::SelectClip(Some(hit.clip_id.clone())));
                            }
                        } else {
                            actions.push(TimelineAction::SelectClip(None));
                            self.playhead_us = pointer_us;
                            actions.push(TimelineAction::PlayheadScrubbed(pointer_us));
                        }
                    }
                }

                // Start drag on clip or ruler
                if response.drag_started() && self.toolbar.current_tool != EditTool::Zoom {
                    if let Some(pos) = response.interact_pointer_pos() {
                        if !ruler_rect.contains(pos) {
                            if let Some(hit) = clip_rects.iter().find(|cr| cr.rect.contains(pos)) {
                                actions.push(TimelineAction::SelectClip(Some(hit.clip_id.clone())));
                                let edge_margin = 8.0f32.min(hit.rect.width() * 0.25);
                                let mode = match self.toolbar.current_tool {
                                    EditTool::Slip => ClipDragMode::Slip,
                                    EditTool::Slide => ClipDragMode::Slide,
                                    _ => {
                                        if pos.x <= hit.rect.min.x + edge_margin {
                                            ClipDragMode::TrimHead
                                        } else if pos.x >= hit.rect.max.x - edge_margin {
                                            if alt_down {
                                                ClipDragMode::RetimeTail
                                            } else {
                                                ClipDragMode::TrimTail
                                            }
                                        } else {
                                            ClipDragMode::Move
                                        }
                                    }
                                };

                                if mode == ClipDragMode::Move && ctrl_down {
                                    let target_ti = track_y_ranges
                                        .iter()
                                        .find(|(_, y0, y1)| pos.y >= *y0 && pos.y <= *y1)
                                        .map(|(ti, _, _)| *ti)
                                        .unwrap_or(hit.track_idx);
                                    actions.push(TimelineAction::DuplicateClipAt {
                                        clip_id: hit.clip_id.clone(),
                                        target_track_idx: target_ti,
                                        new_start_us: hit.start_us + hit.dur_us,
                                    });
                                } else {
                                    self.active_drag = Some(ActiveClipDrag {
                                        clip_id: hit.clip_id.clone(),
                                        mode,
                                        initial_pointer_x: pos.x,
                                        initial_start_us: hit.start_us,
                                        initial_duration_us: hit.dur_us,
                                        last_applied_delta_us: 0,
                                        undo_pushed: false,
                                    });
                                }
                            }
                        }
                    }
                }

                if response.dragged() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        if let Some(mut drag) = self.active_drag.take() {
                            if !drag.undo_pushed {
                                actions.push(TimelineAction::BeginClipEditUndo);
                                drag.undo_pushed = true;
                            }

                            let dx = pos.x - drag.initial_pointer_x;
                            let raw_delta_us = ((dx / pps) * 1_000_000.0) as i64;
                            let step_delta = raw_delta_us - drag.last_applied_delta_us;

                            let snap_thresh = SnapEngine::threshold_for_zoom(10.0, pps);
                            let snap_pts = if self.toolbar.snapping_enabled && !shift_down {
                                self.snap_engine.collect_snap_points(project, self.playhead_us, Some(&drag.clip_id))
                            } else {
                                Vec::new()
                            };

                            match drag.mode {
                                ClipDragMode::Move => {
                                    let mut target_start = (drag.initial_start_us + raw_delta_us).max(0);
                                    if !snap_pts.is_empty() {
                                        if let Some(sp) = self.snap_engine.find_snap_point_with_threshold(target_start, &snap_pts, snap_thresh) {
                                            target_start = sp;
                                            self.active_snap_us = Some(sp);
                                        } else {
                                            let end_guess = target_start + drag.initial_duration_us;
                                            if let Some(sp) = self.snap_engine.find_snap_point_with_threshold(end_guess, &snap_pts, snap_thresh) {
                                                target_start = (sp - drag.initial_duration_us).max(0);
                                                self.active_snap_us = Some(sp);
                                            }
                                        }
                                    }
                                    let target_ti = track_y_ranges
                                        .iter()
                                        .find(|(_, y0, y1)| pos.y >= *y0 && pos.y <= *y1)
                                        .map(|(ti, _, _)| *ti)
                                        .unwrap_or(0);
                                    actions.push(TimelineAction::MoveClip {
                                        clip_id: drag.clip_id.clone(),
                                        target_track_idx: target_ti,
                                        new_start_us: target_start,
                                        overwrite: self.toolbar.overwrite_mode ^ alt_down,
                                    });
                                }
                                ClipDragMode::TrimHead => {
                                    let mut target_start = (drag.initial_start_us + raw_delta_us).max(0);
                                    if let Some(sp) = self.snap_engine.find_snap_point_with_threshold(target_start, &snap_pts, snap_thresh) {
                                        target_start = sp;
                                        self.active_snap_us = Some(sp);
                                    }
                                    actions.push(TimelineAction::TrimClipHead {
                                        clip_id: drag.clip_id.clone(),
                                        new_start_us: target_start,
                                        ripple: self.toolbar.ripple_mode || shift_down,
                                    });
                                }
                                ClipDragMode::TrimTail => {
                                    let mut target_end = (drag.initial_start_us + drag.initial_duration_us + raw_delta_us).max(100_000);
                                    if let Some(sp) = self.snap_engine.find_snap_point_with_threshold(target_end, &snap_pts, snap_thresh) {
                                        target_end = sp;
                                        self.active_snap_us = Some(sp);
                                    }
                                    actions.push(TimelineAction::TrimClipTail {
                                        clip_id: drag.clip_id.clone(),
                                        new_end_us: target_end,
                                        ripple: self.toolbar.ripple_mode || shift_down,
                                    });
                                }
                                ClipDragMode::RetimeTail => {
                                    let target_end = (drag.initial_start_us + drag.initial_duration_us + raw_delta_us).max(drag.initial_start_us + 100_000);
                                    actions.push(TimelineAction::RetimeClipTail {
                                        clip_id: drag.clip_id.clone(),
                                        new_end_us: target_end,
                                    });
                                }
                                ClipDragMode::Slip => {
                                    if step_delta != 0 {
                                        actions.push(TimelineAction::SlipClip {
                                            clip_id: drag.clip_id.clone(),
                                            delta_us: step_delta,
                                        });
                                        drag.last_applied_delta_us = raw_delta_us;
                                    }
                                }
                                ClipDragMode::Slide => {
                                    if step_delta != 0 {
                                        actions.push(TimelineAction::SlideClip {
                                            clip_id: drag.clip_id.clone(),
                                            delta_us: step_delta,
                                        });
                                        drag.last_applied_delta_us = raw_delta_us;
                                    }
                                }
                            }
                            self.active_drag = Some(drag);
                        } else {
                            // Dragging on ruler or empty area scrubs playhead
                            let rel_x = pos.x - rect.min.x + self.scroll_x;
                            let sec = (rel_x / pps).max(0.0);
                            let t_us = (sec * 1_000_000.0) as i64;
                            self.playhead_us = t_us;
                            actions.push(TimelineAction::PlayheadScrubbed(t_us));
                        }
                    }
                }

                if response.drag_stopped() {
                    self.active_drag = None;
                }

                // Active Snap vertical guide line
                if let Some(snap_us) = self.active_snap_us {
                    let sx = rect.min.x + ((snap_us as f32 / 1_000_000.0) * pps) - self.scroll_x;
                    if sx >= rect.min.x && sx <= rect.max.x {
                        painter.line_segment(
                            [Pos2::new(sx, rect.min.y), Pos2::new(sx, rect.max.y)],
                            Stroke::new(1.5_f32, Color32::from_rgb(0xFF, 0xB4, 0x5C)),
                        );
                    }
                }

                // Playhead vertical line (2px wide, full timeline height) & top triangle handle
                let playhead_x = rect.min.x + ((self.playhead_us as f32 / 1_000_000.0) * pps) - self.scroll_x;
                if playhead_x >= rect.min.x && playhead_x <= rect.max.x {
                    let ph_painter = ui.painter_at(rect);
                    ph_painter.line_segment(
                        [Pos2::new(playhead_x, rect.min.y), Pos2::new(playhead_x, rect.max.y)],
                        Stroke::new(2.0_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                    );

                    let handle_w = 7.0;
                    let handle_h = 11.0;
                    let pts = [
                        Pos2::new(playhead_x - handle_w, rect.min.y),
                        Pos2::new(playhead_x + handle_w, rect.min.y),
                        Pos2::new(playhead_x, rect.min.y + handle_h),
                    ];
                    ph_painter.add(egui::Shape::convex_polygon(
                        pts.to_vec(),
                        Color32::from_rgb(0xF2, 0xA0, 0x3D),
                        Stroke::NONE,
                    ));

                    let handle_hit = Rect::from_min_max(
                        Pos2::new(playhead_x - 10.0, ruler_rect.min.y),
                        Pos2::new(playhead_x + 10.0, ruler_rect.max.y),
                    );
                    if ui.rect_contains_pointer(handle_hit) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    }
                }

                // Right-click context menu on Clip or Empty Timeline area
                if response.secondary_clicked() {
                    if let Some(pos) = response
                        .interact_pointer_pos()
                        .or_else(|| ui.input(|i| i.pointer.interact_pos()))
                    {
                        let click_us =
                            (((pos.x - rect.min.x + self.scroll_x) / pps).max(0.0) * 1_000_000.0)
                                as i64;
                        let click_track_idx = track_y_ranges
                            .iter()
                            .find(|(_, y0, y1)| pos.y >= *y0 && pos.y <= *y1)
                            .map(|(ti, _, _)| *ti)
                            .unwrap_or(0);
                        if let Some(hit) = clip_rects.iter().find(|cr| cr.rect.contains(pos)) {
                            actions.push(TimelineAction::SelectClip(Some(hit.clip_id.clone())));
                            self.ctx_menu_target = Some(TimelineContextTarget::Clip {
                                clip_id: hit.clip_id.clone(),
                                track_idx: hit.track_idx,
                                time_us: click_us,
                            });
                        } else {
                            self.ctx_menu_target = Some(TimelineContextTarget::Empty {
                                track_idx: click_track_idx,
                                time_us: click_us,
                            });
                        }
                    }
                }

                if let Some(target) = self.ctx_menu_target.clone() {
                    response.context_menu(|ui| {
                        style_context_menu(ui);
                        ui.set_min_width(185.0);
                        match target {
                            TimelineContextTarget::Clip {
                                clip_id,
                                track_idx,
                                time_us,
                            } => {
                                if ui.button("Split at Playhead (S)").clicked() {
                                    actions.push(TimelineAction::SplitClipAtTime {
                                        clip_id: clip_id.clone(),
                                        time_us,
                                    });
                                    ui.close_menu();
                                }
                                if ui.button("Ripple Delete (Del)").clicked() {
                                    actions.push(TimelineAction::DeleteClip {
                                        clip_id: clip_id.clone(),
                                        ripple: true,
                                    });
                                    ui.close_menu();
                                }
                                if ui.button("Lift Delete (Alt+Del)").clicked() {
                                    actions.push(TimelineAction::DeleteClip {
                                        clip_id: clip_id.clone(),
                                        ripple: false,
                                    });
                                    ui.close_menu();
                                }
                                if ui.button("Duplicate (Ctrl+D)").clicked() {
                                    actions.push(TimelineAction::DuplicateClip {
                                        clip_id: clip_id.clone(),
                                    });
                                    ui.close_menu();
                                }
                                ui.menu_button("Speed", |ui| {
                                    style_context_menu(ui);
                                    if ui.button("Constant (0.5x)").clicked() {
                                        actions.push(TimelineAction::SetClipSpeedConstant {
                                            clip_id: clip_id.clone(),
                                            rate: 0.5,
                                        });
                                        ui.close_menu();
                                    }
                                    if ui.button("Constant (1.0x)").clicked() {
                                        actions.push(TimelineAction::SetClipSpeedConstant {
                                            clip_id: clip_id.clone(),
                                            rate: 1.0,
                                        });
                                        ui.close_menu();
                                    }
                                    if ui.button("Constant (2.0x)").clicked() {
                                        actions.push(TimelineAction::SetClipSpeedConstant {
                                            clip_id: clip_id.clone(),
                                            rate: 2.0,
                                        });
                                        ui.close_menu();
                                    }
                                    ui.separator();
                                    if ui.button("Curve (Montage Ramp)").clicked() {
                                        actions.push(TimelineAction::SetClipSpeedCurve {
                                            clip_id: clip_id.clone(),
                                        });
                                        ui.close_menu();
                                    }
                                    if ui.button("Freeze Frame").clicked() {
                                        actions.push(TimelineAction::InsertFreezeFrame {
                                            clip_id: clip_id.clone(),
                                        });
                                        ui.close_menu();
                                    }
                                    if ui.button("Reverse").clicked() {
                                        actions.push(TimelineAction::ToggleClipReverse {
                                            clip_id: clip_id.clone(),
                                        });
                                        ui.close_menu();
                                    }
                                });
                                ui.separator();
                                if ui.button("Copy").clicked() {
                                    actions.push(TimelineAction::CopyClip {
                                        clip_id: clip_id.clone(),
                                    });
                                    ui.close_menu();
                                }
                                if ui
                                    .add_enabled(self.has_clipboard, egui::Button::new("Paste"))
                                    .clicked()
                                {
                                    actions.push(TimelineAction::PasteClipAt {
                                        track_idx,
                                        time_us,
                                    });
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("Replace Media...").clicked() {
                                    actions.push(TimelineAction::ReplaceClipMedia {
                                        clip_id: clip_id.clone(),
                                    });
                                    ui.close_menu();
                                }
                                if ui.button("Detach Audio").clicked() {
                                    actions.push(TimelineAction::DetachClipAudio {
                                        clip_id: clip_id.clone(),
                                    });
                                    ui.close_menu();
                                }
                                if ui.button("Add to Favorites").clicked() {
                                    actions.push(TimelineAction::AddClipToFavorites {
                                        clip_id: clip_id.clone(),
                                    });
                                    ui.close_menu();
                                }
                            }
                            TimelineContextTarget::Empty { track_idx, time_us } => {
                                if ui
                                    .add_enabled(self.has_clipboard, egui::Button::new("Paste"))
                                    .clicked()
                                {
                                    actions.push(TimelineAction::PasteClipAt {
                                        track_idx,
                                        time_us,
                                    });
                                    ui.close_menu();
                                }
                                ui.menu_button("Add Track", |ui| {
                                    style_context_menu(ui);
                                    if ui.button("Video Track").clicked() {
                                        actions.push(TimelineAction::Toolbar(
                                            ToolbarAction::AddTrack(TrackKind::Video),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui.button("Audio Track").clicked() {
                                        actions.push(TimelineAction::Toolbar(
                                            ToolbarAction::AddTrack(TrackKind::Audio),
                                        ));
                                        ui.close_menu();
                                    }
                                    if ui.button("Text Track").clicked() {
                                        actions.push(TimelineAction::Toolbar(
                                            ToolbarAction::AddTrack(TrackKind::Text),
                                        ));
                                        ui.close_menu();
                                    }
                                });
                                if ui.button("Insert Marker (M)").clicked() {
                                    actions.push(TimelineAction::InsertMarkerAt { time_us });
                                    ui.close_menu();
                                }
                                if ui.button("Select All (Ctrl+A)").clicked() {
                                    actions.push(TimelineAction::SelectAllClips);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button("Zoom to Fit").clicked() {
                                    let proj_dur = project
                                        .tracks
                                        .iter()
                                        .flat_map(|t| t.clips.iter())
                                        .map(|c| c.timeline_start_us + c.duration_us)
                                        .max()
                                        .unwrap_or(10_000_000)
                                        .max(2_000_000);
                                    let avail = (rect.width() - 20.0).max(200.0);
                                    self.toolbar.zoom_level =
                                        (avail / (proj_dur as f32 / 1_000_000.0)).clamp(5.0, 400.0);
                                    self.scroll_x = 0.0;
                                    ui.close_menu();
                                }
                            }
                        }
                    });
                }
            });
        });

        actions
    }
}

fn draw_clip_waveform(painter: &egui::Painter, rect: Rect, peaks: &[[f32; 2]]) {
    if peaks.is_empty() || rect.width() < 4.0 {
        return;
    }
    let mid_y = rect.center().y;
    let half_h = (rect.height() * 0.36).max(3.0);
    let step = (peaks.len() as f32 / rect.width().max(1.0)).max(1.0);
    let mut x = rect.min.x;
    let mut idx_f = 0.0f32;
    let col = Color32::from_rgba_unmultiplied(232, 234, 237, 110);
    while x < rect.max.x && (idx_f as usize) < peaks.len() {
        let [min_v, max_v] = peaks[idx_f as usize];
        let amp = max_v.abs().max(min_v.abs()).clamp(0.02, 1.0);
        painter.line_segment(
            [Pos2::new(x, mid_y - amp * half_h), Pos2::new(x, mid_y + amp * half_h)],
            Stroke::new(1.0_f32, col),
        );
        x += 2.0;
        idx_f += step * 2.0;
    }
}
