use crate::effects::{apply_video_effect, EffectRegistry, TransitionRegistry};
use crate::media::thumbnail::load_cached_waveform_peaks;
use crate::project::model::{EffectInstance, MediaAsset, MediaKind, Project};
use crate::render::filter_preset_list;
use crate::stickers::StickerLibrary;
use crate::util::time::us_to_timecode;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BrowserTab {
    Media,
    Audio,
    Text,
    Stickers,
    Effects,
    Transitions,
    Filters,
    Luts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaSortMode {
    Name,
    Kind,
    Duration,
    Resolution,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaViewMode {
    Grid,
    List,
}

#[derive(Clone, Debug)]
pub enum MediaBinAction {
    ImportFiles,
    AddAssetToTimeline(String),
    RenameAsset { asset_id: String, new_name: String },
    ReplaceAsset(String),
    RemoveAsset(String),
    RevealInFolder(PathBuf),
    GenerateProxy(String),
    AddTextPreset { name: String, spec: crate::project::model::TextSpec },
    AddSticker { id: String, path: PathBuf, is_animated: bool },
    ImportStickerFile,
    ApplyEffectToSelected { effect_id: String },
    ApplyTransitionToSelected { transition_id: String },
    ApplyFilterToSelected { filter_name: String },
    ApplyLutToSelected { lut_name: String, lut_path: PathBuf },
    StartVoiceoverOrTts,
}

pub struct MediaBinPanel {
    pub current_tab: BrowserTab,
    pub search_query: String,
    pub sort_mode: MediaSortMode,
    pub sort_ascending: bool,
    pub view_mode: MediaViewMode,
    pub selected_asset_id: Option<String>,
    pub renaming_asset_id: Option<String>,
    pub rename_buffer: String,
    pub pending_delete_asset_id: Option<String>,
    pub pending_delete_usage_count: usize,
    pub thumb_textures: HashMap<String, TextureHandle>,
    pub sheet_textures: HashMap<String, TextureHandle>,
    pub waveform_cache: HashMap<String, Vec<[f32; 2]>>,
    pub effect_previews: HashMap<String, TextureHandle>,
    pub favorite_filters: Vec<String>,
    pub favorite_assets: Vec<String>,
    pub filter_favorites_only: bool,
}

impl Default for MediaBinPanel {
    fn default() -> Self {
        Self {
            current_tab: BrowserTab::Media,
            search_query: String::new(),
            sort_mode: MediaSortMode::Name,
            sort_ascending: true,
            view_mode: MediaViewMode::Grid,
            selected_asset_id: None,
            renaming_asset_id: None,
            rename_buffer: String::new(),
            pending_delete_asset_id: None,
            pending_delete_usage_count: 0,
            thumb_textures: HashMap::new(),
            sheet_textures: HashMap::new(),
            waveform_cache: HashMap::new(),
            effect_previews: HashMap::new(),
            favorite_filters: vec!["Cinematic".to_string(), "Teal & Orange".to_string()],
            favorite_assets: Vec::new(),
            filter_favorites_only: false,
        }
    }
}

impl MediaBinPanel {
    pub fn invalidate_asset_caches(&mut self, asset_id: &str) {
        self.thumb_textures.remove(asset_id);
        self.sheet_textures.remove(asset_id);
        self.waveform_cache.remove(asset_id);
    }

    fn ensure_thumbnail_loaded(&mut self, ctx: &egui::Context, asset: &MediaAsset) {
        if !self.thumb_textures.contains_key(&asset.id) {
            if let Some(ref thumb_path) = asset.thumbnail_path {
                if thumb_path.exists() {
                    if let Some(tex) = load_texture_from_file(ctx, &format!("thumb_{}", asset.id), thumb_path) {
                        self.thumb_textures.insert(asset.id.clone(), tex);
                    }
                }
            }
        }
        if !self.sheet_textures.contains_key(&asset.id) {
            if let Some(ref sheet_path) = asset.contact_sheet_path {
                if sheet_path.exists() {
                    if let Some(tex) = load_texture_from_file(ctx, &format!("sheet_{}", asset.id), sheet_path) {
                        self.sheet_textures.insert(asset.id.clone(), tex);
                    }
                }
            }
        }
        if !self.waveform_cache.contains_key(&asset.id) {
            if let Some(ref wave_path) = asset.waveform_path {
                if wave_path.exists() {
                    if let Some(peaks) = load_cached_waveform_peaks(wave_path) {
                        self.waveform_cache.insert(asset.id.clone(), peaks);
                    }
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, project: &Project) -> Vec<MediaBinAction> {
        let mut actions = Vec::new();
        let ctx = ui.ctx().clone();

        for asset in &project.media {
            self.ensure_thumbnail_loaded(&ctx, asset);
        }

        ui.vertical(|ui| {
            // Tab Selector Header
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.current_tab, BrowserTab::Media, "Media");
                ui.selectable_value(&mut self.current_tab, BrowserTab::Audio, "Audio");
                ui.selectable_value(&mut self.current_tab, BrowserTab::Text, "Text");
                ui.selectable_value(&mut self.current_tab, BrowserTab::Stickers, "Stickers");
                ui.selectable_value(&mut self.current_tab, BrowserTab::Effects, "Effects");
                ui.selectable_value(&mut self.current_tab, BrowserTab::Transitions, "Transitions");
                ui.selectable_value(&mut self.current_tab, BrowserTab::Filters, "Filters");
                ui.selectable_value(&mut self.current_tab, BrowserTab::Luts, "LUTs");
            });

            ui.separator();

            // Search Bar
            ui.horizontal(|ui| {
                ui.label(RichText::new("Search:").size(12.0).color(Color32::from_rgb(0x9A, 0xA0, 0xAA)));
                let search_w = (ui.available_width() - 32.0).clamp(50.0, 200.0);
                ui.add(egui::TextEdit::singleline(&mut self.search_query).desired_width(search_w));
                if !self.search_query.is_empty() && ui.small_button("X").clicked() {
                    self.search_query.clear();
                }
            });

            ui.add_space(4.0);

            if self.current_tab == BrowserTab::Media {
                self.show_media_toolbar(ui, &mut actions);
                ui.add_space(4.0);
            }

            // Tab Content Body
            egui::ScrollArea::vertical()
                .id_source(("media_bin_scroll", self.current_tab))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                match self.current_tab {
                    BrowserTab::Media => {
                        self.show_media_tab(ui, project, &mut actions);
                    }
                    BrowserTab::Audio => {
                        self.show_audio_tab(ui, project, &mut actions);
                    }
                    BrowserTab::Text => {
                        self.show_text_tab(ui, &mut actions);
                    }
                    BrowserTab::Stickers => {
                        self.show_stickers_tab(ui, &mut actions);
                    }
                    BrowserTab::Effects => {
                        self.show_effects_tab(ui, &mut actions);
                    }
                    BrowserTab::Transitions => {
                        self.show_transitions_tab(ui, &mut actions);
                    }
                    BrowserTab::Filters => {
                        self.show_filters_tab(ui, &mut actions);
                    }
                    BrowserTab::Luts => {
                        self.show_luts_tab(ui, &mut actions);
                    }
                }
            });
        });

        // Confirmation Modal if deleting an in-use asset
        if let Some(asset_id) = self.pending_delete_asset_id.clone() {
            let mut open = true;
            egui::Window::new("Confirm Remove Media")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(&ctx, |ui| {
                    ui.label(format!(
                        "This media asset is currently used by {} timeline clip(s).",
                        self.pending_delete_usage_count
                    ));
                    ui.label("Removing it will also remove those clips from the timeline (undoable).");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Remove Anyway").color(Color32::from_rgb(0xE5, 0x48, 0x4D))).clicked() {
                            actions.push(MediaBinAction::RemoveAsset(asset_id.clone()));
                            self.pending_delete_asset_id = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.pending_delete_asset_id = None;
                        }
                    });
                });
            if !open {
                self.pending_delete_asset_id = None;
            }
        }

        actions
    }

    fn show_media_toolbar(&mut self, ui: &mut Ui, actions: &mut Vec<MediaBinAction>) {
        // Top Toolbar: Import, Sort, Grid/List
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(RichText::new("+ Import").strong().color(Color32::from_rgb(0xF2, 0xA0, 0x3D)))
                .on_hover_text("Import video, audio, or image files (Ctrl+I)")
                .clicked()
            {
                actions.push(MediaBinAction::ImportFiles);
            }

            egui::ComboBox::from_id_source("media_sort_combo")
                .width(82.0)
                .selected_text(match self.sort_mode {
                    MediaSortMode::Name => "Name",
                    MediaSortMode::Kind => "Type",
                    MediaSortMode::Duration => "Duration",
                    MediaSortMode::Resolution => "Size",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.sort_mode, MediaSortMode::Name, "Name");
                    ui.selectable_value(&mut self.sort_mode, MediaSortMode::Kind, "Type");
                    ui.selectable_value(&mut self.sort_mode, MediaSortMode::Duration, "Duration");
                    ui.selectable_value(&mut self.sort_mode, MediaSortMode::Resolution, "Resolution");
                });

            let dir_label = if self.sort_ascending { "Asc" } else { "Desc" };
            if ui.small_button(dir_label).clicked() {
                self.sort_ascending = !self.sort_ascending;
            }

            if ui.selectable_label(self.view_mode == MediaViewMode::Grid, "Grid").clicked() {
                self.view_mode = MediaViewMode::Grid;
            }
            if ui.selectable_label(self.view_mode == MediaViewMode::List, "List").clicked() {
                self.view_mode = MediaViewMode::List;
            }
            if ui
                .selectable_label(self.filter_favorites_only, "★ Fav")
                .on_hover_text("Show favorited media only")
                .clicked()
            {
                self.filter_favorites_only = !self.filter_favorites_only;
            }
        });
    }

    fn show_media_tab(&mut self, ui: &mut Ui, project: &Project, actions: &mut Vec<MediaBinAction>) {
        // Filter & Sort assets
        let q = self.search_query.trim().to_lowercase();
        let mut filtered: Vec<&MediaAsset> = project
            .media
            .iter()
            .filter(|a| {
                let matches_fav = !self.filter_favorites_only || self.favorite_assets.contains(&a.id);
                let matches_q = if q.is_empty() {
                    true
                } else {
                    a.display_name().to_lowercase().contains(&q)
                        || a.codec.to_lowercase().contains(&q)
                };
                matches_fav && matches_q
            })
            .collect();

        filtered.sort_by(|a, b| {
            let ord = match self.sort_mode {
                MediaSortMode::Name => a.display_name().to_lowercase().cmp(&b.display_name().to_lowercase()),
                MediaSortMode::Kind => format!("{:?}", a.kind).cmp(&format!("{:?}", b.kind)),
                MediaSortMode::Duration => a.duration_us.cmp(&b.duration_us),
                MediaSortMode::Resolution => (a.width * a.height).cmp(&(b.width * b.height)),
            };
            if self.sort_ascending {
                ord
            } else {
                ord.reverse()
            }
        });

        if filtered.is_empty() {
            egui::Frame::none()
                .fill(Color32::from_rgb(0x14, 0x16, 0x1A))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)))
                .rounding(6.0)
                .inner_margin(16.0)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("No Media Imported").strong());
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Click '+ Import' or drag & drop MP4, MOV, MKV, PNG, JPG, GIF, WAV, MP3 files here.")
                                .size(11.5)
                                .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                        );
                    });
                });
            return;
        }

        for asset in filtered {
            ui.push_id(&asset.id, |ui| {
                self.render_media_item(ui, asset, project, actions);
            });
            ui.add_space(6.0);
        }
    }

    fn render_media_item(
        &mut self,
        ui: &mut Ui,
        asset: &MediaAsset,
        project: &Project,
        actions: &mut Vec<MediaBinAction>,
    ) {
        let is_selected = self.selected_asset_id.as_deref() == Some(&asset.id);
        let border_col = if is_selected {
            Color32::from_rgb(0xF2, 0xA0, 0x3D)
        } else {
            Color32::from_rgb(0x2A, 0x2E, 0x37)
        };
        let fill_col = Color32::from_rgb(0x22, 0x25, 0x2C);

        let frame_resp = egui::Frame::none()
            .fill(fill_col)
            .stroke(Stroke::new(1.0_f32, border_col))
            .rounding(4.0)
            .inner_margin(6.0)
            .show(ui, |ui| {
                if self.view_mode == MediaViewMode::Grid {
                    // Thumbnail preview box
                    let thumb_w = (ui.available_width() - 4.0).max(120.0);
                    let thumb_h = (thumb_w * 9.0 / 16.0).clamp(68.0, 120.0);
                    let (thumb_rect, thumb_resp) =
                        ui.allocate_exact_size(Vec2::new(thumb_w, thumb_h), Sense::click());
                    let painter = ui.painter_at(thumb_rect);
                    painter.rect_filled(thumb_rect, 3.0, Color32::from_rgb(0x0E, 0x10, 0x13));

                    if asset.kind == MediaKind::Audio {
                        if let Some(peaks) = self.waveform_cache.get(&asset.id) {
                            draw_waveform_bars(&painter, thumb_rect, peaks, Color32::from_rgb(0x2F, 0x6F, 0x5E));
                        } else {
                            painter.text(
                                thumb_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "AUDIO",
                                egui::FontId::proportional(14.0),
                                Color32::from_rgb(0x2F, 0x6F, 0x5E),
                            );
                        }
                    } else if thumb_resp.hovered() && self.sheet_textures.contains_key(&asset.id) {
                        // Contact-sheet hover scrub (5x2 grid)
                        if let Some(sheet) = self.sheet_textures.get(&asset.id) {
                            let pointer_x = thumb_resp
                                .hover_pos()
                                .map(|p| ((p.x - thumb_rect.min.x) / thumb_rect.width()).clamp(0.0, 0.999))
                                .unwrap_or(0.0);
                            let idx = (pointer_x * 10.0).floor() as usize;
                            let col = idx % 5;
                            let row = idx / 5;
                            let uv = Rect::from_min_max(
                                Pos2::new(col as f32 * 0.2, row as f32 * 0.5),
                                Pos2::new((col + 1) as f32 * 0.2, (row + 1) as f32 * 0.5),
                            );
                            painter.image(sheet.id(), thumb_rect, uv, Color32::WHITE);
                            let line_x = thumb_rect.min.x + pointer_x * thumb_rect.width();
                            painter.line_segment(
                                [Pos2::new(line_x, thumb_rect.min.y), Pos2::new(line_x, thumb_rect.max.y)],
                                Stroke::new(2.0_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                            );
                        }
                    } else if let Some(tex) = self.thumb_textures.get(&asset.id) {
                        painter.image(
                            tex.id(),
                            thumb_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        painter.text(
                            thumb_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "Loading thumbnail...",
                            egui::FontId::proportional(11.0),
                            Color32::from_rgb(0x9A, 0xA0, 0xAA),
                        );
                    }

                    // Duration & Proxy Badges
                    let dur_tc = us_to_timecode(asset.duration_us, if asset.fps > 0.0 { asset.fps } else { 30.0 });
                    painter.rect_filled(
                        Rect::from_min_size(Pos2::new(thumb_rect.max.x - 74.0, thumb_rect.max.y - 18.0), Vec2::new(70.0, 15.0)),
                        2.0,
                        Color32::from_rgba_unmultiplied(14, 16, 20, 200),
                    );
                    painter.text(
                        Pos2::new(thumb_rect.max.x - 6.0, thumb_rect.max.y - 10.5),
                        egui::Align2::RIGHT_CENTER,
                        dur_tc,
                        egui::FontId::proportional(10.0),
                        Color32::WHITE,
                    );

                    if asset.proxy_path.is_some() {
                        painter.rect_filled(
                            Rect::from_min_size(Pos2::new(thumb_rect.min.x + 4.0, thumb_rect.min.y + 4.0), Vec2::new(42.0, 15.0)),
                            2.0,
                            Color32::from_rgb(0x2F, 0x6F, 0x5E),
                        );
                        painter.text(
                            Pos2::new(thumb_rect.min.x + 25.0, thumb_rect.min.y + 11.5),
                            egui::Align2::CENTER_CENTER,
                            "PROXY",
                            egui::FontId::proportional(9.0),
                            Color32::WHITE,
                        );
                    }

                    if self.favorite_assets.iter().any(|id| id == &asset.id) {
                        painter.rect_filled(
                            Rect::from_min_size(Pos2::new(thumb_rect.max.x - 36.0, thumb_rect.min.y + 4.0), Vec2::new(32.0, 15.0)),
                            2.0,
                            Color32::from_rgb(0xF2, 0xA0, 0x3D),
                        );
                        painter.text(
                            Pos2::new(thumb_rect.max.x - 20.0, thumb_rect.min.y + 11.5),
                            egui::Align2::CENTER_CENTER,
                            "FAV",
                            egui::FontId::proportional(9.0),
                            Color32::from_rgb(0x14, 0x16, 0x1A),
                        );
                    }

                    if !asset.path.exists() {
                        painter.rect_filled(
                            Rect::from_min_size(Pos2::new(thumb_rect.min.x + 4.0, thumb_rect.max.y - 18.0), Vec2::new(56.0, 15.0)),
                            2.0,
                            Color32::from_rgb(0xE5, 0x48, 0x4D),
                        );
                        painter.text(
                            Pos2::new(thumb_rect.min.x + 32.0, thumb_rect.max.y - 10.5),
                            egui::Align2::CENTER_CENTER,
                            "MISSING",
                            egui::FontId::proportional(9.0),
                            Color32::WHITE,
                        );
                    }

                    if thumb_resp.clicked() {
                        self.selected_asset_id = Some(asset.id.clone());
                    }
                    if thumb_resp.double_clicked() {
                        actions.push(MediaBinAction::AddAssetToTimeline(asset.id.clone()));
                    }
                }

                ui.add_space(4.0);

                // Display Name or Inline Rename
                if self.renaming_asset_id.as_deref() == Some(&asset.id) {
                    ui.horizontal(|ui| {
                        let edit_resp = ui.text_edit_singleline(&mut self.rename_buffer);
                        if ui.small_button("OK").clicked()
                            || (edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            let trimmed = self.rename_buffer.trim().to_string();
                            if !trimmed.is_empty() {
                                actions.push(MediaBinAction::RenameAsset {
                                    asset_id: asset.id.clone(),
                                    new_name: trimmed,
                                });
                            }
                            self.renaming_asset_id = None;
                        }
                        if ui.small_button("Cancel").clicked() {
                            self.renaming_asset_id = None;
                        }
                    });
                } else {
                    let is_fav = self.favorite_assets.iter().any(|id| id == &asset.id);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(asset.display_name()).strong().size(12.5));
                        if self.view_mode == MediaViewMode::List {
                            if is_fav {
                                ui.label(
                                    RichText::new("FAV")
                                        .size(10.0)
                                        .strong()
                                        .color(Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                                );
                            }
                            if asset.proxy_path.is_some() {
                                ui.label(
                                    RichText::new("PROXY")
                                        .size(10.0)
                                        .strong()
                                        .color(Color32::from_rgb(0x2F, 0x6F, 0x5E)),
                                );
                            }
                            if !asset.path.exists() {
                                ui.label(
                                    RichText::new("MISSING")
                                        .size(10.0)
                                        .strong()
                                        .color(Color32::from_rgb(0xE5, 0x48, 0x4D)),
                                );
                            }
                        }
                    });
                }

                // Metadata line
                let meta = match asset.kind {
                    MediaKind::Video | MediaKind::GIF => format!(
                        "{:?} | {}x{} @ {:.1}fps | {}{}",
                        asset.kind,
                        asset.width,
                        asset.height,
                        asset.fps,
                        asset.codec,
                        if asset.has_audio { " + Audio" } else { "" }
                    ),
                    MediaKind::Image => format!("Image | {}x{} | {}", asset.width, asset.height, asset.codec),
                    MediaKind::Audio => format!(
                        "Audio | {}Hz {}ch | {}",
                        asset.sample_rate, asset.channels, asset.codec
                    ),
                };
                ui.label(RichText::new(meta).size(10.5).color(Color32::from_rgb(0x9A, 0xA0, 0xAA)));

                // Quick Actions Row
                ui.horizontal_wrapped(|ui| {
                    let is_fav = self.favorite_assets.iter().any(|id| id == &asset.id);
                    let fav_lbl = if is_fav { "★" } else { "☆" };
                    if ui
                        .small_button(RichText::new(fav_lbl).color(if is_fav {
                            Color32::from_rgb(0xF2, 0xA0, 0x3D)
                        } else {
                            Color32::from_rgb(0x9A, 0xA0, 0xAA)
                        }))
                        .on_hover_text("Toggle Favorite")
                        .clicked()
                    {
                        if is_fav {
                            self.favorite_assets.retain(|id| id != &asset.id);
                        } else {
                            self.favorite_assets.push(asset.id.clone());
                        }
                    }
                    if ui.small_button("+ Timeline").clicked() {
                        actions.push(MediaBinAction::AddAssetToTimeline(asset.id.clone()));
                    }
                    if ui.small_button("Rename").clicked() {
                        self.renaming_asset_id = Some(asset.id.clone());
                        self.rename_buffer = asset.display_name();
                    }
                    if ui.small_button("Replace").clicked() {
                        actions.push(MediaBinAction::ReplaceAsset(asset.id.clone()));
                    }
                    if ui.small_button("Folder").on_hover_text("Reveal in Explorer").clicked() {
                        actions.push(MediaBinAction::RevealInFolder(asset.path.clone()));
                    }
                    if asset.kind == MediaKind::Video && asset.proxy_path.is_none() && ui.small_button("Proxy").clicked() {
                        actions.push(MediaBinAction::GenerateProxy(asset.id.clone()));
                    }
                    if ui.small_button("Del").clicked() {
                        let usage = count_asset_usage(project, &asset.id);
                        if usage > 0 {
                            self.pending_delete_asset_id = Some(asset.id.clone());
                            self.pending_delete_usage_count = usage;
                        } else {
                            actions.push(MediaBinAction::RemoveAsset(asset.id.clone()));
                        }
                    }
                });
            });

        if frame_resp.response.clicked() {
            self.selected_asset_id = Some(asset.id.clone());
        }
        if self.view_mode == MediaViewMode::List && frame_resp.response.double_clicked() {
            actions.push(MediaBinAction::AddAssetToTimeline(asset.id.clone()));
        }
    }

    fn show_audio_tab(&mut self, ui: &mut Ui, project: &Project, actions: &mut Vec<MediaBinAction>) {
        ui.label(RichText::new("Audio & Voiceover").strong());
        if ui.button("+ Import Audio File (Ctrl+I)").clicked() {
            actions.push(MediaBinAction::ImportFiles);
        }
        if ui.button("Open Voiceover Recorder / TTS").clicked() {
            actions.push(MediaBinAction::StartVoiceoverOrTts);
        }
        ui.separator();
        let q = self.search_query.trim().to_lowercase();
        for asset in project.media.iter().filter(|a| a.kind == MediaKind::Audio || a.has_audio) {
            if !q.is_empty() && !asset.display_name().to_lowercase().contains(&q) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(asset.display_name());
                if ui.small_button("+ Timeline").clicked() {
                    actions.push(MediaBinAction::AddAssetToTimeline(asset.id.clone()));
                }
            });
        }
    }

    fn show_text_tab(&mut self, ui: &mut Ui, actions: &mut Vec<MediaBinAction>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Titles & Typography Presets").strong());
            if ui.small_button("+ Blank Text").clicked() {
                let mut spec = crate::project::model::TextSpec::default();
                let blk = crate::project::model::TextBlock {
                    text: "New Title".to_string(),
                    size: 68.0,
                    ..Default::default()
                };
                spec.blocks.push(blk);
                actions.push(MediaBinAction::AddTextPreset {
                    name: "Custom Text".to_string(),
                    spec,
                });
            }
        });
        ui.separator();
        let presets = crate::text::title_presets();
        let q = self.search_query.trim().to_lowercase();
        for preset in presets {
            if !q.is_empty() && !preset.name.to_lowercase().contains(&q) {
                continue;
            }
            ui.push_id(preset.id, |ui| {
                ui.horizontal(|ui| {
                    ui.label(preset.name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("+ Add").clicked() {
                            actions.push(MediaBinAction::AddTextPreset {
                                name: preset.name.to_string(),
                                spec: preset.spec.clone(),
                            });
                        }
                    });
                });
            });
        }
    }

    fn show_stickers_tab(&mut self, ui: &mut Ui, actions: &mut Vec<MediaBinAction>) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Stickers & Animated GIFs").strong());
            if ui.small_button("+ Import PNG/WebP/GIF").clicked() {
                actions.push(MediaBinAction::ImportStickerFile);
            }
        });
        ui.separator();
        let stickers = StickerLibrary::load_bundled_stickers();
        let q = self.search_query.trim().to_lowercase();
        for item in stickers {
            if !q.is_empty() && !item.name.to_lowercase().contains(&q) {
                continue;
            }
            let is_anim = item
                .path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("gif"))
                .unwrap_or(false);
            ui.horizontal(|ui| {
                ui.label(&item.name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("+ Add").clicked() {
                        actions.push(MediaBinAction::AddSticker {
                            id: item.id,
                            path: item.path,
                            is_animated: is_anim,
                        });
                    }
                });
            });
        }
    }

    fn show_effects_tab(&mut self, ui: &mut Ui, actions: &mut Vec<MediaBinAction>) {
        ui.label(RichText::new("Video Effects (Hover for Live Preview)").strong());
        let q = self.search_query.trim().to_lowercase();
        let ctx = ui.ctx().clone();
        for def in EffectRegistry::all_video_effects() {
            if !q.is_empty() && !def.name.to_lowercase().contains(&q) {
                continue;
            }
            let row_resp = ui.horizontal(|ui| {
                if let Some(tex) = self.effect_previews.get(&def.id) {
                    ui.image((tex.id(), Vec2::new(48.0, 27.0)));
                }
                ui.label(&def.name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Apply").clicked() {
                        actions.push(MediaBinAction::ApplyEffectToSelected { effect_id: def.id.clone() });
                    }
                });
            });
            if row_resp.response.hovered() && !self.effect_previews.contains_key(&def.id) {
                let tex = generate_effect_preview_texture(&ctx, &def.id);
                self.effect_previews.insert(def.id, tex);
            }
        }
    }

    fn show_transitions_tab(&mut self, ui: &mut Ui, actions: &mut Vec<MediaBinAction>) {
        ui.label(RichText::new("Transitions").strong());
        let q = self.search_query.trim().to_lowercase();
        for (id, name) in TransitionRegistry::all() {
            if !q.is_empty() && !name.to_lowercase().contains(&q) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(*name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Apply").clicked() {
                        actions.push(MediaBinAction::ApplyTransitionToSelected {
                            transition_id: (*id).to_string(),
                        });
                    }
                });
            });
        }
    }

    fn show_filters_tab(&mut self, ui: &mut Ui, actions: &mut Vec<MediaBinAction>) {
        ui.label(RichText::new("Color Filters").strong());
        let filters = filter_preset_list();
        let q = self.search_query.trim().to_lowercase();
        for &name in filters {
            if !q.is_empty() && !name.to_lowercase().contains(&q) {
                continue;
            }
            let is_fav = self.favorite_filters.iter().any(|f| f == name);
            ui.horizontal(|ui| {
                let star = if is_fav { "*" } else { " " };
                if ui.small_button(star).clicked() {
                    if is_fav {
                        self.favorite_filters.retain(|f| f != name);
                    } else {
                        self.favorite_filters.push(name.to_string());
                    }
                }
                ui.label(name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Apply").clicked() {
                        actions.push(MediaBinAction::ApplyFilterToSelected {
                            filter_name: name.to_string(),
                        });
                    }
                });
            });
        }
    }

    fn show_luts_tab(&mut self, ui: &mut Ui, actions: &mut Vec<MediaBinAction>) {
        ui.label(RichText::new("3D LUTs (.cube)").strong());
        let mut luts = Vec::new();
        if let Ok(entries) = std::fs::read_dir("assets/luts") {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("cube") {
                    let name = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("LUT")
                        .replace('_', " ");
                    luts.push((name, p));
                }
            }
        }
        luts.sort_by(|a, b| a.0.cmp(&b.0));
        let q = self.search_query.trim().to_lowercase();
        for (name, path) in luts {
            if !q.is_empty() && !name.to_lowercase().contains(&q) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(&name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Apply").clicked() {
                        actions.push(MediaBinAction::ApplyLutToSelected {
                            lut_name: name,
                            lut_path: path,
                        });
                    }
                });
            });
        }
    }
}

