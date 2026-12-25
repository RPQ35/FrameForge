use crate::effects::{
    evaluate_speed_rate, parse_audio_fx_from_clip, speed_curve_preset, write_audio_fx_to_clip,
    AudioEq3Band, EffectRegistry, EqPreset, MaskShapeKind, TransitionRegistry, VoiceChangerPreset,
};
use crate::playback::engine::{
    parse_chroma_key_from_effect, parse_color_grade_from_effect, parse_mask_from_effect,
    write_color_grade_to_effect,
};
use crate::project::model::{
    BlendMode, CaptionSegment, Clip, Easing, EffectInstance, FreezeFrame, Project, PropertyId,
    PropertyValue, SpeedMode, SpeedPoint, TextAnimation, TextBlock, Transform, TransitionSpec,
};
use crate::render::{
    apply_animation_preset, entrance_animation_presets, eval_float_keyframe, evaluate_keyframes,
    exit_animation_presets, remove_keyframe_near, upsert_float_keyframe, ColorGradeSpec,
    HSL_BAND_NAMES,
};
use egui::{Color32, Pos2, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InspectorTab {
    Transform,
    Speed,
    Animation,
    Color,
    Effects,
    Mask,
    Audio,
    Text,
}

#[derive(Clone, Debug)]
pub enum InspectorAction {
    JumpPlayheadUs(i64),
    PushUndo,
    ProjectMutated,
    ActivateEyedropper,
    InsertFreezeFrame,
    RenderReverseClip { clip_id: String },
    NormalizeClipAudio { clip_id: String },
    ExtractClipAudio { clip_id: String },
    DetectClipBeats { clip_id: String },
    ToggleVoiceoverRecord,
    GenerateTtsForClip { clip_id: String, voice: String, rate: i32 },
    ImportSrtCaptions,
    ExportSrtCaptions,
    ImportAssCaptions,
    ExportAssCaptions,
    GenerateAutoCaptions,
    OpenAiModelsDialog,
    SetBrushRefine {
        mode: crate::ui::panels::preview::BrushRefineMode,
        radius: f32,
    },
    ClearCutoutBrushMask {
        clip_id: String,
    },
    RunMotionTrack {
        clip_id: String,
        norm_roi: [f32; 4],
    },
    AttachClipToLastTrack {
        clip_id: String,
        invert: bool,
    },
    StabilizeClip {
        clip_id: String,
        smoothness: u32,
    },
    ApplyAutoReframe {
        clip_id: String,
        aspect: crate::ai::ReframeAspect,
        center_x: f32,
        follow_track: bool,
    },
}

pub struct InspectorPanel {
    pub current_tab: InspectorTab,
    pub link_scale: bool,
    pub selected_kf_property: PropertyId,
    pub anim_duration_sec: f32,
    pub selected_hsl_band: usize,
    pub selected_speed_point: Option<usize>,
    pub voiceover_recording: bool,
    pub voiceover_peak: f32,
    pub available_fonts: Vec<String>,
    pub sapi_voices: Vec<String>,
    pub voices_loaded: bool,
    pub selected_tts_voice: String,
    pub tts_rate: i32,
    pub selected_text_block: usize,
    pub caption_style_template: TextBlock,
    pub track_roi: [f32; 4],
    pub stab_smoothness: u32,
    pub reframe_aspect: crate::ai::ReframeAspect,
    pub reframe_center_x: f32,
    pub reframe_follow_track: bool,
    pub last_tracked_points: Vec<crate::ai::TrackedPoint>,
    pub brush_mode: crate::ui::panels::preview::BrushRefineMode,
    pub brush_radius: f32,
}

impl Default for InspectorPanel {
    fn default() -> Self {
        let cap_tpl = TextBlock {
            font_id: "NotoSans".to_string(),
            size: 42.0,
            background_color: Some([0.05, 0.06, 0.08, 0.78]),
            background_radius: 8.0,
            background_padding: 12.0,
            ..Default::default()
        };

        Self {
            current_tab: InspectorTab::Transform,
            link_scale: true,
            selected_kf_property: PropertyId::Opacity,
            anim_duration_sec: 0.6,
            selected_hsl_band: 0,
            selected_speed_point: None,
            voiceover_recording: false,
            voiceover_peak: 0.0,
            available_fonts: crate::text::FontCache::new().available_font_ids(),
            sapi_voices: vec!["Default System Voice".to_string()],
            voices_loaded: false,
            selected_tts_voice: "Default System Voice".to_string(),
            tts_rate: 0,
            selected_text_block: 0,
            caption_style_template: cap_tpl,
            track_roi: [0.5, 0.5, 0.20, 0.20],
            stab_smoothness: 12,
            reframe_aspect: crate::ai::ReframeAspect::Vertical9_16,
            reframe_center_x: 0.5,
            reframe_follow_track: false,
            last_tracked_points: Vec::new(),
            brush_mode: crate::ui::panels::preview::BrushRefineMode::Off,
            brush_radius: 0.06,
        }
    }
}

impl InspectorPanel {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        project: &mut Project,
        selected_clip_id: Option<&str>,
        playhead_us: i64,
        histogram: &([u32; 64], [u32; 64], [u32; 64], [u32; 64]),
    ) -> Vec<InspectorAction> {
        let mut actions = Vec::new();
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.current_tab, InspectorTab::Transform, "Transform");
                ui.selectable_value(&mut self.current_tab, InspectorTab::Speed, "Speed");
                ui.selectable_value(&mut self.current_tab, InspectorTab::Animation, "Animation");
                ui.selectable_value(&mut self.current_tab, InspectorTab::Color, "Color");
                ui.selectable_value(&mut self.current_tab, InspectorTab::Effects, "Effects");
                ui.selectable_value(&mut self.current_tab, InspectorTab::Mask, "Mask");
                ui.selectable_value(&mut self.current_tab, InspectorTab::Audio, "Audio");
                ui.selectable_value(&mut self.current_tab, InspectorTab::Text, "Text");
            });

            ui.separator();

            let clip_loc = selected_clip_id.and_then(|cid| {
                project
                    .tracks
                    .iter()
                    .enumerate()
                    .find_map(|(ti, t)| t.clips.iter().position(|c| c.id == cid).map(|ci| (ti, ci)))
            });

            egui::ScrollArea::vertical()
                .id_source(("inspector_scroll", self.current_tab))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                match self.current_tab {
                    InspectorTab::Transform => {
                        if let Some((ti, ci)) = clip_loc {
                            let clip = &mut project.tracks[ti].clips[ci];
                            self.show_transform_tab(ui, clip, playhead_us, &mut actions);
                        } else {
                            ui.label(
                                RichText::new("Select a clip on the timeline to inspect Transform & Keyframes.")
                                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                            );
                        }
                    }
                    InspectorTab::Animation => {
                        if let Some((ti, ci)) = clip_loc {
                            let clip = &mut project.tracks[ti].clips[ci];
                            self.show_animation_tab(ui, clip, &mut actions);
                        } else {
                            ui.label(
                                RichText::new("Select a clip on the timeline to apply Entrance/Exit animations.")
                                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                            );
                        }
                    }
                    InspectorTab::Speed => {
                        if let Some((ti, ci)) = clip_loc {
                            let clip = &mut project.tracks[ti].clips[ci];
                            self.show_speed_tab(ui, clip, playhead_us, &mut actions);
                        } else {
                            ui.label(
                                RichText::new("Select a clip on the timeline to edit Speed, Curves, Freeze Frame, or Reverse.")
                                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                            );
                        }
                    }
                    InspectorTab::Color => {
                        draw_histogram_scope(ui, histogram);
                        ui.separator();
                        if let Some((ti, ci)) = clip_loc {
                            let clip = &mut project.tracks[ti].clips[ci];
                            self.show_color_tab(ui, clip, &mut actions);
                        } else {
                            ui.label(
                                RichText::new("Select a video, image, or adjustment clip to grade color.")
                                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                            );
                        }
                    }
                    InspectorTab::Effects => {
                        if let Some((ti, ci)) = clip_loc {
                            let clip = &mut project.tracks[ti].clips[ci];
                            self.show_effects_tab(ui, clip, &mut actions);
                        } else {
                            ui.label("Select a clip to edit its effects and transitions.");
                        }
                    }
                    InspectorTab::Mask => {
                        if let Some((ti, ci)) = clip_loc {
                            let clip = &mut project.tracks[ti].clips[ci];
                            self.show_mask_chroma_tab(ui, clip, &mut actions);
                        } else {
                            ui.label("Select a clip to configure Masks and Chroma Key.");
                        }
                    }
                    InspectorTab::Audio => {
                        self.show_voiceover_box(ui, &mut actions);
                        ui.separator();
                        if let Some((ti, ci)) = clip_loc {
                            let clip = &mut project.tracks[ti].clips[ci];
                            self.show_audio_tab(ui, clip, playhead_us, &mut actions);
                        } else {
                            ui.label(
                                RichText::new("Select an audio or video clip to edit Volume, EQ, Denoise, Pitch, Reverb, or Beats.")
                                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                            );
                        }
                    }
                    InspectorTab::Text => {
                        self.show_text_and_captions_tab(
                            ui,
                            project,
                            clip_loc,
                            playhead_us,
                            &mut actions,
                        );
                    }
                }
            });
        });
        actions
    }

    fn show_speed_tab(
        &mut self,
        ui: &mut Ui,
        clip: &mut Clip,
        playhead_us: i64,
        actions: &mut Vec<InspectorAction>,
    ) {
        ui.heading("Speed & Retiming");
        ui.add_space(4.0);

        let is_curve = matches!(clip.speed.mode, SpeedMode::Curve { .. });
        ui.horizontal(|ui| {
            if ui.selectable_label(!is_curve, "Constant Speed").clicked() && is_curve {
                actions.push(InspectorAction::PushUndo);
                clip.speed.mode = SpeedMode::Constant { rate: 1.0 };
                actions.push(InspectorAction::ProjectMutated);
            }
            if ui.selectable_label(is_curve, "Speed Curve (Ramp)").clicked() && !is_curve {
                actions.push(InspectorAction::PushUndo);
                clip.speed.mode = SpeedMode::Curve {
                    points: speed_curve_preset("Hero Time"),
                };
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        ui.add_space(6.0);

        match &mut clip.speed.mode {
            SpeedMode::Constant { rate } => {
                let old_rate = *rate;
                ui.horizontal(|ui| {
                    ui.label("Rate:");
                    if ui
                        .add(egui::Slider::new(rate, 0.1..=10.0).logarithmic(true).suffix("x"))
                        .changed()
                    {
                        let src_span = (clip.source_out_us - clip.source_in_us).max(100_000);
                        clip.duration_us = ((src_span as f64) / (*rate as f64)).max(100_000.0) as i64;
                        actions.push(InspectorAction::ProjectMutated);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for preset_r in [0.25f32, 0.5, 1.0, 1.5, 2.0, 4.0] {
                        if ui.small_button(format!("{}x", preset_r)).clicked() {
                            actions.push(InspectorAction::PushUndo);
                            *rate = preset_r;
                            let src_span = (clip.source_out_us - clip.source_in_us).max(100_000);
                            clip.duration_us = ((src_span as f64) / (preset_r as f64)).max(100_000.0) as i64;
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    }
                });
                let _ = old_rate;
            }
            SpeedMode::Curve { points } => {
                ui.label(RichText::new("Curve Presets:").strong());
                ui.horizontal_wrapped(|ui| {
                    for p in ["Montage", "Hero Time", "Bullet", "Jump Cut", "Flash In", "Flash Out"] {
                        if ui.small_button(p).clicked() {
                            actions.push(InspectorAction::PushUndo);
                            *points = speed_curve_preset(p);
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    }
                });

                ui.add_space(4.0);
                let gw = (ui.available_width() - 8.0).max(160.0);
                let gh = 110.0;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(gw, gh), Sense::click_and_drag());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 4.0, Color32::from_rgb(0x14, 0x16, 0x1A));
                painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)));

                // 1.0x reference line
                let map_rate_to_y = |r: f32| -> f32 {
                    // log scale 0.1..10.0 -> 0..1
                    let norm = ((r.clamp(0.1, 10.0).ln() - 0.1f32.ln()) / (10.0f32.ln() - 0.1f32.ln())).clamp(0.0, 1.0);
                    rect.max.y - norm * rect.height()
                };
                let y_1x = map_rate_to_y(1.0);
                painter.line_segment(
                    [Pos2::new(rect.min.x, y_1x), Pos2::new(rect.max.x, y_1x)],
                    Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)),
                );

                // Plot interpolated curve
                let temp_spec = crate::project::model::SpeedSpec {
                    mode: SpeedMode::Curve { points: points.clone() },
                    reverse: false,
                    freeze_frames: Vec::new(),
                    preserve_pitch: true,
                };
                let samples = 48usize;
                let mut curve_pts = Vec::with_capacity(samples + 1);
                for i in 0..=samples {
                    let frac = i as f32 / samples as f32;
                    let r = evaluate_speed_rate(&temp_spec, frac);
                    curve_pts.push(Pos2::new(rect.min.x + frac * rect.width(), map_rate_to_y(r)));
                }
                for w in curve_pts.windows(2) {
                    painter.line_segment([w[0], w[1]], Stroke::new(2.0_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D)));
                }

                // Draw & drag control points
                for (pi, pt) in points.iter().enumerate() {
                    let px = rect.min.x + pt.time_ratio * rect.width();
                    let py = map_rate_to_y(pt.rate);
                    let col = if self.selected_speed_point == Some(pi) {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(0xFF, 0xB4, 0x5C)
                    };
                    painter.circle_filled(Pos2::new(px, py), 5.0, col);
                }

                if resp.drag_started() || resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let best = points
                            .iter()
                            .enumerate()
                            .min_by(|(_, a), (_, b)| {
                                let ax = rect.min.x + a.time_ratio * rect.width();
                                let ay = map_rate_to_y(a.rate);
                                let bx = rect.min.x + b.time_ratio * rect.width();
                                let by = map_rate_to_y(b.rate);
                                let da = (ax - pos.x).powi(2) + (ay - pos.y).powi(2);
                                let db = (bx - pos.x).powi(2) + (by - pos.y).powi(2);
                                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .map(|(i, _)| i);
                        self.selected_speed_point = best;
                    }
                }
                if resp.dragged() {
                    if let (Some(idx), Some(pos)) = (self.selected_speed_point, resp.interact_pointer_pos()) {
                        let pts_len = points.len();
                        let bounds = if idx > 0 && idx + 1 < pts_len {
                            Some((points[idx - 1].time_ratio + 0.02, points[idx + 1].time_ratio - 0.02))
                        } else {
                            None
                        };
                        if let Some(pt) = points.get_mut(idx) {
                            let y_norm = (1.0 - (pos.y - rect.min.y) / rect.height()).clamp(0.0, 1.0);
                            let rate = (0.1f32.ln() + y_norm * (10.0f32.ln() - 0.1f32.ln())).exp();
                            pt.rate = rate.clamp(0.1, 10.0);
                            if let Some((lo, hi)) = bounds {
                                pt.time_ratio = ((pos.x - rect.min.x) / rect.width()).clamp(lo, hi.max(lo));
                            }
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    }
                }
                ui.horizontal(|ui| {
                    if ui.small_button("+ Point").clicked() && points.len() < 12 {
                        actions.push(InspectorAction::PushUndo);
                        points.push(SpeedPoint { time_ratio: 0.5, rate: 1.5 });
                        points.sort_by(|a, b| a.time_ratio.partial_cmp(&b.time_ratio).unwrap_or(std::cmp::Ordering::Equal));
                        actions.push(InspectorAction::ProjectMutated);
                    }
                    if ui.small_button("Reset Curve").clicked() {
                        actions.push(InspectorAction::PushUndo);
                        *points = speed_curve_preset("Flat");
                        actions.push(InspectorAction::ProjectMutated);
                    }
                });
            }
        }

        ui.separator();
        if ui.checkbox(&mut clip.speed.preserve_pitch, "Preserve Pitch on Speed Change (rubato)").changed() {
            actions.push(InspectorAction::PushUndo);
            actions.push(InspectorAction::ProjectMutated);
        }

        ui.horizontal(|ui| {
            let mut rev = clip.speed.reverse;
            if ui.checkbox(&mut rev, "Reverse Playback").changed() {
                actions.push(InspectorAction::PushUndo);
                clip.speed.reverse = rev;
                actions.push(InspectorAction::ProjectMutated);
            }
            if ui.small_button("Render Reversed Media").clicked() {
                actions.push(InspectorAction::RenderReverseClip { clip_id: clip.id.clone() });
            }
        });

        ui.horizontal(|ui| {
            if ui.button("Insert 2s Freeze Frame at Playhead").clicked() {
                let rel_us = (playhead_us - clip.timeline_start_us).clamp(0, clip.duration_us.max(0));
                actions.push(InspectorAction::PushUndo);
                clip.speed.freeze_frames.push(FreezeFrame {
                    timeline_pos_us: rel_us,
                    duration_us: 2_000_000,
                });
                clip.duration_us += 2_000_000;
                actions.push(InspectorAction::InsertFreezeFrame);
                actions.push(InspectorAction::ProjectMutated);
            }
        });
    }

    fn show_voiceover_box(&mut self, ui: &mut Ui, actions: &mut Vec<InspectorAction>) {
        ui.heading("Voiceover Microphone Recorder");
        ui.horizontal(|ui| {
            let btn_txt = if self.voiceover_recording {
                RichText::new("Stop & Insert Recording").color(Color32::from_rgb(0xE5, 0x48, 0x4D)).strong()
            } else {
                RichText::new("Record Voiceover (Mic)").color(Color32::from_rgb(0xF2, 0xA0, 0x3D)).strong()
            };
            if ui.button(btn_txt).clicked() {
                actions.push(InspectorAction::ToggleVoiceoverRecord);
            }
            ui.add(egui::ProgressBar::new(self.voiceover_peak.clamp(0.0, 1.0)).desired_width(90.0).text("Mic"));
        });
    }

    fn show_audio_tab(
        &mut self,
        ui: &mut Ui,
        clip: &mut Clip,
        playhead_us: i64,
        actions: &mut Vec<InspectorAction>,
    ) {
        let rel_us = (playhead_us - clip.timeline_start_us).clamp(0, clip.duration_us.max(0));
        ui.heading("Clip Audio & DSP");
        let mut fx = parse_audio_fx_from_clip(clip);
        let mut changed = false;

        ui.horizontal(|ui| {
            if ui.checkbox(&mut fx.mute, "Mute Clip").changed() {
                changed = true;
            }
            if ui.small_button("Normalize (-1 dB)").clicked() {
                actions.push(InspectorAction::NormalizeClipAudio { clip_id: clip.id.clone() });
            }
        });

        // Volume dB + Keyframe diamond
        let mut kf_vol = eval_float_keyframe(&clip.keyframes, PropertyId::VolumeDb, rel_us, fx.volume_db);
        ui.horizontal(|ui| {
            ui.label("Volume (dB):");
            if ui.add(egui::Slider::new(&mut kf_vol, -60.0..=12.0).suffix(" dB")).changed() {
                fx.volume_db = kf_vol;
                if has_keyframes_for(clip, PropertyId::VolumeDb) {
                    upsert_float_keyframe(clip, PropertyId::VolumeDb, rel_us, kf_vol, Easing::Linear);
                }
                changed = true;
            }
            if keyframe_diamond_btn(ui, clip, PropertyId::VolumeDb, rel_us) {
                actions.push(InspectorAction::PushUndo);
                toggle_kf(clip, PropertyId::VolumeDb, rel_us, kf_vol);
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        ui.horizontal(|ui| {
            ui.label("Pan (L/R):");
            if ui.add(egui::Slider::new(&mut fx.pan, -1.0..=1.0)).changed() { changed = true; }
        });
        ui.horizontal(|ui| {
            ui.label("Fade In (s):");
            if ui.add(egui::Slider::new(&mut fx.fade_in_sec, 0.0..=5.0)).changed() { changed = true; }
        });
        ui.horizontal(|ui| {
            ui.label("Fade Out (s):");
            if ui.add(egui::Slider::new(&mut fx.fade_out_sec, 0.0..=5.0)).changed() { changed = true; }
        });

        ui.collapsing("Denoise & Reverb & Pitch", |ui| {
            ui.horizontal(|ui| {
                ui.label("Denoise:");
                if ui.add(egui::Slider::new(&mut fx.denoise_amount, 0.0..=1.0)).changed() { changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Pitch Shift:");
                if ui.add(egui::Slider::new(&mut fx.pitch_semitones, -12.0..=12.0).suffix(" st")).changed() { changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Reverb Mix:");
                if ui.add(egui::Slider::new(&mut fx.reverb_mix, 0.0..=1.0)).changed() { changed = true; }
            });
        });

        ui.collapsing("3-Band Equalizer", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (p, lbl) in [
                    (EqPreset::Flat, "Flat"),
                    (EqPreset::Voice, "Voice"),
                    (EqPreset::Music, "Music"),
                    (EqPreset::BassBoost, "Bass"),
                    (EqPreset::Telephone, "Phone"),
                ] {
                    if ui.small_button(lbl).clicked() {
                        fx.eq_preset = p;
                        fx.eq = AudioEq3Band::from_preset(p);
                        changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Low (dB):");
                if ui.add(egui::Slider::new(&mut fx.eq.low_gain_db, -18.0..=18.0)).changed() { changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Mid (dB):");
                if ui.add(egui::Slider::new(&mut fx.eq.mid_gain_db, -18.0..=18.0)).changed() { changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("High (dB):");
                if ui.add(egui::Slider::new(&mut fx.eq.high_gain_db, -18.0..=18.0)).changed() { changed = true; }
            });
        });

        ui.collapsing("Voice Changer", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (vc, lbl) in [
                    (VoiceChangerPreset::None, "Normal"),
                    (VoiceChangerPreset::Deep, "Deep"),
                    (VoiceChangerPreset::Chipmunk, "Chipmunk"),
                    (VoiceChangerPreset::Robot, "Robot"),
                    (VoiceChangerPreset::Radio, "Radio"),
                    (VoiceChangerPreset::Megaphone, "Megaphone"),
                ] {
                    if ui.selectable_label(fx.voice_changer == vc, lbl).clicked() {
                        fx.voice_changer = vc;
                        changed = true;
                    }
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Extract Audio Track").clicked() {
                actions.push(InspectorAction::ExtractClipAudio { clip_id: clip.id.clone() });
            }
            if ui.button("Detect Beat Markers").clicked() {
                actions.push(InspectorAction::DetectClipBeats { clip_id: clip.id.clone() });
            }
        });

        if changed {
            write_audio_fx_to_clip(clip, &fx);
            actions.push(InspectorAction::ProjectMutated);
        }
    }

    fn show_color_tab(&mut self, ui: &mut Ui, clip: &mut Clip, actions: &mut Vec<InspectorAction>) {
        ui.heading("Color Grading");
        let idx = ensure_special_effect(clip, "color_grade");
        let mut grade = parse_color_grade_from_effect(&clip.effects[idx]);
        let mut changed = false;

        let slider = |ui: &mut Ui, label: &str, val: &mut f32, min: f32, max: f32, changed: &mut bool| {
            ui.horizontal(|ui| {
                ui.label(label);
                if ui.add(egui::Slider::new(val, min..=max)).changed() {
                    *changed = true;
                }
            });
        };

        ui.collapsing("Light & Tone", |ui| {
            slider(ui, "Exposure:", &mut grade.exposure, -2.0, 2.0, &mut changed);
            slider(ui, "Brightness:", &mut grade.brightness, -1.0, 1.0, &mut changed);
            slider(ui, "Contrast:", &mut grade.contrast, -1.0, 1.0, &mut changed);
            slider(ui, "Highlights:", &mut grade.highlights, -1.0, 1.0, &mut changed);
            slider(ui, "Shadows:", &mut grade.shadows, -1.0, 1.0, &mut changed);
            slider(ui, "Whites:", &mut grade.whites, -1.0, 1.0, &mut changed);
            slider(ui, "Blacks:", &mut grade.blacks, -1.0, 1.0, &mut changed);
            slider(ui, "Fade:", &mut grade.fade, 0.0, 1.0, &mut changed);
        });

        ui.collapsing("Color & White Balance", |ui| {
            slider(ui, "Temperature:", &mut grade.temperature, -1.0, 1.0, &mut changed);
            slider(ui, "Tint:", &mut grade.tint, -1.0, 1.0, &mut changed);
            slider(ui, "Saturation:", &mut grade.saturation, -1.0, 1.0, &mut changed);
            slider(ui, "Vibrance:", &mut grade.vibrance, -1.0, 1.0, &mut changed);
        });

        ui.collapsing("Detail & Vignette", |ui| {
            slider(ui, "Sharpen:", &mut grade.sharpen, 0.0, 2.0, &mut changed);
            slider(ui, "Clarity:", &mut grade.clarity, 0.0, 2.0, &mut changed);
            slider(ui, "Grain:", &mut grade.grain, 0.0, 1.0, &mut changed);
            slider(ui, "Vignette Amt:", &mut grade.vignette_amount, 0.0, 1.0, &mut changed);
            slider(ui, "Vignette Size:", &mut grade.vignette_size, 0.2, 1.4, &mut changed);
            slider(ui, "Vignette Soft:", &mut grade.vignette_softness, 0.05, 1.0, &mut changed);
            slider(ui, "Vignette Round:", &mut grade.vignette_roundness, 0.1, 1.0, &mut changed);
        });

        ui.collapsing("HSL Secondary (8 Bands)", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (bi, &name) in HSL_BAND_NAMES.iter().enumerate() {
                    ui.selectable_value(&mut self.selected_hsl_band, bi, name);
                }
            });
            let band = &mut grade.hsl_bands[self.selected_hsl_band.min(7)];
            slider(ui, "Hue Shift:", &mut band.hue_shift, -0.5, 0.5, &mut changed);
            slider(ui, "Saturation:", &mut band.sat_shift, -1.0, 1.0, &mut changed);
            slider(ui, "Luminance:", &mut band.lum_shift, -1.0, 1.0, &mut changed);
        });

        ui.collapsing("3D LUT (.cube)", |ui| {
            let cur_name = grade
                .lut_path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_stem().and_then(|s| s.to_str()))
                .unwrap_or("None")
                .to_string();
            ui.horizontal(|ui| {
                ui.label(format!("Active LUT: {}", cur_name));
                if ui.small_button("Import .cube...").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("3D LUT", &["cube"]).pick_file() {
                        grade.lut_path = Some(p.to_string_lossy().to_string());
                        changed = true;
                    }
                }
                if grade.lut_path.is_some() && ui.small_button("Clear").clicked() {
                    grade.lut_path = None;
                    changed = true;
                }
            });
            slider(ui, "LUT Intensity:", &mut grade.lut_intensity, 0.0, 1.0, &mut changed);
        });

        if ui.button("Reset Color Grade").clicked() {
            actions.push(InspectorAction::PushUndo);
            grade = ColorGradeSpec::default();
            changed = true;
        }

        if changed {
            write_color_grade_to_effect(&mut clip.effects[idx], &grade);
            actions.push(InspectorAction::ProjectMutated);
        }
    }

    fn show_effects_tab(&mut self, ui: &mut Ui, clip: &mut Clip, actions: &mut Vec<InspectorAction>) {
        ui.heading("Transitions & Video Effects");
        ui.add_space(4.0);

        // Transition In / Out Controls
        ui.collapsing("Transitions (In / Out)", |ui| {
            ui.horizontal(|ui| {
                let cur_in = clip
                    .transition_in
                    .as_ref()
                    .map(|t| t.transition_id.clone())
                    .unwrap_or_else(|| "None".to_string());
                ui.label("In:");
                egui::ComboBox::from_id_source("tr_in_combo")
                    .selected_text(&cur_in)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(clip.transition_in.is_none(), "None").clicked() {
                            actions.push(InspectorAction::PushUndo);
                            clip.transition_in = None;
                            actions.push(InspectorAction::ProjectMutated);
                        }
                        for (id, name) in TransitionRegistry::all() {
                            let active = cur_in == *id;
                            if ui.selectable_label(active, *name).clicked() {
                                actions.push(InspectorAction::PushUndo);
                                clip.transition_in = Some(TransitionSpec {
                                    transition_id: (*id).to_string(),
                                    duration_us: 500_000,
                                    direction: "left".to_string(),
                                });
                                actions.push(InspectorAction::ProjectMutated);
                            }
                        }
                    });
            });
            if let Some(ref mut tr) = clip.transition_in {
                let mut sec = tr.duration_us as f32 / 1_000_000.0;
                if ui.add(egui::Slider::new(&mut sec, 0.1..=3.0).text("In Dur (s)")).changed() {
                    tr.duration_us = (sec * 1_000_000.0) as i64;
                    actions.push(InspectorAction::ProjectMutated);
                }
            }

            ui.horizontal(|ui| {
                let cur_out = clip
                    .transition_out
                    .as_ref()
                    .map(|t| t.transition_id.clone())
                    .unwrap_or_else(|| "None".to_string());
                ui.label("Out:");
                egui::ComboBox::from_id_source("tr_out_combo")
                    .selected_text(&cur_out)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(clip.transition_out.is_none(), "None").clicked() {
                            actions.push(InspectorAction::PushUndo);
                            clip.transition_out = None;
                            actions.push(InspectorAction::ProjectMutated);
                        }
                        for (id, name) in TransitionRegistry::all() {
                            let active = cur_out == *id;
                            if ui.selectable_label(active, *name).clicked() {
                                actions.push(InspectorAction::PushUndo);
                                clip.transition_out = Some(TransitionSpec {
                                    transition_id: (*id).to_string(),
                                    duration_us: 500_000,
                                    direction: "right".to_string(),
                                });
                                actions.push(InspectorAction::ProjectMutated);
                            }
                        }
                    });
            });
            if let Some(ref mut tr) = clip.transition_out {
                let mut sec = tr.duration_us as f32 / 1_000_000.0;
                if ui.add(egui::Slider::new(&mut sec, 0.1..=3.0).text("Out Dur (s)")).changed() {
                    tr.duration_us = (sec * 1_000_000.0) as i64;
                    actions.push(InspectorAction::ProjectMutated);
                }
            }
        });

        ui.add_space(4.0);
        self.show_chroma_key_section(ui, clip, actions, "effects_tab_ck");

        ui.separator();
        let fx_indices: Vec<usize> = clip
            .effects
            .iter()
            .enumerate()
            .filter(|(_, e)| !matches!(e.effect_id.as_str(), "color_grade" | "chroma_key" | "mask" | "ai_cutout"))
            .map(|(i, _)| i)
            .collect();

        if fx_indices.is_empty() {
            ui.label("No active clip effects. Apply effects, filters, or LUTs from the Left browser panel.");
        } else {
            let mut remove_idx = None;
            for ei in fx_indices {
                let eff = &mut clip.effects[ei];
                let def_opt = EffectRegistry::find(&eff.effect_id);
                let title = def_opt
                    .as_ref()
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| eff.effect_id.clone());

                egui::Frame::none()
                    .fill(Color32::from_rgb(0x22, 0x25, 0x2C))
                    .rounding(4.0)
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut eff.enabled, RichText::new(&title).strong()).changed() {
                                actions.push(InspectorAction::ProjectMutated);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Remove").clicked() {
                                    remove_idx = Some(ei);
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Intensity:");
                            if ui.add(egui::Slider::new(&mut eff.intensity, 0.0..=1.0)).changed() {
                                actions.push(InspectorAction::ProjectMutated);
                            }
                        });
                        if let Some(def) = def_opt {
                            for p in def.params {
                                let mut cur = match eff.params.get(&p.name) {
                                    Some(PropertyValue::Float(v)) => *v,
                                    _ => p.default_val,
                                };
                                ui.horizontal(|ui| {
                                    ui.label(&p.label);
                                    if ui.add(egui::Slider::new(&mut cur, p.min_val..=p.max_val)).changed() {
                                        eff.params.insert(p.name.clone(), PropertyValue::Float(cur));
                                        actions.push(InspectorAction::ProjectMutated);
                                    }
                                });
                            }
                        }
                    });
                ui.add_space(4.0);
            }
            if let Some(idx) = remove_idx {
                actions.push(InspectorAction::PushUndo);
                clip.effects.remove(idx);
                actions.push(InspectorAction::ProjectMutated);
            }
        }
    }

    fn show_chroma_key_section(
        &self,
        ui: &mut Ui,
        clip: &mut Clip,
        actions: &mut Vec<InspectorAction>,
        id_salt: &str,
    ) {
        let ck_idx = ensure_special_effect(clip, "chroma_key");
        let mut ck = parse_chroma_key_from_effect(&clip.effects[ck_idx]);
        let mut ck_changed = false;

        egui::CollapsingHeader::new("Chroma Key (Green / Blue Screen)")
            .id_source(id_salt)
            .default_open(true)
            .show(ui, |ui| {
                if ui.checkbox(&mut ck.enabled, "Enable Chroma Key").changed() {
                    ck_changed = true;
                }
                ui.horizontal(|ui| {
                    ui.label("Key Color:");
                    if ui.color_edit_button_rgb(&mut ck.key_color).changed() {
                        ck_changed = true;
                    }
                    if ui.small_button("Pick on Preview").clicked() {
                        actions.push(InspectorAction::ActivateEyedropper);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Tolerance:");
                    if ui.add(egui::Slider::new(&mut ck.tolerance, 0.02..=0.8)).changed() {
                        ck_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Edge Softness:");
                    if ui.add(egui::Slider::new(&mut ck.softness, 0.0..=0.4)).changed() {
                        ck_changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Spill Suppress:");
                    if ui.add(egui::Slider::new(&mut ck.spill_suppression, 0.0..=1.0)).changed() {
                        ck_changed = true;
                    }
                });
                if ui.checkbox(&mut ck.matte_view, "Matte View (Alpha Preview)").changed() {
                    ck_changed = true;
                }
            });

        if ck_changed {
            let eff = &mut clip.effects[ck_idx];
            eff.enabled = ck.enabled;
            eff.intensity = 1.0;
            eff.params.insert("key_r".into(), PropertyValue::Float(ck.key_color[0]));
            eff.params.insert("key_g".into(), PropertyValue::Float(ck.key_color[1]));
            eff.params.insert("key_b".into(), PropertyValue::Float(ck.key_color[2]));
            eff.params.insert("tolerance".into(), PropertyValue::Float(ck.tolerance));
            eff.params.insert("softness".into(), PropertyValue::Float(ck.softness));
            eff.params.insert("spill".into(), PropertyValue::Float(ck.spill_suppression));
            eff.params.insert("matte_view".into(), PropertyValue::Bool(ck.matte_view));
            actions.push(InspectorAction::ProjectMutated);
        }
    }

    fn show_mask_chroma_tab(
        &mut self,
        ui: &mut Ui,
        clip: &mut Clip,
        actions: &mut Vec<InspectorAction>,
    ) {
        ui.heading("Chroma Key & Shape Masks");
        ui.add_space(4.0);

        self.show_chroma_key_section(ui, clip, actions, "mask_tab_ck");

        ui.add_space(6.0);

        // Shape Mask section
        let m_idx = ensure_special_effect(clip, "mask");
        let mut mask = parse_mask_from_effect(&clip.effects[m_idx]);
        let mut m_changed = false;

        ui.collapsing("Shape Mask", |ui| {
            if ui.checkbox(&mut mask.enabled, "Enable Shape Mask").changed() {
                m_changed = true;
            }
            ui.horizontal(|ui| {
                ui.label("Shape:");
                for (sh, lbl) in [
                    (MaskShapeKind::Rectangle, "Rect"),
                    (MaskShapeKind::Ellipse, "Ellipse"),
                    (MaskShapeKind::LinearGradient, "Linear"),
                    (MaskShapeKind::RadialGradient, "Radial"),
                ] {
                    if ui.selectable_label(mask.shape == sh, lbl).clicked() {
                        mask.shape = sh;
                        m_changed = true;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Center X:");
                if ui.add(egui::Slider::new(&mut mask.pos_x, -1.0..=1.0)).changed() { m_changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Center Y:");
                if ui.add(egui::Slider::new(&mut mask.pos_y, -1.0..=1.0)).changed() { m_changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Scale X:");
                if ui.add(egui::Slider::new(&mut mask.scale_x, 0.05..=2.0)).changed() { m_changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Scale Y:");
                if ui.add(egui::Slider::new(&mut mask.scale_y, 0.05..=2.0)).changed() { m_changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Rotation:");
                if ui.add(egui::Slider::new(&mut mask.rotation_deg, -180.0..=180.0)).changed() { m_changed = true; }
            });
            ui.horizontal(|ui| {
                ui.label("Feather:");
                if ui.add(egui::Slider::new(&mut mask.feather, 0.0..=0.5)).changed() { m_changed = true; }
            });
            if ui.checkbox(&mut mask.invert, "Invert Mask").changed() { m_changed = true; }
        });

        if m_changed {
            let eff = &mut clip.effects[m_idx];
            eff.enabled = mask.enabled;
            let shape_i = match mask.shape {
                MaskShapeKind::Rectangle => 0,
                MaskShapeKind::Ellipse => 1,
                MaskShapeKind::LinearGradient => 2,
                MaskShapeKind::RadialGradient => 3,
            };
            eff.params.insert("shape".into(), PropertyValue::Int(shape_i));
            eff.params.insert("pos_x".into(), PropertyValue::Float(mask.pos_x));
            eff.params.insert("pos_y".into(), PropertyValue::Float(mask.pos_y));
            eff.params.insert("scale_x".into(), PropertyValue::Float(mask.scale_x));
            eff.params.insert("scale_y".into(), PropertyValue::Float(mask.scale_y));
            eff.params.insert("rotation".into(), PropertyValue::Float(mask.rotation_deg));
            eff.params.insert("feather".into(), PropertyValue::Float(mask.feather));
            eff.params.insert("invert".into(), PropertyValue::Bool(mask.invert));
            actions.push(InspectorAction::ProjectMutated);
        }

        ui.add_space(6.0);
        // AI Auto Cutout + Brush Refine section
        let co_idx = ensure_special_effect(clip, "ai_cutout");
        let clip_id_for_cutout = clip.id.clone();
        let co_eff = &mut clip.effects[co_idx];
        let mut co_enabled = co_eff.enabled;
        let gf = |k: &str, d: f32| match co_eff.params.get(k) {
            Some(PropertyValue::Float(v)) => *v,
            _ => d,
        };
        let gb = |k: &str, d: bool| match co_eff.params.get(k) {
            Some(PropertyValue::Bool(v)) => *v,
            _ => d,
        };
        let mut co_thresh = gf("threshold", 0.42);
        let mut co_feather = gf("feather", 3.0);
        let mut co_decontam = gf("decontaminate", 0.45);
        let mut co_matte = gb("matte_view", false);
        let mut co_changed = false;

        ui.collapsing("AI Auto Cutout & Background Removal", |ui| {
            ui.horizontal(|ui| {
                let model_ok = crate::ai::MattingEngine::is_model_available();
                if ui.checkbox(&mut co_enabled, "Enable Auto Cutout").changed() {
                    co_changed = true;
                }
                if !model_ok
                    && ui.small_button("Download RMBG-1.4 Model").clicked() {
                        actions.push(InspectorAction::OpenAiModelsDialog);
                    }
            });
            if !crate::ai::MattingEngine::is_model_available() {
                ui.label(
                    RichText::new("ONNX model unavailable — using fast native foreground matting engine")
                        .small()
                        .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                );
            }
            if ui.add(egui::Slider::new(&mut co_thresh, 0.05..=0.90).text("Sensitivity")).changed() {
                co_changed = true;
            }
            if ui.add(egui::Slider::new(&mut co_feather, 0.0..=16.0).text("Edge Feather")).changed() {
                co_changed = true;
            }
            if ui.add(egui::Slider::new(&mut co_decontam, 0.0..=1.0).text("Decontaminate")).changed() {
                co_changed = true;
            }
            if ui.checkbox(&mut co_matte, "Matte View (Alpha Mask)").changed() {
                co_changed = true;
            }

            ui.separator();
            ui.label(RichText::new("Manual Brush Refine (Paint on Preview)").strong());
            ui.horizontal(|ui| {
                for (m, lbl) in [
                    (crate::ui::panels::preview::BrushRefineMode::Off, "Off"),
                    (crate::ui::panels::preview::BrushRefineMode::Add, "+ Keep"),
                    (crate::ui::panels::preview::BrushRefineMode::Erase, "- Erase"),
                ] {
                    if ui.selectable_label(self.brush_mode == m, lbl).clicked() {
                        self.brush_mode = m;
                        actions.push(InspectorAction::SetBrushRefine {
                            mode: self.brush_mode,
                            radius: self.brush_radius,
                        });
                    }
                }
                if ui.small_button("Clear Brush").clicked() {
                    actions.push(InspectorAction::ClearCutoutBrushMask {
                        clip_id: clip_id_for_cutout.clone(),
                    });
                }
            });
            if ui.add(egui::Slider::new(&mut self.brush_radius, 0.01..=0.25).text("Brush Size")).changed() {
                actions.push(InspectorAction::SetBrushRefine {
                    mode: self.brush_mode,
                    radius: self.brush_radius,
                });
            }
        });

        if co_changed {
            co_eff.enabled = co_enabled;
            co_eff.params.insert("threshold".into(), PropertyValue::Float(co_thresh));
            co_eff.params.insert("feather".into(), PropertyValue::Float(co_feather));
            co_eff.params.insert("decontaminate".into(), PropertyValue::Float(co_decontam));
            co_eff.params.insert("matte_view".into(), PropertyValue::Bool(co_matte));
            actions.push(InspectorAction::ProjectMutated);
        }
    }

    fn show_transform_tab(
        &mut self,
        ui: &mut Ui,
        clip: &mut Clip,
        playhead_us: i64,
        actions: &mut Vec<InspectorAction>,
    ) {
        let rel_us = (playhead_us - clip.timeline_start_us).clamp(0, clip.duration_us.max(0));
        ui.heading("Transform & Compositing");
        ui.add_space(4.0);

        let mut px = eval_float_keyframe(&clip.keyframes, PropertyId::PositionX, rel_us, clip.transform.x);
        let mut py = eval_float_keyframe(&clip.keyframes, PropertyId::PositionY, rel_us, clip.transform.y);
        ui.horizontal(|ui| {
            ui.label("Pos X (%):");
            if ui.add(egui::DragValue::new(&mut px).speed(0.5).range(-200.0..=200.0)).changed() {
                clip.transform.x = px;
                if has_keyframes_for(clip, PropertyId::PositionX) {
                    upsert_float_keyframe(clip, PropertyId::PositionX, rel_us, px, Easing::Linear);
                }
                actions.push(InspectorAction::ProjectMutated);
            }
            if keyframe_diamond_btn(ui, clip, PropertyId::PositionX, rel_us) {
                actions.push(InspectorAction::PushUndo);
                toggle_kf(clip, PropertyId::PositionX, rel_us, px);
                self.selected_kf_property = PropertyId::PositionX;
                actions.push(InspectorAction::ProjectMutated);
            }

            ui.label("Y (%):");
            if ui.add(egui::DragValue::new(&mut py).speed(0.5).range(-200.0..=200.0)).changed() {
                clip.transform.y = py;
                if has_keyframes_for(clip, PropertyId::PositionY) {
                    upsert_float_keyframe(clip, PropertyId::PositionY, rel_us, py, Easing::Linear);
                }
                actions.push(InspectorAction::ProjectMutated);
            }
            if keyframe_diamond_btn(ui, clip, PropertyId::PositionY, rel_us) {
                actions.push(InspectorAction::PushUndo);
                toggle_kf(clip, PropertyId::PositionY, rel_us, py);
                self.selected_kf_property = PropertyId::PositionY;
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        ui.checkbox(&mut self.link_scale, "Uniform Scale");
        let mut sx = eval_float_keyframe(&clip.keyframes, PropertyId::ScaleX, rel_us, clip.transform.scale_x) * 100.0;
        let mut sy = eval_float_keyframe(&clip.keyframes, PropertyId::ScaleY, rel_us, clip.transform.scale_y) * 100.0;
        ui.horizontal(|ui| {
            ui.label("Scale X (%):");
            if ui.add(egui::DragValue::new(&mut sx).speed(1.0).range(1.0..=500.0)).changed() {
                let s = sx / 100.0;
                clip.transform.scale_x = s;
                if has_keyframes_for(clip, PropertyId::ScaleX) {
                    upsert_float_keyframe(clip, PropertyId::ScaleX, rel_us, s, Easing::Linear);
                }
                if self.link_scale {
                    clip.transform.scale_y = s;
                    if has_keyframes_for(clip, PropertyId::ScaleY) {
                        upsert_float_keyframe(clip, PropertyId::ScaleY, rel_us, s, Easing::Linear);
                    }
                }
                actions.push(InspectorAction::ProjectMutated);
            }
            if keyframe_diamond_btn(ui, clip, PropertyId::ScaleX, rel_us) {
                actions.push(InspectorAction::PushUndo);
                toggle_kf(clip, PropertyId::ScaleX, rel_us, sx / 100.0);
                self.selected_kf_property = PropertyId::ScaleX;
                actions.push(InspectorAction::ProjectMutated);
            }
            if !self.link_scale {
                ui.label("Y (%):");
                if ui.add(egui::DragValue::new(&mut sy).speed(1.0).range(1.0..=500.0)).changed() {
                    let s = sy / 100.0;
                    clip.transform.scale_y = s;
                    if has_keyframes_for(clip, PropertyId::ScaleY) {
                        upsert_float_keyframe(clip, PropertyId::ScaleY, rel_us, s, Easing::Linear);
                    }
                    actions.push(InspectorAction::ProjectMutated);
                }
            }
        });

        let mut rot = eval_float_keyframe(&clip.keyframes, PropertyId::Rotation, rel_us, clip.transform.rotation_deg);
        ui.horizontal(|ui| {
            ui.label("Rotation:");
            if ui.add(egui::DragValue::new(&mut rot).speed(0.5).range(-720.0..=720.0).suffix(" deg")).changed() {
                clip.transform.rotation_deg = rot;
                if has_keyframes_for(clip, PropertyId::Rotation) {
                    upsert_float_keyframe(clip, PropertyId::Rotation, rel_us, rot, Easing::Linear);
                }
                actions.push(InspectorAction::ProjectMutated);
            }
            if keyframe_diamond_btn(ui, clip, PropertyId::Rotation, rel_us) {
                actions.push(InspectorAction::PushUndo);
                toggle_kf(clip, PropertyId::Rotation, rel_us, rot);
                self.selected_kf_property = PropertyId::Rotation;
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        ui.horizontal(|ui| {
            ui.label("Anchor X:");
            if ui.add(egui::DragValue::new(&mut clip.transform.anchor_x).speed(0.01).range(0.0..=1.0)).changed() {
                actions.push(InspectorAction::ProjectMutated);
            }
            ui.label("Y:");
            if ui.add(egui::DragValue::new(&mut clip.transform.anchor_y).speed(0.01).range(0.0..=1.0)).changed() {
                actions.push(InspectorAction::ProjectMutated);
            }
        });
        ui.horizontal(|ui| {
            if ui.checkbox(&mut clip.transform.flip_h, "Flip H").changed() {
                actions.push(InspectorAction::ProjectMutated);
            }
            if ui.checkbox(&mut clip.transform.flip_v, "Flip V").changed() {
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        let mut op = eval_float_keyframe(&clip.keyframes, PropertyId::Opacity, rel_us, clip.opacity) * 100.0;
        ui.horizontal(|ui| {
            ui.label("Opacity:");
            if ui.add(egui::Slider::new(&mut op, 0.0..=100.0).suffix("%")).changed() {
                let o = op / 100.0;
                clip.opacity = o;
                if has_keyframes_for(clip, PropertyId::Opacity) {
                    upsert_float_keyframe(clip, PropertyId::Opacity, rel_us, o, Easing::Linear);
                }
                actions.push(InspectorAction::ProjectMutated);
            }
            if keyframe_diamond_btn(ui, clip, PropertyId::Opacity, rel_us) {
                actions.push(InspectorAction::PushUndo);
                toggle_kf(clip, PropertyId::Opacity, rel_us, op / 100.0);
                self.selected_kf_property = PropertyId::Opacity;
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        ui.horizontal(|ui| {
            ui.label("Blend Mode:");
            let old_bm = clip.blend_mode;
            egui::ComboBox::from_id_source("blend_mode_combo")
                .selected_text(format!("{:?}", clip.blend_mode))
                .show_ui(ui, |ui| {
                    for bm in [
                        BlendMode::Normal,
                        BlendMode::Multiply,
                        BlendMode::Screen,
                        BlendMode::Overlay,
                        BlendMode::SoftLight,
                        BlendMode::HardLight,
                        BlendMode::Lighten,
                        BlendMode::Darken,
                        BlendMode::Add,
                        BlendMode::Difference,
                    ] {
                        ui.selectable_value(&mut clip.blend_mode, bm, format!("{:?}", bm));
                    }
                });
            if clip.blend_mode != old_bm {
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        if ui.button("Reset Transform").clicked() {
            actions.push(InspectorAction::PushUndo);
            clip.transform = Transform::default();
            clip.opacity = 1.0;
            clip.blend_mode = BlendMode::Normal;
            actions.push(InspectorAction::ProjectMutated);
        }

        ui.separator();
        self.show_keyframe_curve_editor(ui, clip, rel_us, actions);

        ui.separator();
        ui.collapsing("Auto Reframe, Motion Track & Stabilize", |ui| {
            // Auto Reframe
            ui.label(RichText::new("Auto Reframe").strong());
            ui.horizontal_wrapped(|ui| {
                for aspect in [
                    crate::ai::ReframeAspect::Widescreen16_9,
                    crate::ai::ReframeAspect::Vertical9_16,
                    crate::ai::ReframeAspect::Square1_1,
                    crate::ai::ReframeAspect::Portrait4_5,
                ] {
                    ui.selectable_value(&mut self.reframe_aspect, aspect, aspect.label());
                }
            });
            ui.add(egui::Slider::new(&mut self.reframe_center_x, 0.1..=0.9).text("Focus X"));
            ui.checkbox(&mut self.reframe_follow_track, "Follow Tracked Subject");
            if ui.button("Apply Auto Reframe to Project & Clip").clicked() {
                actions.push(InspectorAction::ApplyAutoReframe {
                    clip_id: clip.id.clone(),
                    aspect: self.reframe_aspect,
                    center_x: self.reframe_center_x,
                    follow_track: self.reframe_follow_track,
                });
            }

            ui.separator();
            // Motion Tracking (MAD)
            ui.label(RichText::new("Motion Tracking (MAD Template Match)").strong());
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.track_roi[0]).prefix("X: ").speed(0.01).range(0.1..=0.9));
                ui.add(egui::DragValue::new(&mut self.track_roi[1]).prefix("Y: ").speed(0.01).range(0.1..=0.9));
                ui.add(egui::DragValue::new(&mut self.track_roi[2]).prefix("W: ").speed(0.01).range(0.05..=0.5));
                ui.add(egui::DragValue::new(&mut self.track_roi[3]).prefix("H: ").speed(0.01).range(0.05..=0.5));
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Track Clip Region").clicked() {
                    actions.push(InspectorAction::RunMotionTrack {
                        clip_id: clip.id.clone(),
                        norm_roi: self.track_roi,
                    });
                }
                if !self.last_tracked_points.is_empty() {
                    if ui.button(format!("Attach Selected to Track ({} pts)", self.last_tracked_points.len())).clicked() {
                        actions.push(InspectorAction::AttachClipToLastTrack {
                            clip_id: clip.id.clone(),
                            invert: false,
                        });
                    }
                    if ui.button("Stabilize via Track").clicked() {
                        actions.push(InspectorAction::AttachClipToLastTrack {
                            clip_id: clip.id.clone(),
                            invert: true,
                        });
                    }
                }
            });

            ui.separator();
            // Two-Pass FFmpeg Stabilization
            ui.label(RichText::new("Video Stabilization (2-Pass VidStab)").strong());
            ui.add(egui::Slider::new(&mut self.stab_smoothness, 2..=40).text("Smoothness"));
            let vidstab_ok = crate::ai::Stabilizer::is_vidstab_available();
            let stab_btn = ui.add_enabled(vidstab_ok, egui::Button::new("Stabilize Clip (VidStab)"));
            if !vidstab_ok {
                stab_btn.on_disabled_hover_text("Stabilization unavailable in this FFmpeg build");
            } else if stab_btn.clicked() {
                actions.push(InspectorAction::StabilizeClip {
                    clip_id: clip.id.clone(),
                    smoothness: self.stab_smoothness,
                });
            }
        });
    }

    fn show_keyframe_curve_editor(
        &mut self,
        ui: &mut Ui,
        clip: &mut Clip,
        rel_us: i64,
        actions: &mut Vec<InspectorAction>,
    ) {
        ui.label(RichText::new("Keyframe Curve Editor").strong());
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_source("kf_prop_combo")
                .selected_text(format!("{:?}", self.selected_kf_property))
                .show_ui(ui, |ui| {
                    for p in [
                        PropertyId::Opacity,
                        PropertyId::PositionX,
                        PropertyId::PositionY,
                        PropertyId::ScaleX,
                        PropertyId::ScaleY,
                        PropertyId::Rotation,
                    ] {
                        ui.selectable_value(&mut self.selected_kf_property, p, format!("{:?}", p));
                    }
                });

            if ui.small_button("< Prev").on_hover_text("Previous Keyframe").clicked() {
                let mut prev: Option<i64> = None;
                for k in &clip.keyframes {
                    if k.property == self.selected_kf_property && k.time_us < rel_us - 5_000 {
                        prev = Some(prev.map_or(k.time_us, |p| p.max(k.time_us)));
                    }
                }
                if let Some(t) = prev {
                    actions.push(InspectorAction::JumpPlayheadUs(clip.timeline_start_us + t));
                }
            }
            if ui.small_button("Next >").on_hover_text("Next Keyframe").clicked() {
                let mut next: Option<i64> = None;
                for k in &clip.keyframes {
                    if k.property == self.selected_kf_property && k.time_us > rel_us + 5_000 {
                        next = Some(next.map_or(k.time_us, |n| n.min(k.time_us)));
                    }
                }
                if let Some(t) = next {
                    actions.push(InspectorAction::JumpPlayheadUs(clip.timeline_start_us + t));
                }
            }
        });

        if let Some(kf) = clip
            .keyframes
            .iter_mut()
            .filter(|k| k.property == self.selected_kf_property)
            .min_by_key(|k| (k.time_us - rel_us).abs())
        {
            ui.horizontal(|ui| {
                ui.label("Easing:");
                let mut changed = false;
                for (e, lbl) in [
                    (Easing::Linear, "Lin"),
                    (Easing::EaseIn, "In"),
                    (Easing::EaseOut, "Out"),
                    (Easing::EaseInOut, "InOut"),
                    (Easing::Hold, "Hold"),
                ] {
                    if ui.selectable_label(kf.easing == e, lbl).clicked() {
                        kf.easing = e;
                        changed = true;
                    }
                }
                if changed {
                    actions.push(InspectorAction::ProjectMutated);
                }
            });
        }

        let graph_w = (ui.available_width() - 8.0).max(160.0);
        let graph_h = 84.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(graph_w, graph_h), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, Color32::from_rgb(0x14, 0x16, 0x1A));
        painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)));

        let (min_v, max_v) = property_range(self.selected_kf_property);
        let dur = clip.duration_us.max(100_000) as f32;

        let samples = 48usize;
        let mut pts = Vec::with_capacity(samples + 1);
        for i in 0..=samples {
            let frac = i as f32 / samples as f32;
            let t_us = (frac * dur) as i64;
            let val = match evaluate_keyframes(&clip.keyframes, self.selected_kf_property, t_us) {
                Some(PropertyValue::Float(v)) => v,
                _ => default_prop_val(clip, self.selected_kf_property),
            };
            let norm_y = ((val - min_v) / (max_v - min_v).max(0.001)).clamp(0.0, 1.0);
            let x = rect.min.x + frac * rect.width();
            let y = rect.max.y - norm_y * rect.height();
            pts.push(Pos2::new(x, y));
        }
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]], Stroke::new(1.5_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D)));
        }

        let ph_frac = (rel_us as f32 / dur).clamp(0.0, 1.0);
        let ph_x = rect.min.x + ph_frac * rect.width();
        painter.line_segment(
            [Pos2::new(ph_x, rect.min.y), Pos2::new(ph_x, rect.max.y)],
            Stroke::new(1.0_f32, Color32::from_rgb(0x9A, 0xA0, 0xAA)),
        );

        for k in clip.keyframes.iter().filter(|k| k.property == self.selected_kf_property) {
            if let PropertyValue::Float(v) = k.value {
                let kx = rect.min.x + (k.time_us as f32 / dur).clamp(0.0, 1.0) * rect.width();
                let ky = rect.max.y - ((v - min_v) / (max_v - min_v).max(0.001)).clamp(0.0, 1.0) * rect.height();
                painter.circle_filled(Pos2::new(kx, ky), 4.0, Color32::from_rgb(0xFF, 0xB4, 0x5C));
            }
        }

        if resp.clicked() || resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let t_frac = ((pos.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
                let v_frac = (1.0 - (pos.y - rect.min.y) / rect.height()).clamp(0.0, 1.0);
                let target_t = (t_frac * dur) as i64;
                let target_v = min_v + v_frac * (max_v - min_v);
                upsert_float_keyframe(clip, self.selected_kf_property, target_t, target_v, Easing::EaseInOut);
                actions.push(InspectorAction::ProjectMutated);
            }
        }
    }

    fn show_animation_tab(
        &mut self,
        ui: &mut Ui,
        clip: &mut Clip,
        actions: &mut Vec<InspectorAction>,
    ) {
        ui.heading("Animation Presets");
        ui.horizontal(|ui| {
            ui.label("Duration (s):");
            ui.add(egui::Slider::new(&mut self.anim_duration_sec, 0.1..=3.0));
        });
        let dur_us = (self.anim_duration_sec * 1_000_000.0) as i64;

        ui.add_space(6.0);
        ui.label(RichText::new("Entrance Animations").strong());
        ui.horizontal_wrapped(|ui| {
            for (id, label) in entrance_animation_presets() {
                if ui.button(*label).clicked() {
                    actions.push(InspectorAction::PushUndo);
                    apply_animation_preset(clip, id, dur_us);
                    actions.push(InspectorAction::ProjectMutated);
                }
            }
        });

        ui.add_space(8.0);
        ui.label(RichText::new("Exit Animations").strong());
        ui.horizontal_wrapped(|ui| {
            for (id, label) in exit_animation_presets() {
                if ui.button(*label).clicked() {
                    actions.push(InspectorAction::PushUndo);
                    apply_animation_preset(clip, id, dur_us);
                    actions.push(InspectorAction::ProjectMutated);
                }
            }
        });

        ui.add_space(10.0);
        if ui.button("Clear All Clip Keyframes").clicked() {
            actions.push(InspectorAction::PushUndo);
            clip.keyframes.clear();
            actions.push(InspectorAction::ProjectMutated);
        }
    }
}

pub fn ensure_special_effect(clip: &mut Clip, id: &str) -> usize {
    if let Some(pos) = clip.effects.iter().position(|e| e.effect_id == id) {
        pos
    } else {
        clip.effects.push(EffectInstance {
            effect_id: id.to_string(),
            enabled: id == "color_grade",
            intensity: 1.0,
            params: HashMap::new(),
            keyframes: Vec::new(),
        });
        clip.effects.len() - 1
    }
}

fn draw_histogram_scope(
    ui: &mut Ui,
    hist: &([u32; 64], [u32; 64], [u32; 64], [u32; 64]),
) {
    ui.label(RichText::new("Scope: RGB + Luma Histogram").size(11.5).strong());
    let w = (ui.available_width() - 8.0).max(150.0);
    let h = 64.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, Color32::from_rgb(0x0E, 0x10, 0x13));
    painter.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)));

    let max_bin = hist.0.iter().chain(hist.1.iter()).chain(hist.2.iter()).copied().max().unwrap_or(1).max(1) as f32;
    let draw_channel = |bins: &[u32; 64], col: Color32| {
        let mut prev: Option<Pos2> = None;
        for (i, &cnt) in bins.iter().enumerate() {
            let x = rect.min.x + (i as f32 / 63.0) * rect.width();
            let norm = (cnt as f32 / max_bin).sqrt().clamp(0.0, 1.0);
            let y = rect.max.y - norm * (rect.height() - 4.0) - 2.0;
            let p = Pos2::new(x, y);
            if let Some(p0) = prev {
                painter.line_segment([p0, p], Stroke::new(1.2_f32, col));
            }
            prev = Some(p);
        }
    };
    draw_channel(&hist.3, Color32::from_rgba_unmultiplied(232, 234, 237, 130));
    draw_channel(&hist.0, Color32::from_rgba_unmultiplied(229, 72, 77, 180));
    draw_channel(&hist.1, Color32::from_rgba_unmultiplied(60, 190, 110, 180));
    draw_channel(&hist.2, Color32::from_rgba_unmultiplied(80, 150, 240, 180));
}

fn has_keyframes_for(clip: &Clip, prop: PropertyId) -> bool {
    clip.keyframes.iter().any(|k| k.property == prop)
}

fn keyframe_diamond_btn(ui: &mut Ui, clip: &Clip, prop: PropertyId, rel_us: i64) -> bool {
    let has_at_now = clip
        .keyframes
        .iter()
        .any(|k| k.property == prop && (k.time_us - rel_us).abs() < 20_000);
    let col = if has_at_now {
        Color32::from_rgb(0xF2, 0xA0, 0x3D)
    } else if has_keyframes_for(clip, prop) {
        Color32::from_rgb(0xE8, 0xEA, 0xED)
    } else {
        Color32::from_rgb(0x9A, 0xA0, 0xAA)
    };
    ui.small_button(RichText::new("<>").color(col))
        .on_hover_text("Toggle Keyframe at Playhead")
        .clicked()
}

fn toggle_kf(clip: &mut Clip, prop: PropertyId, rel_us: i64, val: f32) {
    if !remove_keyframe_near(clip, prop, rel_us) {
        upsert_float_keyframe(clip, prop, rel_us, val, Easing::EaseInOut);
    }
}

fn property_range(prop: PropertyId) -> (f32, f32) {
    match prop {
        PropertyId::Opacity => (0.0, 1.0),
        PropertyId::PositionX | PropertyId::PositionY => (-100.0, 100.0),
        PropertyId::ScaleX | PropertyId::ScaleY => (0.0, 3.0),
        PropertyId::Rotation => (-360.0, 360.0),
        _ => (0.0, 1.0),
    }
}

fn default_prop_val(clip: &Clip, prop: PropertyId) -> f32 {
    match prop {
        PropertyId::Opacity => clip.opacity,
        PropertyId::PositionX => clip.transform.x,
        PropertyId::PositionY => clip.transform.y,
        PropertyId::ScaleX => clip.transform.scale_x,
        PropertyId::ScaleY => clip.transform.scale_y,
        PropertyId::Rotation => clip.transform.rotation_deg,
        _ => 0.0,
    }
}

impl InspectorPanel {
    fn show_text_and_captions_tab(
        &mut self,
        ui: &mut Ui,
        project: &mut Project,
        clip_loc: Option<(usize, usize)>,
        playhead_us: i64,
        actions: &mut Vec<InspectorAction>,
    ) {
        if !self.voices_loaded {
            self.voices_loaded = true;
            self.sapi_voices = crate::text::tts::list_sapi_voices();
            if let Some(first) = self.sapi_voices.first() {
                self.selected_tts_voice = first.clone();
            }
        }

        ui.heading("Typography, Text Styles & TTS");
        let has_text_clip = clip_loc
            .map(|(ti, ci)| project.tracks[ti].clips[ci].text.is_some())
            .unwrap_or(false);

        if has_text_clip {
            let (ti, ci) = clip_loc.unwrap();
            let clip_id = project.tracks[ti].clips[ci].id.clone();
            if let Some(ref mut text_spec) = project.tracks[ti].clips[ci].text {
                if text_spec.blocks.is_empty() {
                    text_spec.blocks.push(TextBlock::default());
                }
                if self.selected_text_block >= text_spec.blocks.len() {
                    self.selected_text_block = text_spec.blocks.len() - 1;
                }

                ui.horizontal(|ui| {
                    ui.label("Blocks:");
                    for idx in 0..text_spec.blocks.len() {
                        if ui
                            .selectable_label(self.selected_text_block == idx, format!("#{}", idx + 1))
                            .clicked()
                        {
                            self.selected_text_block = idx;
                        }
                    }
                    if ui.small_button("+ Block").clicked() {
                        actions.push(InspectorAction::PushUndo);
                        let b = TextBlock {
                            text: "Subheading".to_string(),
                            size: 36.0,
                            ..Default::default()
                        };
                        text_spec.blocks.push(b);
                        self.selected_text_block = text_spec.blocks.len() - 1;
                        actions.push(InspectorAction::ProjectMutated);
                    }
                    if text_spec.blocks.len() > 1 && ui.small_button("- Remove").clicked() {
                        actions.push(InspectorAction::PushUndo);
                        text_spec.blocks.remove(self.selected_text_block);
                        self.selected_text_block = self.selected_text_block.min(text_spec.blocks.len() - 1);
                        actions.push(InspectorAction::ProjectMutated);
                    }
                });

                let blk = &mut text_spec.blocks[self.selected_text_block];
                if ui.add(egui::TextEdit::multiline(&mut blk.text).desired_rows(3).desired_width(f32::INFINITY)).changed() {
                    actions.push(InspectorAction::ProjectMutated);
                }

                ui.add_space(4.0);
                egui::ComboBox::from_label("Font")
                    .selected_text(&blk.font_id)
                    .show_ui(ui, |ui| {
                        for f in &self.available_fonts {
                            if ui.selectable_value(&mut blk.font_id, f.clone(), f).clicked() {
                                actions.push(InspectorAction::ProjectMutated);
                            }
                        }
                    });

                ui.horizontal(|ui| {
                    if ui.add(egui::Slider::new(&mut blk.size, 12.0..=220.0).text("Size")).changed() {
                        actions.push(InspectorAction::ProjectMutated);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Align:");
                    for a in ["left", "center", "right"] {
                        if ui.selectable_label(blk.align == a, a).clicked() {
                            blk.align = a.to_string();
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    }
                });
                if ui.add(egui::Slider::new(&mut blk.line_spacing, 0.8..=2.5).text("Line Spacing")).changed() {
                    actions.push(InspectorAction::ProjectMutated);
                }
                if ui.add(egui::Slider::new(&mut blk.letter_spacing, -4.0..=24.0).text("Letter Spacing")).changed() {
                    actions.push(InspectorAction::ProjectMutated);
                }

                ui.horizontal(|ui| {
                    ui.label("Fill Color:");
                    let mut c32 = egui::Color32::from_rgba_unmultiplied(
                        (blk.color[0].clamp(0.0, 1.0) * 255.0) as u8,
                        (blk.color[1].clamp(0.0, 1.0) * 255.0) as u8,
                        (blk.color[2].clamp(0.0, 1.0) * 255.0) as u8,
                        (blk.color[3].clamp(0.0, 1.0) * 255.0) as u8,
                    );
                    if ui.color_edit_button_srgba(&mut c32).changed() {
                        blk.color = [
                            c32.r() as f32 / 255.0,
                            c32.g() as f32 / 255.0,
                            c32.b() as f32 / 255.0,
                            c32.a() as f32 / 255.0,
                        ];
                        actions.push(InspectorAction::ProjectMutated);
                    }
                    let mut has_grad = blk.gradient.is_some();
                    if ui.checkbox(&mut has_grad, "Gradient").changed() {
                        blk.gradient = if has_grad {
                            Some((blk.color, [0.95, 0.55, 0.25, 1.0]))
                        } else {
                            None
                        };
                        actions.push(InspectorAction::ProjectMutated);
                    }
                });
                if let Some((ref mut c1, ref mut c2)) = blk.gradient {
                    ui.horizontal(|ui| {
                        ui.label("Grad End:");
                        let mut e2 = egui::Color32::from_rgba_unmultiplied(
                            (c2[0].clamp(0.0, 1.0) * 255.0) as u8,
                            (c2[1].clamp(0.0, 1.0) * 255.0) as u8,
                            (c2[2].clamp(0.0, 1.0) * 255.0) as u8,
                            (c2[3].clamp(0.0, 1.0) * 255.0) as u8,
                        );
                        if ui.color_edit_button_srgba(&mut e2).changed() {
                            *c2 = [
                                e2.r() as f32 / 255.0,
                                e2.g() as f32 / 255.0,
                                e2.b() as f32 / 255.0,
                                e2.a() as f32 / 255.0,
                            ];
                            actions.push(InspectorAction::ProjectMutated);
                        }
                        *c1 = blk.color;
                    });
                }

                // Stroke
                ui.horizontal(|ui| {
                    let mut has_stroke = blk.stroke_color.is_some();
                    if ui.checkbox(&mut has_stroke, "Outline Stroke").changed() {
                        blk.stroke_color = if has_stroke {
                            if blk.stroke_width <= 0.1 {
                                blk.stroke_width = 3.0;
                            }
                            Some([0.0, 0.0, 0.0, 1.0])
                        } else {
                            None
                        };
                        actions.push(InspectorAction::ProjectMutated);
                    }
                    if let Some(ref mut sc) = blk.stroke_color {
                        let mut c32 = egui::Color32::from_rgba_unmultiplied(
                            (sc[0].clamp(0.0, 1.0) * 255.0) as u8,
                            (sc[1].clamp(0.0, 1.0) * 255.0) as u8,
                            (sc[2].clamp(0.0, 1.0) * 255.0) as u8,
                            (sc[3].clamp(0.0, 1.0) * 255.0) as u8,
                        );
                        if ui.color_edit_button_srgba(&mut c32).changed() {
                            *sc = [
                                c32.r() as f32 / 255.0,
                                c32.g() as f32 / 255.0,
                                c32.b() as f32 / 255.0,
                                c32.a() as f32 / 255.0,
                            ];
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    }
                });
                if blk.stroke_color.is_some()
                    && ui.add(egui::Slider::new(&mut blk.stroke_width, 0.5..=18.0).text("Stroke Width")).changed()
                {
                    actions.push(InspectorAction::ProjectMutated);
                }

                // Shadow
                ui.horizontal(|ui| {
                    let mut has_sh = blk.shadow_color.is_some();
                    if ui.checkbox(&mut has_sh, "Drop Shadow").changed() {
                        blk.shadow_color = if has_sh {
                            Some([0.0, 0.0, 0.0, 0.72])
                        } else {
                            None
                        };
                        actions.push(InspectorAction::ProjectMutated);
                    }
                });
                if blk.shadow_color.is_some() {
                    ui.horizontal(|ui| {
                        if ui.add(egui::DragValue::new(&mut blk.shadow_offset[0]).prefix("dX: ").speed(0.5)).changed() {
                            actions.push(InspectorAction::ProjectMutated);
                        }
                        if ui.add(egui::DragValue::new(&mut blk.shadow_offset[1]).prefix("dY: ").speed(0.5)).changed() {
                            actions.push(InspectorAction::ProjectMutated);
                        }
                        if ui.add(egui::DragValue::new(&mut blk.shadow_blur).prefix("Blur: ").range(0.0..=20.0)).changed() {
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    });
                }

                // Background Pill
                ui.horizontal(|ui| {
                    let mut has_bg = blk.background_color.is_some();
                    if ui.checkbox(&mut has_bg, "Background Pill").changed() {
                        blk.background_color = if has_bg {
                            if blk.background_padding < 2.0 {
                                blk.background_padding = 14.0;
                            }
                            if blk.background_radius < 1.0 {
                                blk.background_radius = 10.0;
                            }
                            Some([0.06, 0.07, 0.10, 0.82])
                        } else {
                            None
                        };
                        actions.push(InspectorAction::ProjectMutated);
                    }
                    if let Some(ref mut bc) = blk.background_color {
                        let mut c32 = egui::Color32::from_rgba_unmultiplied(
                            (bc[0].clamp(0.0, 1.0) * 255.0) as u8,
                            (bc[1].clamp(0.0, 1.0) * 255.0) as u8,
                            (bc[2].clamp(0.0, 1.0) * 255.0) as u8,
                            (bc[3].clamp(0.0, 1.0) * 255.0) as u8,
                        );
                        if ui.color_edit_button_srgba(&mut c32).changed() {
                            *bc = [
                                c32.r() as f32 / 255.0,
                                c32.g() as f32 / 255.0,
                                c32.b() as f32 / 255.0,
                                c32.a() as f32 / 255.0,
                            ];
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    }
                });
                if blk.background_color.is_some() {
                    ui.horizontal(|ui| {
                        if ui.add(egui::DragValue::new(&mut blk.background_radius).prefix("Radius: ").range(0.0..=64.0)).changed() {
                            actions.push(InspectorAction::ProjectMutated);
                        }
                        if ui.add(egui::DragValue::new(&mut blk.background_padding).prefix("Pad: ").range(0.0..=64.0)).changed() {
                            actions.push(InspectorAction::ProjectMutated);
                        }
                    });
                }

                // Text Animation
                egui::ComboBox::from_label("Text Animation")
                    .selected_text(format!("{:?}", blk.animation))
                    .show_ui(ui, |ui| {
                        for anim in [
                            TextAnimation::None,
                            TextAnimation::Fade,
                            TextAnimation::Typewriter,
                            TextAnimation::SlideUp,
                            TextAnimation::SlideLeft,
                            TextAnimation::Bounce,
                            TextAnimation::Pop,
                            TextAnimation::Wavy,
                            TextAnimation::Glitch,
                        ] {
                            if ui
                                .selectable_value(&mut blk.animation, anim, format!("{:?}", anim))
                                .clicked()
                            {
                                actions.push(InspectorAction::ProjectMutated);
                            }
                        }
                    });
                let mut in_sec = blk.in_duration_us as f32 / 1_000_000.0;
                if ui.add(egui::Slider::new(&mut in_sec, 0.1..=3.0).text("Anim Duration (s)")).changed() {
                    blk.in_duration_us = (in_sec * 1_000_000.0) as i64;
                    blk.out_duration_us = (in_sec * 1_000_000.0) as i64;
                    actions.push(InspectorAction::ProjectMutated);
                }

                ui.add_space(6.0);
                ui.group(|ui| {
                    ui.label(RichText::new("Text-to-Speech (Windows SAPI)").strong());
                    egui::ComboBox::from_label("Voice")
                        .selected_text(&self.selected_tts_voice)
                        .show_ui(ui, |ui| {
                            for v in &self.sapi_voices {
                                ui.selectable_value(&mut self.selected_tts_voice, v.clone(), v);
                            }
                        });
                    ui.add(egui::Slider::new(&mut self.tts_rate, -6..=6).text("Speed Rate"));
                    if ui.button("Generate Speech & Insert Audio Clip").clicked() {
                        actions.push(InspectorAction::GenerateTtsForClip {
                            clip_id,
                            voice: self.selected_tts_voice.clone(),
                            rate: self.tts_rate,
                        });
                    }
                });
            }
        } else {
            ui.label(
                RichText::new("Select a Text clip to edit typography & SAPI TTS, or edit Project Captions below.")
                    .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
            );
        }

        ui.separator();
        ui.heading("Project Captions Track");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Auto Captions").clicked() {
                actions.push(InspectorAction::GenerateAutoCaptions);
            }
            if ui.button("Import SRT").clicked() {
                actions.push(InspectorAction::ImportSrtCaptions);
            }
            if ui.button("Export SRT").clicked() {
                actions.push(InspectorAction::ExportSrtCaptions);
            }
            if ui.button("Import ASS").clicked() {
                actions.push(InspectorAction::ImportAssCaptions);
            }
            if ui.button("Export ASS").clicked() {
                actions.push(InspectorAction::ExportAssCaptions);
            }
            if ui.button("+ Add at Playhead").clicked() {
                actions.push(InspectorAction::PushUndo);
                project.captions.segments.push(CaptionSegment {
                    start_us: playhead_us,
                    end_us: playhead_us + 2_000_000,
                    text: "New caption line".to_string(),
                    style: self.caption_style_template.clone(),
                });
                project.captions.segments.sort_by_key(|s| s.start_us);
                actions.push(InspectorAction::ProjectMutated);
            }
        });

        ui.group(|ui| {
            ui.label(RichText::new("Batch Caption Style").strong());
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_source("cap_font")
                    .selected_text(&self.caption_style_template.font_id)
                    .show_ui(ui, |ui| {
                        for f in &self.available_fonts {
                            ui.selectable_value(&mut self.caption_style_template.font_id, f.clone(), f);
                        }
                    });
                ui.add(egui::DragValue::new(&mut self.caption_style_template.size).prefix("Sz: ").range(16.0..=120.0));
                if ui.button("Apply Style to All").clicked() {
                    actions.push(InspectorAction::PushUndo);
                    crate::text::batch_apply_caption_style(
                        &mut project.captions,
                        &self.caption_style_template,
                    );
                    actions.push(InspectorAction::ProjectMutated);
                }
            });
        });

        ui.add_space(4.0);
        let mut to_split: Option<usize> = None;
        let mut to_merge: Option<usize> = None;
        let mut to_delete: Option<usize> = None;
        let seg_count = project.captions.segments.len();
        for (idx, seg) in project.captions.segments.iter_mut().enumerate() {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    let time_label = format!(
                        "#{} {:.2}s -> {:.2}s",
                        idx + 1,
                        seg.start_us as f64 / 1e6,
                        seg.end_us as f64 / 1e6
                    );
                    if ui.small_button(time_label).clicked() {
                        actions.push(InspectorAction::JumpPlayheadUs(seg.start_us));
                    }
                    if ui.small_button("-0.1s").clicked() {
                        seg.start_us = (seg.start_us - 100_000).max(0);
                        actions.push(InspectorAction::ProjectMutated);
                    }
                    if ui.small_button("+0.1s").clicked() {
                        seg.end_us += 100_000;
                        actions.push(InspectorAction::ProjectMutated);
                    }
                    if ui.small_button("Split").clicked() {
                        to_split = Some(idx);
                    }
                    if idx + 1 < seg_count && ui.small_button("Merge").clicked() {
                        to_merge = Some(idx);
                    }
                    if ui.small_button("Del").clicked() {
                        to_delete = Some(idx);
                    }
                });
                if ui.text_edit_singleline(&mut seg.text).changed() {
                    actions.push(InspectorAction::ProjectMutated);
                }
            });
        }
        if let Some(idx) = to_split {
            actions.push(InspectorAction::PushUndo);
            crate::text::split_caption_segment(&mut project.captions, idx);
            actions.push(InspectorAction::ProjectMutated);
        }
        if let Some(idx) = to_merge {
            actions.push(InspectorAction::PushUndo);
            crate::text::merge_caption_with_next(&mut project.captions, idx);
            actions.push(InspectorAction::ProjectMutated);
        }
        if let Some(idx) = to_delete {
            actions.push(InspectorAction::PushUndo);
            project.captions.segments.remove(idx);
            actions.push(InspectorAction::ProjectMutated);
        }
    }
}