fn count_asset_usage(project: &Project, asset_id: &str) -> usize {
    project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| c.asset_id.as_deref() == Some(asset_id))
        .count()
}

fn load_texture_from_file(ctx: &egui::Context, name: &str, path: &Path) -> Option<TextureHandle> {
    let bytes = std::fs::read(path).ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Some(ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR))
}

fn draw_waveform_bars(painter: &egui::Painter, rect: Rect, peaks: &[[f32; 2]], color: Color32) {
    if peaks.is_empty() {
        return;
    }
    let mid_y = rect.center().y;
    let half_h = (rect.height() * 0.44).max(4.0);
    let bar_w = rect.width() / peaks.len() as f32;
    for (i, &[min_v, max_v]) in peaks.iter().enumerate() {
        let x = rect.min.x + (i as f32 + 0.5) * bar_w;
        let amp = max_v.abs().max(min_v.abs()).clamp(0.02, 1.0);
        let y0 = mid_y - amp * half_h;
        let y1 = mid_y + amp * half_h;
        painter.line_segment([Pos2::new(x, y0), Pos2::new(x, y1)], Stroke::new((bar_w * 0.8).max(1.0), color));
    }
}

fn generate_effect_preview_texture(ctx: &egui::Context, effect_id: &str) -> TextureHandle {
    let w = 96u32;
    let h = 54u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let nx = x as f32 / w as f32;
            let ny = y as f32 / h as f32;
            let idx = (y as usize * w as usize + x as usize) * 4;
            let checker = ((x / 12 + y / 12) % 2) as f32;
            rgba[idx] = ((nx * 200.0 + checker * 45.0).clamp(0.0, 255.0)) as u8;
            rgba[idx + 1] = ((ny * 180.0 + 40.0).clamp(0.0, 255.0)) as u8;
            rgba[idx + 2] = (((1.0 - nx) * 210.0 + 30.0).clamp(0.0, 255.0)) as u8;
            rgba[idx + 3] = 255;
        }
    }
    let inst = EffectInstance {
        effect_id: effect_id.to_string(),
        enabled: true,
        intensity: 1.0,
        params: HashMap::new(),
        keyframes: Vec::new(),
    };
    apply_video_effect(&mut rgba, w, h, &inst, 0.5);
    let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    ctx.load_texture(format!("fx_prev_{}", effect_id), image, egui::TextureOptions::LINEAR)
}

