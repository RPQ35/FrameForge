use crate::effects::{
    detect_beats_us, normalize_gain_db, parse_audio_fx_from_clip, write_audio_fx_to_clip,
};
use crate::media::{BackgroundWorker, BgEvent, BgJob, FfmpegEngine, MediaCache};
use crate::playback::{AudioEngine, Playhead, RenderEngineThread, RenderRequestMsg, ShuttleSpeed};
use crate::project::autosave::{
    find_missing_media_ids, load_project_from_file, save_project_to_file, AutosaveManager,
};
use crate::project::model::{Clip, MediaKind, Project, Track, TrackKind};
use crate::record::VoiceoverRecorder;
use crate::timeline::{
    add_marker, add_track, add_track_at, delete_clip_from_project, delete_track, duplicate_clip,
    move_clip_to, move_track, next_marker_time, prev_marker_time, retime_clip_tail, slide_clip,
    slip_clip, split_at_playhead, split_clip_at_time, trim_clip_head, trim_clip_tail,
};
use crate::ui::panels::{
    AiDialogAction, AiModelsDialog, BrowserTab, CrashRecoveryChoice, CrashRecoveryDialog,
    EditTool, ErrorDialog, ExportDialog, InspectorAction, InspectorPanel, InspectorTab,
    MediaBinAction, MediaBinPanel, NewProjectDialog, PreviewAction, PreviewPanel, PreviewQuality,
    RelinkMediaDialog, SettingsDialog, ShortcutsOverlay, TimelineAction, TimelinePanel,
    ToolbarAction,
};
use crate::ui::theme::{apply_theme, Theme};
use crate::ui::toasts::ToastManager;
use crate::util::time::us_to_timecode;
use egui::{Color32, RichText, Vec2};
use std::path::PathBuf;
use std::time::Instant;

pub struct FrameForgeApp {
    pub project: Project,
    pub current_project_path: Option<PathBuf>,
    pub has_unsaved_changes: bool,
    pub playhead: Playhead,
    pub autosave: AutosaveManager,
    pub bg_worker: BackgroundWorker,
    pub render_engine: RenderEngineThread,
    pub audio_engine: AudioEngine,
    pub voiceover_recorder: VoiceoverRecorder,
    pub bg_task_status: Option<(String, f32)>,
    pub selected_clip_id: Option<String>,
    pub self_test_report: Option<String>,
    pub last_tick_instant: Instant,
    pub last_rendered_time_us: i64,
    pub last_rendered_modified: i64,
    pub last_rendered_quality: PreviewQuality,
    pub last_rendered_split: Option<f32>,
    pub audio_mix_dirty: bool,
    
    // UI Panels
    pub media_bin: MediaBinPanel,
    pub preview: PreviewPanel,
    pub inspector: InspectorPanel,
    pub timeline: TimelinePanel,
    
    // Modals
    pub new_project_dialog: NewProjectDialog,
    pub crash_recovery_dialog: CrashRecoveryDialog,
    pub relink_dialog: RelinkMediaDialog,
    pub export_dialog: ExportDialog,
    pub settings_dialog: SettingsDialog,
    pub shortcuts_overlay: ShortcutsOverlay,
    pub ai_dialog: AiModelsDialog,
    pub error_dialog: ErrorDialog,
    pub brush_masks: std::collections::HashMap<String, Vec<i8>>,
    pub last_cache_refresh: Instant,
    pub toasts: ToastManager,
    pub clipboard_clip: Option<(TrackKind, Clip)>,
    
    // Undo / Redo stack (depth 200)
    pub undo_stack: Vec<Project>,
    pub redo_stack: Vec<Project>,
    
    // Layout splitter ratios (persisted in settings.json)
    pub top_split_ratio: f32,
    pub left_split_ratio: f32,
    pub right_split_ratio: f32,
}

impl FrameForgeApp {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        Self::new_with_ctx(&cc.egui_ctx)
    }

    pub fn new_with_ctx(ctx: &egui::Context) -> Self {
        egui_extras::install_image_loaders(ctx);
        let theme = Theme::default();
        apply_theme(ctx, &theme);
        load_custom_fonts(ctx);

        let mut toasts = ToastManager::new();
        toasts.info("Welcome to FrameForge — Offline-first Pro NLE");

        let settings_dialog = SettingsDialog::default();
        let top_split_ratio = settings_dialog.settings.top_split_ratio.clamp(0.25, 0.80);
        let left_split_ratio = settings_dialog.settings.left_split_ratio.clamp(0.10, 0.45);
        let right_split_ratio = settings_dialog.settings.right_split_ratio.clamp(0.12, 0.50);
        let mut autosave = AutosaveManager::default();
        autosave.set_interval(settings_dialog.settings.autosave_interval_sec as u64);
        let has_recovery = autosave.has_recovery_data();
        autosave.mark_session_started();

        let mut app = Self {
            project: Project::default(),
            current_project_path: None,
            has_unsaved_changes: false,
            playhead: Playhead::default(),
            autosave,
            bg_worker: BackgroundWorker::spawn(),
            render_engine: RenderEngineThread::spawn(),
            audio_engine: AudioEngine::new(),
            voiceover_recorder: VoiceoverRecorder::new(),
            bg_task_status: None,
            selected_clip_id: None,
            self_test_report: None,
            last_tick_instant: Instant::now(),
            last_rendered_time_us: -1,
            last_rendered_modified: -1,
            last_rendered_quality: PreviewQuality::Half,
            last_rendered_split: None,
            audio_mix_dirty: true,
            media_bin: MediaBinPanel::default(),
            preview: PreviewPanel::default(),
            inspector: InspectorPanel::default(),
            timeline: TimelinePanel::default(),
            new_project_dialog: NewProjectDialog::default(),
            crash_recovery_dialog: CrashRecoveryDialog { is_open: has_recovery },
            relink_dialog: RelinkMediaDialog::default(),
            export_dialog: ExportDialog::default(),
            settings_dialog,
            shortcuts_overlay: ShortcutsOverlay::default(),
            ai_dialog: AiModelsDialog::default(),
            error_dialog: ErrorDialog::default(),
            brush_masks: std::collections::HashMap::new(),
            last_cache_refresh: Instant::now(),
            toasts,
            clipboard_clip: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            top_split_ratio,
            left_split_ratio,
            right_split_ratio,
        };

        app.project.settings.width = app.settings_dialog.settings.default_width;
        app.project.settings.height = app.settings_dialog.settings.default_height;
        app.project.settings.fps = app.settings_dialog.settings.default_fps;
        app.refresh_cache_stats();

        app
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= 200 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.project.clone());
        self.redo_stack.clear();
        self.has_unsaved_changes = true;
        self.audio_mix_dirty = true;
        self.project.modified = chrono::Utc::now().timestamp_micros();
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.project.clone());
            self.project = prev;
            self.audio_mix_dirty = true;
            self.toasts.info("Undo");
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.project.clone());
            self.project = next;
            self.audio_mix_dirty = true;
            self.toasts.info("Redo");
        }
    }

    pub fn seek_playhead(&mut self, time_us: i64) {
        let clamped = time_us.max(0);
        self.playhead.time_us = clamped;
        self.timeline.playhead_us = clamped;
        self.audio_engine.notify_seek(clamped);
    }

    pub fn project_duration_us(&self) -> i64 {
        self.project
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.timeline_start_us + c.duration_us)
            .max()
            .unwrap_or(0)
    }

    pub fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_text = ctx.wants_keyboard_input();
        let input = ctx.input(|i| i.clone());

        if !wants_text {
            let cs = self.settings_dialog.settings.custom_shortcuts.clone();

            // Play/Pause
            if key_pressed_custom(&input, &cs, "play_pause", egui::Key::Space) {
                self.playhead.toggle_play();
                self.preview.is_playing = self.playhead.is_playing;
                self.preview.shuttle = self.playhead.shuttle;
                self.audio_engine.notify_seek(self.playhead.time_us);
            }

            // Shuttle J/K/L
            if key_pressed_custom(&input, &cs, "shuttle_rev", egui::Key::J) && !input.modifiers.command {
                self.playhead.shuttle_j();
                self.preview.is_playing = self.playhead.is_playing;
                self.preview.shuttle = self.playhead.shuttle;
                self.audio_engine.notify_seek(self.playhead.time_us);
            }
            if key_pressed_custom(&input, &cs, "shuttle_stop", egui::Key::K) && !input.modifiers.command {
                self.playhead.shuttle_k();
                self.preview.is_playing = false;
                self.preview.shuttle = self.playhead.shuttle;
            }
            if key_pressed_custom(&input, &cs, "shuttle_fwd", egui::Key::L) && !input.modifiers.command {
                self.playhead.shuttle_l();
                self.preview.is_playing = self.playhead.is_playing;
                self.preview.shuttle = self.playhead.shuttle;
                self.audio_engine.notify_seek(self.playhead.time_us);
            }

            // Frame step
            if input.key_pressed(egui::Key::ArrowLeft) {
                let step = if input.modifiers.shift { 10 } else { 1 };
                let frame_us = (1_000_000.0 / self.project.settings.fps) as i64;
                self.seek_playhead(self.playhead.time_us - step * frame_us);
            }
            if input.key_pressed(egui::Key::ArrowRight) {
                let step = if input.modifiers.shift { 10 } else { 1 };
                let frame_us = (1_000_000.0 / self.project.settings.fps) as i64;
                self.seek_playhead(self.playhead.time_us + step * frame_us);
            }

            // Home / End
            if input.key_pressed(egui::Key::Home) {
                self.seek_playhead(0);
            }
            if input.key_pressed(egui::Key::End) {
                let end_us = self.project_duration_us();
                self.seek_playhead(end_us);
            }

            // Fullscreen preview (and Escape to exit)
            if key_pressed_custom(&input, &cs, "fullscreen", egui::Key::F) && !input.modifiers.command {
                self.preview.fullscreen = !self.preview.fullscreen;
            }
            if input.key_pressed(egui::Key::Escape) && self.preview.fullscreen {
                self.preview.fullscreen = false;
            }

            // In/Out points
            if key_pressed_custom(&input, &cs, "in_point", egui::Key::I) && !input.modifiers.command {
                self.playhead.in_point_us = Some(self.playhead.time_us);
                self.toasts.info("In point set");
            }
            if key_pressed_custom(&input, &cs, "out_point", egui::Key::O) && !input.modifiers.command {
                self.playhead.out_point_us = Some(self.playhead.time_us);
                self.toasts.info("Out point set");
            }

            // Safe guides
            if key_pressed_custom(&input, &cs, "guides", egui::Key::G) && !input.modifiers.command {
                self.preview.show_safe_guides = !self.preview.show_safe_guides;
            }

            // Snapping
            if key_pressed_custom(&input, &cs, "snap", egui::Key::N) && !input.modifiers.command {
                self.timeline.toolbar.snapping_enabled = !self.timeline.toolbar.snapping_enabled;
            }

            // Edit Tools: V, B, Y, U, Z
            if key_pressed_custom(&input, &cs, "tool_select", egui::Key::V) && !input.modifiers.command {
                self.timeline.toolbar.current_tool = EditTool::Select;
            }
            if key_pressed_custom(&input, &cs, "tool_blade", egui::Key::B) && !input.modifiers.command {
                self.timeline.toolbar.current_tool = EditTool::Blade;
            }
            if key_pressed_custom(&input, &cs, "tool_slip", egui::Key::Y) && !input.modifiers.command {
                self.timeline.toolbar.current_tool = EditTool::Slip;
            }
            if key_pressed_custom(&input, &cs, "tool_slide", egui::Key::U) && !input.modifiers.command {
                self.timeline.toolbar.current_tool = EditTool::Slide;
            }
            if key_pressed_custom(&input, &cs, "tool_zoom", egui::Key::Z) && !input.modifiers.command {
                self.timeline.toolbar.current_tool = EditTool::Zoom;
            }

            // Tool / Browser presets 1..9
            for (k, tab) in [
                (egui::Key::Num1, BrowserTab::Media),
                (egui::Key::Num2, BrowserTab::Audio),
                (egui::Key::Num3, BrowserTab::Text),
                (egui::Key::Num4, BrowserTab::Stickers),
                (egui::Key::Num5, BrowserTab::Effects),
                (egui::Key::Num6, BrowserTab::Transitions),
                (egui::Key::Num7, BrowserTab::Filters),
                (egui::Key::Num8, BrowserTab::Luts),
            ] {
                if input.key_pressed(k) && !input.modifiers.command {
                    self.media_bin.current_tab = tab;
                }
            }
            if input.key_pressed(egui::Key::Num9) && !input.modifiers.command {
                self.inspector.current_tab = InspectorTab::Color;
            }

            // Split at playhead
            if key_pressed_custom(&input, &cs, "split", egui::Key::S) && !input.modifiers.command {
                self.push_undo();
                let count = split_at_playhead(&mut self.project, self.playhead.time_us, self.selected_clip_id.as_deref());
                if count > 0 {
                    self.toasts.info(format!("Split {} clip(s)", count));
                }
            }

            // Marker
            if key_pressed_custom(&input, &cs, "marker", egui::Key::M) && !input.modifiers.command {
                self.push_undo();
                let idx = self.project.markers.len() + 1;
                add_marker(&mut self.project, self.playhead.time_us, format!("M{}", idx));
                self.toasts.info("Added marker");
            }

            // Delete (Ripple) / Alt+Delete (Lift) — supports multi-selection (Select All)
            if input.key_pressed(egui::Key::Delete) || input.key_pressed(egui::Key::Backspace) {
                let mut del_ids: Vec<String> = self
                    .project
                    .tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .filter(|c| c.is_selected)
                    .map(|c| c.id.clone())
                    .collect();
                if let Some(ref sel_id) = self.selected_clip_id {
                    if !del_ids.contains(sel_id) {
                        del_ids.push(sel_id.clone());
                    }
                }
                if !del_ids.is_empty() {
                    self.push_undo();
                    let ripple = !input.modifiers.alt && self.timeline.toolbar.ripple_mode;
                    let mut count = 0usize;
                    for id in del_ids {
                        if delete_clip_from_project(&mut self.project, &id, ripple) {
                            count += 1;
                        }
                    }
                    if count > 0 {
                        self.selected_clip_id = None;
                        self.audio_mix_dirty = true;
                        self.toasts.info(if ripple {
                            format!("Ripple deleted {} clip(s)", count)
                        } else {
                            format!("Deleted {} clip(s)", count)
                        });
                    }
                }
            }

            // Copy / Paste / Select All
            if input.modifiers.command && input.key_pressed(egui::Key::C) {
                if let Some(ref sel_id) = self.selected_clip_id.clone() {
                    self.copy_clip_to_clipboard(sel_id);
                }
            }
            if input.modifiers.command && input.key_pressed(egui::Key::V) {
                self.paste_clipboard_clip(0, self.playhead.time_us);
            }
            if input.modifiers.command && input.key_pressed(egui::Key::A) {
                self.select_all_clips();
            }

            // Trim head/tail to playhead: [ and ]
            if key_pressed_custom(&input, &cs, "trim_head", egui::Key::OpenBracket) {
                if let Some(sel_id) = self.selected_clip_id.clone() {
                    self.push_undo();
                    for track in &mut self.project.tracks {
                        if trim_clip_head(track, &sel_id, self.playhead.time_us, false) {
                            break;
                        }
                    }
                }
            }
            if key_pressed_custom(&input, &cs, "trim_tail", egui::Key::CloseBracket) {
                if let Some(sel_id) = self.selected_clip_id.clone() {
                    self.push_undo();
                    for track in &mut self.project.tracks {
                        if trim_clip_tail(track, &sel_id, self.playhead.time_us, false, None) {
                            break;
                        }
                    }
                }
            }

            // Timeline Zoom: Plus / Equals / Minus
            if input.key_pressed(egui::Key::Plus)
                || key_pressed_custom(&input, &cs, "zoom_in", egui::Key::Equals)
            {
                self.timeline.toolbar.zoom_level = (self.timeline.toolbar.zoom_level * 1.25).clamp(5.0, 400.0);
            }
            if key_pressed_custom(&input, &cs, "zoom_out", egui::Key::Minus) {
                self.timeline.toolbar.zoom_level = (self.timeline.toolbar.zoom_level / 1.25).clamp(5.0, 400.0);
            }
        }

        // Duplicate: Ctrl+D
        if input.modifiers.command && input.key_pressed(egui::Key::D) {
            if let Some(sel_id) = self.selected_clip_id.clone() {
                self.push_undo();
                if let Some(new_id) = duplicate_clip(&mut self.project, &sel_id) {
                    self.selected_clip_id = Some(new_id);
                    self.toasts.info("Duplicated clip");
                }
            }
        }

        // Undo / Redo
        if input.modifiers.command && input.key_pressed(egui::Key::Z) {
            if input.modifiers.shift {
                self.redo();
            } else {
                self.undo();
            }
        }
        if input.modifiers.command && input.key_pressed(egui::Key::Y) {
            self.redo();
        }

        // New Project: Ctrl+N
        if input.modifiers.command && input.key_pressed(egui::Key::N) {
            self.new_project_dialog.is_open = true;
        }

        // Open Project: Ctrl+O
        if input.modifiers.command && input.key_pressed(egui::Key::O) {
            self.open_project_dialog();
        }

        // Save: Ctrl+S / Save As: Ctrl+Shift+S
        if input.modifiers.command && input.key_pressed(egui::Key::S) {
            if input.modifiers.shift {
                self.save_project_as_dialog();
            } else {
                self.save_project();
            }
        }

        // Export: Ctrl+E
        if input.modifiers.command && input.key_pressed(egui::Key::E) {
            self.export_dialog.sync_from_project(&self.project);
            self.export_dialog.is_open = true;
        }

        // Import: Ctrl+I
        if input.modifiers.command && input.key_pressed(egui::Key::I) {
            self.import_files_dialog();
        }

        // Shortcuts overlay: ? or F1
        let help_cs = self.settings_dialog.settings.custom_shortcuts.clone();
        if key_pressed_custom(&input, &help_cs, "help_overlay", egui::Key::F1)
            || (!wants_text && input.modifiers.shift && input.key_pressed(egui::Key::Slash))
        {
            self.shortcuts_overlay.is_open = !self.shortcuts_overlay.is_open;
        }
    }

    pub fn open_project_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("FrameForge Project", &["ffproj"])
            .pick_file()
        {
            self.open_project_path(path);
        }
    }

    pub fn open_project_path(&mut self, path: PathBuf) {
        match load_project_from_file(&path) {
            Ok(proj) => {
                self.media_bin.thumb_textures.clear();
                self.media_bin.sheet_textures.clear();
                self.media_bin.waveform_cache.clear();
                self.undo_stack.clear();
                self.redo_stack.clear();
                self.selected_clip_id = None;
                self.project = proj;
                self.current_project_path = Some(path.clone());
                self.has_unsaved_changes = false;
                self.audio_mix_dirty = true;
                self.preload_project_audio();
                self.settings_dialog.settings.push_recent_project(path.clone());

                let missing = find_missing_media_ids(&self.project);
                if !missing.is_empty() {
                    self.relink_dialog.missing_asset_ids = missing;
                    self.relink_dialog.is_open = true;
                    self.toasts.warning("Project opened with missing media files");
                } else {
                    self.toasts.success(format!("Opened {}", path.display()));
                }
            }
            Err(e) => {
                self.toasts.error(format!("Failed to open project: {}", e));
            }
        }
    }

    pub fn save_project(&mut self) {
        if let Some(ref path) = self.current_project_path {
            self.project.modified = chrono::Utc::now().timestamp_micros();
            match save_project_to_file(&self.project, path) {
                Ok(()) => {
                    let _ = self.autosave.save_snapshot(&self.project);
                    self.has_unsaved_changes = false;
                    self.settings_dialog.settings.push_recent_project(path.clone());
                    self.toasts.success(format!("Saved {}", path.display()));
                }
                Err(e) => self.toasts.error(format!("Save failed: {}", e)),
            }
        } else {
            self.save_project_as_dialog();
        }
    }

    pub fn save_project_as_dialog(&mut self) {
        let default_name = format!("{}.ffproj", self.project.name.replace(' ', "_"));
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("FrameForge Project", &["ffproj"])
            .set_file_name(&default_name)
            .save_file()
        {
            self.project.modified = chrono::Utc::now().timestamp_micros();
            match save_project_to_file(&self.project, &path) {
                Ok(()) => {
                    self.current_project_path = Some(path.clone());
                    let _ = self.autosave.save_snapshot(&self.project);
                    self.has_unsaved_changes = false;
                    self.settings_dialog.settings.push_recent_project(path.clone());
                    self.toasts.success(format!("Saved {}", path.display()));
                }
                Err(e) => self.toasts.error(format!("Save As failed: {}", e)),
            }
        }
    }

    pub fn import_files_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("Media Files", FfmpegEngine::supported_extensions())
            .pick_files()
        {
            for path in paths {
                self.enqueue_import(path);
            }
        }
    }

    pub fn enqueue_import(&mut self, path: PathBuf) {
        if !FfmpegEngine::is_supported_media_file(&path) {
            self.toasts.warning(format!("Unsupported media format: {}", path.display()));
            return;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("media").to_string();
        self.toasts.info(format!("Importing {}...", name));
        let _ = self.bg_worker.tx.send(BgJob::ImportMedia {
            path,
            cache_dir: self.settings_dialog.settings.cache_directory.clone(),
            auto_proxy: self.settings_dialog.settings.auto_generate_proxies,
        });
    }

    pub fn poll_background_events(&mut self, ctx: &egui::Context) {
        let mut received_any = false;
        while let Ok(evt) = self.bg_worker.rx.try_recv() {
            received_any = true;
            match evt {
                BgEvent::MediaImported(Ok(asset)) => {
                    let name = asset.display_name();
                    self.push_undo();
                    self.project.media.push(asset);
                    self.project.modified = chrono::Utc::now().timestamp_micros();
                    self.toasts.success(format!("Imported {}", name));
                }
                BgEvent::MediaImported(Err(e)) => {
                    self.toasts.error(format!("Import failed: {}", e));
                }
                BgEvent::MediaReplaced { asset_id, result } => match result {
                    Ok(new_asset) => {
                        self.push_undo();
                        self.media_bin.invalidate_asset_caches(&asset_id);
                        if let Some(existing) = self.project.media.iter_mut().find(|a| a.id == asset_id) {
                            *existing = new_asset;
                        }
                        self.toasts.success("Media asset replaced cleanly");
                    }
                    Err(e) => {
                        self.toasts.error(format!("Replace failed: {}", e));
                    }
                },
                BgEvent::ThumbnailReady {
                    asset_id,
                    thumb_path,
                    contact_sheet_path,
                } => {
                    if let Some(asset) = self.project.media.iter_mut().find(|a| a.id == asset_id) {
                        asset.thumbnail_path = Some(thumb_path);
                        asset.contact_sheet_path = contact_sheet_path;
                    }
                }
                BgEvent::WaveformReady {
                    asset_id,
                    waveform_path,
                    peaks,
                } => {
                    if let Some(asset) = self.project.media.iter_mut().find(|a| a.id == asset_id) {
                        asset.waveform_path = Some(waveform_path);
                    }
                    self.media_bin.waveform_cache.insert(asset_id, peaks);
                }
                BgEvent::AudioPcmReady { asset_id, samples } => {
                    self.audio_engine.insert_cached_pcm(asset_id, samples);
                    self.audio_mix_dirty = true;
                }
                BgEvent::ExtractedAudioReady {
                    src_clip_id,
                    timeline_start_us,
                    asset,
                } => {
                    log::info!("Extracted audio for clip {}", src_clip_id);
                    self.push_undo();
                    let aid = asset.id.clone();
                    let dur = asset.duration_us.max(100_000);
                    self.project.media.push(asset);
                    let ti = if let Some(idx) = self.project.tracks.iter().position(|t| t.kind == TrackKind::Audio) {
                        idx
                    } else {
                        self.project.tracks.push(Track::new(TrackKind::Audio, "Audio 1"));
                        self.project.tracks.len() - 1
                    };
                    let mut ac = Clip::new_video(&aid, dur);
                    ac.timeline_start_us = timeline_start_us;
                    self.project.tracks[ti].clips.push(ac);
                    self.audio_mix_dirty = true;
                }
                BgEvent::TtsAudioReady {
                    timeline_start_us,
                    asset,
                } => {
                    self.push_undo();
                    let aid = asset.id.clone();
                    let dur = asset.duration_us.max(100_000);
                    self.project.media.push(asset);
                    let ti = if let Some(idx) = self.project.tracks.iter().position(|t| t.kind == TrackKind::Audio) {
                        idx
                    } else {
                        self.project.tracks.push(Track::new(TrackKind::Audio, "Audio 1"));
                        self.project.tracks.len() - 1
                    };
                    let mut ac = Clip::new_video(&aid, dur);
                    ac.timeline_start_us = timeline_start_us;
                    self.project.tracks[ti].clips.push(ac);
                    self.audio_mix_dirty = true;
                }
                BgEvent::AutoCaptionsReady {
                    segments,
                    status_message,
                } => {
                    self.push_undo();
                    self.project.captions.segments = segments;
                    self.project.modified = chrono::Utc::now().timestamp_micros();
                    self.toasts.info(status_message);
                }
                BgEvent::MotionTrackReady {
                    src_clip_id,
                    points,
                } => {
                    log::info!("Motion track finished for clip {} ({} pts)", src_clip_id, points.len());
                    self.inspector.last_tracked_points = points;
                }
                BgEvent::StabilizedMediaReady { src_clip_id, asset } => {
                    self.push_undo();
                    let new_aid = asset.id.clone();
                    self.project.media.push(asset);
                    for track in &mut self.project.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == src_clip_id) {
                            clip.asset_id = Some(new_aid.clone());
                            break;
                        }
                    }
                    self.project.modified = chrono::Utc::now().timestamp_micros();
                }
                BgEvent::ReversedMediaReady { src_clip_id, asset } => {
                    self.push_undo();
                    let new_aid = asset.id.clone();
                    self.project.media.push(asset);
                    for track in &mut self.project.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == src_clip_id) {
                            clip.asset_id = Some(new_aid.clone());
                            clip.speed.reverse = false;
                            break;
                        }
                    }
                    self.audio_mix_dirty = true;
                }
                BgEvent::ProxyReady {
                    asset_id,
                    proxy_path,
                } => {
                    if let Some(asset) = self.project.media.iter_mut().find(|a| a.id == asset_id) {
                        asset.proxy_path = Some(proxy_path);
                    }
                }
                BgEvent::TaskProgress { label, progress } => {
                    if progress >= 1.0 || label.is_empty() {
                        self.bg_task_status = None;
                    } else {
                        self.bg_task_status = Some((label, progress));
                    }
                }
                BgEvent::ToastInfo(m) => self.toasts.info(m),
                BgEvent::ToastSuccess(m) => self.toasts.success(m),
                BgEvent::ToastError(m) => {
                    if let Some((what, err_line)) = m.split_once(": ") {
                        self.error_dialog.open_error(
                            "Media / FFmpeg Error",
                            what.to_string(),
                            Some(err_line.to_string()),
                        );
                    }
                    self.toasts.error(m);
                }
            }
        }
        if received_any || self.bg_task_status.is_some() {
            ctx.request_repaint();
        }
    }

    fn refresh_cache_stats(&mut self) {
        let cache = MediaCache::new(
            self.settings_dialog.settings.cache_directory.clone(),
            self.settings_dialog.settings.max_cache_size_gb,
        );
        cache.evict_if_needed();
        self.timeline.cached_bytes = cache.current_size_bytes();
        self.timeline.max_cache_gb = self.settings_dialog.settings.max_cache_size_gb;
    }

    pub fn add_asset_to_timeline(&mut self, asset_id: &str) {
        let Some(asset) = self.project.media.iter().find(|a| a.id == asset_id).cloned() else {
            return;
        };
        self.push_undo();

        let target_kind = match asset.kind {
            MediaKind::Audio => TrackKind::Audio,
            _ => TrackKind::Video,
        };

        let track_idx = if let Some(idx) = self.project.tracks.iter().position(|t| t.kind == target_kind) {
            idx
        } else {
            let name = match target_kind {
                TrackKind::Audio => "Audio 1",
                _ => "Video 1",
            };
            self.project.tracks.push(Track::new(target_kind, name));
            self.project.tracks.len() - 1
        };

        let start_us = self.project.tracks[track_idx]
            .clips
            .iter()
            .map(|c| c.timeline_start_us + c.duration_us)
            .max()
            .unwrap_or(0);

        let mut clip = Clip::new_video(&asset.id, asset.duration_us.max(1_000_000));
        clip.timeline_start_us = start_us;
        self.selected_clip_id = Some(clip.id.clone());
        self.project.tracks[track_idx].clips.push(clip);
        self.project.modified = chrono::Utc::now().timestamp_micros();
        self.toasts.success(format!("Added {} to timeline", asset.display_name()));
    }

    pub fn handle_media_bin_actions(&mut self, actions: Vec<MediaBinAction>) {
        for action in actions {
            match action {
                MediaBinAction::ImportFiles => self.import_files_dialog(),
                MediaBinAction::AddAssetToTimeline(asset_id) => {
                    self.add_asset_to_timeline(&asset_id);
                }
                MediaBinAction::RenameAsset { asset_id, new_name } => {
                    self.push_undo();
                    if let Some(asset) = self.project.media.iter_mut().find(|a| a.id == asset_id) {
                        asset.name = new_name;
                    }
                    self.toasts.info("Renamed media item");
                }
                MediaBinAction::ReplaceAsset(asset_id) => {
                    if let Some(new_path) = rfd::FileDialog::new()
                        .add_filter("Media Files", FfmpegEngine::supported_extensions())
                        .pick_file()
                    {
                        self.toasts.info("Replacing media asset...");
                        let _ = self.bg_worker.tx.send(BgJob::ReplaceMedia {
                            asset_id,
                            new_path,
                            cache_dir: self.settings_dialog.settings.cache_directory.clone(),
                            auto_proxy: self.settings_dialog.settings.auto_generate_proxies,
                        });
                    }
                }
                MediaBinAction::RemoveAsset(asset_id) => {
                    self.push_undo();
                    self.media_bin.invalidate_asset_caches(&asset_id);
                    self.project.media.retain(|a| a.id != asset_id);
                    for track in &mut self.project.tracks {
                        track.clips.retain(|c| c.asset_id.as_deref() != Some(&asset_id));
                    }
                    self.toasts.info("Removed media asset");
                }
                MediaBinAction::RevealInFolder(path) => {
                    #[cfg(target_os = "windows")]
                    {
                        let mut cmd = std::process::Command::new("explorer.exe");
                        cmd.arg(format!("/select,{}", path.display()));
                        let _ = cmd.spawn();
                    }
                }
                MediaBinAction::GenerateProxy(asset_id) => {
                    if let Some(asset) = self.project.media.iter().find(|a| a.id == asset_id) {
                        let _ = self.bg_worker.tx.send(BgJob::GenerateProxy {
                            asset_id,
                            path: asset.path.clone(),
                            cache_dir: self.settings_dialog.settings.cache_directory.clone(),
                        });
                        self.toasts.info("Generating 540p proxy...");
                    }
                }
                MediaBinAction::AddTextPreset { name, spec } => {
                    self.push_undo();
                    let track_idx = if let Some(idx) = self.project.tracks.iter().position(|t| t.kind == TrackKind::Text) {
                        idx
                    } else {
                        self.project.tracks.push(Track::new(TrackKind::Text, "Text 1"));
                        self.project.tracks.len() - 1
                    };
                    let mut clip = Clip::new_text("", 3_000_000);
                    clip.text = Some(spec);
                    clip.timeline_start_us = self.timeline.playhead_us;
                    self.selected_clip_id = Some(clip.id.clone());
                    self.project.tracks[track_idx].clips.push(clip);
                    self.toasts.success(format!("Added text preset: {}", name));
                }
                MediaBinAction::AddSticker { id, path, is_animated } => {
                    self.push_undo();
                    let track_idx = if let Some(idx) = self.project.tracks.iter().position(|t| t.kind == TrackKind::Sticker) {
                        idx
                    } else {
                        self.project.tracks.push(Track::new(TrackKind::Sticker, "Sticker 1"));
                        self.project.tracks.len() - 1
                    };
                    let mut clip = Clip::new_video("", 3_000_000);
                    clip.asset_id = None;
                    clip.timeline_start_us = self.timeline.playhead_us;
                    clip.sticker = Some(crate::project::model::StickerSpec {
                        sticker_id: id.clone(),
                        path,
                        is_animated,
                        fps: 15.0,
                    });
                    self.selected_clip_id = Some(clip.id.clone());
                    self.project.tracks[track_idx].clips.push(clip);
                    self.toasts.success(format!("Added sticker: {}", id));
                }
                MediaBinAction::ImportStickerFile => {
                    if let Some(files) = rfd::FileDialog::new()
                        .add_filter("Stickers", &["png", "webp", "gif", "svg"])
                        .pick_files()
                    {
                        self.push_undo();
                        let track_idx = if let Some(idx) = self.project.tracks.iter().position(|t| t.kind == TrackKind::Sticker) {
                            idx
                        } else {
                            self.project.tracks.push(Track::new(TrackKind::Sticker, "Sticker 1"));
                            self.project.tracks.len() - 1
                        };
                        let mut offset_us = 0i64;
                        for path in files {
                            let is_anim = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .map(|e| e.eq_ignore_ascii_case("gif"))
                                .unwrap_or(false);
                            let stem = path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("Sticker")
                                .to_string();
                            let mut clip = Clip::new_video("", 3_000_000);
                            clip.asset_id = None;
                            clip.timeline_start_us = self.timeline.playhead_us + offset_us;
                            clip.sticker = Some(crate::project::model::StickerSpec {
                                sticker_id: stem.clone(),
                                path,
                                is_animated: is_anim,
                                fps: 15.0,
                            });
                            self.selected_clip_id = Some(clip.id.clone());
                            self.project.tracks[track_idx].clips.push(clip);
                            offset_us += 3_000_000;
                        }
                        self.toasts.success("Imported sticker(s) onto Sticker track");
                    }
                }
                MediaBinAction::ApplyEffectToSelected { effect_id } => {
                    if let Some(sel_id) = self.selected_clip_id.clone() {
                        self.push_undo();
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == sel_id) {
                                clip.effects.push(crate::project::model::EffectInstance {
                                    effect_id: effect_id.clone(),
                                    enabled: true,
                                    intensity: 1.0,
                                    params: std::collections::HashMap::new(),
                                    keyframes: Vec::new(),
                                });
                                self.toasts.success(format!("Applied effect {}", effect_id));
                            }
                        }
                    } else {
                        self.toasts.warning("Select a clip on the timeline first");
                    }
                }
                MediaBinAction::ApplyTransitionToSelected { transition_id } => {
                    if let Some(sel_id) = self.selected_clip_id.clone() {
                        self.push_undo();
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == sel_id) {
                                clip.transition_in = Some(crate::project::model::TransitionSpec {
                                    transition_id: transition_id.clone(),
                                    duration_us: 500_000,
                                    direction: "left".to_string(),
                                });
                                self.toasts.success(format!("Applied transition {}", transition_id));
                            }
                        }
                    } else {
                        self.toasts.warning("Select a clip on the timeline first");
                    }
                }
                MediaBinAction::ApplyFilterToSelected { filter_name } => {
                    if let Some(sel_id) = self.selected_clip_id.clone() {
                        self.push_undo();
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == sel_id) {
                                clip.effects.push(crate::project::model::EffectInstance {
                                    effect_id: format!("filter:{}", filter_name),
                                    enabled: true,
                                    intensity: 1.0,
                                    params: std::collections::HashMap::new(),
                                    keyframes: Vec::new(),
                                });
                                self.toasts.success(format!("Applied filter {}", filter_name));
                            }
                        }
                    } else {
                        self.toasts.warning("Select a clip on the timeline first");
                    }
                }
                MediaBinAction::ApplyLutToSelected { lut_name, lut_path } => {
                    if let Some(sel_id) = self.selected_clip_id.clone() {
                        self.push_undo();
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == sel_id) {
                                let mut params = std::collections::HashMap::new();
                                params.insert(
                                    "lut_path".to_string(),
                                    crate::project::model::PropertyValue::String(lut_path.to_string_lossy().to_string()),
                                );
                                clip.effects.push(crate::project::model::EffectInstance {
                                    effect_id: format!("lut:{}", lut_name),
                                    enabled: true,
                                    intensity: 1.0,
                                    params,
                                    keyframes: Vec::new(),
                                });
                                self.toasts.success(format!("Applied 3D LUT {}", lut_name));
                            }
                        }
                    } else {
                        self.toasts.warning("Select a clip on the timeline first");
                    }
                }
                MediaBinAction::StartVoiceoverOrTts => {
                    self.inspector.current_tab = crate::ui::panels::InspectorTab::Audio;
                    self.toasts.info("Switched Inspector to Audio / Voiceover");
                }
            }
        }
    }

    pub fn preload_project_audio(&self) {
        for asset in &self.project.media {
            if (asset.has_audio || asset.kind == MediaKind::Audio)
                && asset.path.exists()
                && !self.audio_engine.has_cached_pcm(&asset.id)
            {
                let _ = self.bg_worker.tx.send(BgJob::DecodeAudioPcm {
                    asset_id: asset.id.clone(),
                    path: asset.path.clone(),
                });
            }
        }
    }

    pub fn update_playback_clock(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt_sec = (now - self.last_tick_instant).as_secs_f64().min(0.1);
        self.last_tick_instant = now;

        if self.playhead.is_playing {
            let rate = self.playhead.shuttle.rate();
            let delta_us = (dt_sec * 1_000_000.0 * rate) as i64;
            let mut next_us = self.playhead.time_us + delta_us;

            if let (Some(in_us), Some(out_us)) = (self.playhead.in_point_us, self.playhead.out_point_us) {
                if out_us > in_us {
                    if rate > 0.0 && next_us >= out_us {
                        next_us = in_us;
                        self.audio_engine.notify_seek(next_us);
                    } else if rate < 0.0 && next_us <= in_us {
                        next_us = out_us;
                        self.audio_engine.notify_seek(next_us);
                    }
                }
            } else {
                let dur = self.project_duration_us();
                if rate > 0.0 && dur > 0 && next_us >= dur {
                    next_us = dur;
                    self.playhead.is_playing = false;
                    self.playhead.shuttle = ShuttleSpeed::Pause;
                    self.preview.is_playing = false;
                    self.preview.shuttle = ShuttleSpeed::Pause;
                } else if next_us <= 0 {
                    next_us = 0;
                    if rate < 0.0 {
                        self.playhead.is_playing = false;
                        self.playhead.shuttle = ShuttleSpeed::Pause;
                        self.preview.is_playing = false;
                        self.preview.shuttle = ShuttleSpeed::Pause;
                    }
                }
            }

            self.playhead.time_us = next_us.max(0);
            self.timeline.playhead_us = self.playhead.time_us;
            ctx.request_repaint();
        }

        if self.audio_mix_dirty {
            self.audio_engine.sync_project_audio(&self.project);
            self.audio_mix_dirty = false;
        }
        self.audio_engine.set_transport(
            self.playhead.is_playing,
            self.playhead.time_us,
            self.playhead.shuttle.rate() as f32,
        );

        // Poll ready rendered preview frames from compositor thread
        let mut latest_frame = None;
        while let Ok(frame) = self.render_engine.rx.try_recv() {
            latest_frame = Some(frame);
        }
        if let Some(frame) = latest_frame {
            self.preview.update_frame(ctx, &frame);
        }

        // Dispatch render request if playhead, project, quality, or split compare changed
        let split_opt = if self.preview.show_split_compare {
            Some(self.preview.split_position)
        } else {
            None
        };
        if self.last_rendered_time_us != self.playhead.time_us
            || self.last_rendered_modified != self.project.modified
            || self.last_rendered_quality != self.preview.quality
            || self.last_rendered_split != split_opt
        {
            let div = self.preview.quality.scale_divisor().max(1);
            let target_w = ((self.project.settings.width / div).max(160) / 2) * 2;
            let target_h = ((self.project.settings.height / div).max(90) / 2) * 2;
            let _ = self.render_engine.tx.send(RenderRequestMsg {
                project: self.project.clone(),
                time_us: self.playhead.time_us,
                target_w,
                target_h,
                prefer_proxy: self.settings_dialog.settings.auto_generate_proxies,
                use_gpu: self.settings_dialog.settings.use_gpu_compositor,
                before_after_split: split_opt,
            });
            self.last_rendered_time_us = self.playhead.time_us;
            self.last_rendered_modified = self.project.modified;
            self.last_rendered_quality = self.preview.quality;
            self.last_rendered_split = split_opt;
        }
    }

    pub fn handle_preview_actions(&mut self, actions: Vec<PreviewAction>) {
        let frame_us = (1_000_000.0 / self.project.settings.fps.max(1.0)) as i64;
        for action in actions {
            match action {
                PreviewAction::TogglePlay => {
                    self.playhead.toggle_play();
                    self.preview.is_playing = self.playhead.is_playing;
                    self.preview.shuttle = self.playhead.shuttle;
                    self.audio_engine.notify_seek(self.playhead.time_us);
                }
                PreviewAction::StepFrames(n) => {
                    self.playhead.is_playing = false;
                    self.playhead.shuttle = ShuttleSpeed::Pause;
                    self.preview.is_playing = false;
                    self.preview.shuttle = ShuttleSpeed::Pause;
                    self.seek_playhead(self.playhead.time_us + n * frame_us);
                }
                PreviewAction::JumpStart => {
                    self.seek_playhead(0);
                }
                PreviewAction::JumpEnd => {
                    let end = self.project_duration_us();
                    self.seek_playhead(end);
                }
                PreviewAction::ScrubDeltaSec(sec) => {
                    let delta = (sec as f64 * 1_000_000.0) as i64;
                    self.seek_playhead(self.playhead.time_us + delta);
                }
                PreviewAction::ToggleFullscreen => {
                    self.preview.fullscreen = !self.preview.fullscreen;
                }
                PreviewAction::DragSelectedPosition { dx_pct, dy_pct } => {
                    if let Some(ref sel_id) = self.selected_clip_id {
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| &c.id == sel_id) {
                                clip.transform.x = (clip.transform.x + dx_pct).clamp(-200.0, 200.0);
                                clip.transform.y = (clip.transform.y + dy_pct).clamp(-200.0, 200.0);
                                self.project.modified = chrono::Utc::now().timestamp_micros();
                                break;
                            }
                        }
                    }
                }
                PreviewAction::SetSelectedAnchor { ax, ay } => {
                    if let Some(ref sel_id) = self.selected_clip_id {
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| &c.id == sel_id) {
                                clip.transform.anchor_x = ax;
                                clip.transform.anchor_y = ay;
                                self.project.modified = chrono::Utc::now().timestamp_micros();
                                break;
                            }
                        }
                    }
                }
                PreviewAction::EyedropColor(rgb) => {
                    if let Some(sel_id) = self.selected_clip_id.clone() {
                        self.push_undo();
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == sel_id) {
                                let idx = crate::ui::panels::inspector::ensure_special_effect(clip, "chroma_key");
                                let eff = &mut clip.effects[idx];
                                eff.enabled = true;
                                eff.intensity = 1.0;
                                eff.params.insert("key_r".into(), crate::project::model::PropertyValue::Float(rgb[0]));
                                eff.params.insert("key_g".into(), crate::project::model::PropertyValue::Float(rgb[1]));
                                eff.params.insert("key_b".into(), crate::project::model::PropertyValue::Float(rgb[2]));
                                self.project.modified = chrono::Utc::now().timestamp_micros().max(self.project.modified + 1);
                                self.toasts.success("Picked Chroma Key color from preview");
                                break;
                            }
                        }
                    }
                }
                PreviewAction::BrushStroke {
                    u,
                    v,
                    radius_norm,
                    add,
                } => {
                    if let Some(sel_id) = self.selected_clip_id.clone() {
                        let cache_dir = self.settings_dialog.settings.cache_directory.clone();
                        let mask_path = crate::ai::MattingEngine::brush_mask_path(&cache_dir, &sel_id);
                        let mw = 128u32;
                        let mh = 128u32;
                        let buf = self.brush_masks.entry(sel_id.clone()).or_insert_with(|| {
                            crate::ai::MattingEngine::load_brush_mask(&mask_path)
                                .unwrap_or_else(|| vec![0i8; (mw * mh) as usize])
                        });
                        crate::ai::MattingEngine::paint_brush_stroke(buf, mw, mh, u, v, radius_norm, add);
                        crate::ai::MattingEngine::save_brush_mask(&mask_path, buf);
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == sel_id) {
                                let idx = crate::ui::panels::inspector::ensure_special_effect(clip, "ai_cutout");
                                let eff = &mut clip.effects[idx];
                                eff.enabled = true;
                                eff.params.insert(
                                    "brush_mask_path".into(),
                                    crate::project::model::PropertyValue::String(
                                        mask_path.to_string_lossy().to_string(),
                                    ),
                                );
                                eff.params.insert("brush_w".into(), crate::project::model::PropertyValue::Int(mw as i64));
                                eff.params.insert("brush_h".into(), crate::project::model::PropertyValue::Int(mh as i64));
                                break;
                            }
                        }
                        self.project.modified = chrono::Utc::now().timestamp_micros();
                    }
                }
            }
        }
    }

    pub fn handle_inspector_actions(&mut self, actions: Vec<InspectorAction>) {
        for act in actions {
            match act {
                InspectorAction::JumpPlayheadUs(t) => self.seek_playhead(t),
                InspectorAction::PushUndo => self.push_undo(),
                InspectorAction::ProjectMutated => {
                    self.audio_mix_dirty = true;
                    self.project.modified = chrono::Utc::now().timestamp_micros().max(self.project.modified + 1);
                }
                InspectorAction::ActivateEyedropper => {
                    self.preview.eyedropper_active = true;
                    self.toasts.info("Click on preview to pick Chroma Key color");
                }
                InspectorAction::InsertFreezeFrame => {
                    self.toasts.success("Inserted 2.0s Freeze Frame at playhead");
                }
                InspectorAction::RenderReverseClip { clip_id } => {
                    let info = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.as_ref())
                        .and_then(|aid| self.project.media.iter().find(|m| &m.id == aid))
                        .map(|m| (m.path.clone(), m.has_audio));
                    if let Some((src_path, has_audio)) = info {
                        let out_mp4 = self
                            .settings_dialog
                            .settings
                            .cache_directory
                            .join("reversed")
                            .join(format!("{}_rev.mp4", clip_id));
                        let _ = self.bg_worker.tx.send(BgJob::ReverseClip {
                            src_clip_id: clip_id,
                            src_path,
                            has_audio,
                            out_mp4,
                        });
                        self.toasts.info("Rendering reversed clip in background...");
                    }
                }
                InspectorAction::NormalizeClipAudio { clip_id } => {
                    let aid_opt = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.clone());
                    if let Some(aid) = aid_opt {
                        if let Some(pcm) = self.audio_engine.get_cached_pcm(&aid) {
                            let gain_db = normalize_gain_db(&pcm);
                            self.push_undo();
                            for t in &mut self.project.tracks {
                                if let Some(c) = t.clips.iter_mut().find(|c| c.id == clip_id) {
                                    let mut fx = parse_audio_fx_from_clip(c);
                                    fx.volume_db = gain_db;
                                    write_audio_fx_to_clip(c, &fx);
                                }
                            }
                            self.audio_mix_dirty = true;
                            self.toasts.success(format!("Normalized audio to -1.0 dB ({:+.1} dB)", gain_db));
                        } else {
                            self.toasts.warning("Audio PCM still loading; try again in a moment");
                        }
                    }
                }
                InspectorAction::ExtractClipAudio { clip_id } => {
                    let info = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| {
                            c.asset_id.as_ref().and_then(|aid| {
                                self.project.media.iter().find(|m| &m.id == aid).map(|m| {
                                    (m.path.clone(), c.timeline_start_us)
                                })
                            })
                        });
                    if let Some((src_path, tl_start)) = info {
                        let out_wav = self
                            .settings_dialog
                            .settings
                            .cache_directory
                            .join("extracted")
                            .join(format!("{}_audio.wav", clip_id));
                        let _ = self.bg_worker.tx.send(BgJob::ExtractAudio {
                            src_clip_id: clip_id,
                            src_path,
                            out_wav,
                            timeline_start_us: tl_start,
                        });
                        self.toasts.info("Extracting audio track...");
                    }
                }
                InspectorAction::DetectClipBeats { clip_id } => {
                    let info = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.clone().map(|aid| (aid, c.timeline_start_us, c.duration_us)));
                    if let Some((aid, tl_start, dur)) = info {
                        if let Some(pcm) = self.audio_engine.get_cached_pcm(&aid) {
                            let raw_beats = detect_beats_us(&pcm, 0.6);
                            self.push_undo();
                            let mut added = 0usize;
                            for b in raw_beats {
                                if b <= dur {
                                    self.project.beat_markers_us.push(tl_start + b);
                                    added += 1;
                                }
                            }
                            self.project.beat_markers_us.sort();
                            self.project.beat_markers_us.dedup();
                            self.toasts.success(format!("Detected {} beat marker(s)", added));
                        } else {
                            self.toasts.warning("Audio PCM not cached yet");
                        }
                    }
                }
                InspectorAction::ToggleVoiceoverRecord => {
                    if self.voiceover_recorder.is_recording() {
                        let wav_path = self
                            .settings_dialog
                            .settings
                            .cache_directory
                            .join("voiceovers")
                            .join(format!("vo_{}.wav", chrono::Utc::now().timestamp_millis()));
                        match self.voiceover_recorder.stop_and_save_wav(&wav_path) {
                            Ok(_) => {
                                self.enqueue_import(wav_path);
                                self.toasts.success("Saved voiceover recording");
                            }
                            Err(e) => self.toasts.error(format!("Voiceover save error: {}", e)),
                        }
                    } else if let Err(e) = self.voiceover_recorder.start_recording() {
                        self.toasts.error(e);
                    } else {
                        self.toasts.info("Recording microphone voiceover...");
                    }
                }
                InspectorAction::GenerateTtsForClip { clip_id, voice, rate } => {
                    let found = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| {
                            c.text.as_ref().map(|ts| {
                                let combined: String = ts
                                    .blocks
                                    .iter()
                                    .map(|b| b.text.trim())
                                    .filter(|s| !s.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(". ");
                                (combined, c.timeline_start_us)
                            })
                        });
                    if let Some((text, tl_start)) = found {
                        if text.is_empty() {
                            self.toasts.warning("Text clip is empty");
                        } else {
                            let out_wav = self
                                .settings_dialog
                                .settings
                                .cache_directory
                                .join("tts")
                                .join(format!("tts_{}.wav", chrono::Utc::now().timestamp_millis()));
                            let _ = self.bg_worker.tx.send(BgJob::GenerateTts {
                                text,
                                voice,
                                rate,
                                out_wav,
                                timeline_start_us: tl_start,
                            });
                            self.toasts.info("Generating Windows SAPI TTS audio...");
                        }
                    }
                }
                InspectorAction::ImportSrtCaptions => {
                    if let Some(path) = rfd::FileDialog::new().add_filter("SRT Subtitles", &["srt"]).pick_file() {
                        match crate::text::import_srt(&path) {
                            Ok(segs) => {
                                self.push_undo();
                                let cnt = segs.len();
                                self.project.captions.segments = segs;
                                self.toasts.success(format!("Imported {} SRT caption segments", cnt));
                            }
                            Err(e) => self.toasts.error(e),
                        }
                    }
                }
                InspectorAction::ExportSrtCaptions => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SRT Subtitles", &["srt"])
                        .set_file_name("captions.srt")
                        .save_file()
                    {
                        match crate::text::export_srt(&self.project.captions.segments, &path) {
                            Ok(()) => self.toasts.success("Exported SRT captions"),
                            Err(e) => self.toasts.error(format!("SRT export failed: {}", e)),
                        }
                    }
                }
                InspectorAction::ImportAssCaptions => {
                    if let Some(path) = rfd::FileDialog::new().add_filter("ASS Subtitles", &["ass", "ssa"]).pick_file() {
                        match crate::text::import_ass(&path) {
                            Ok(segs) => {
                                self.push_undo();
                                let cnt = segs.len();
                                self.project.captions.segments = segs;
                                self.toasts.success(format!("Imported {} ASS caption segments", cnt));
                            }
                            Err(e) => self.toasts.error(e),
                        }
                    }
                }
                InspectorAction::ExportAssCaptions => {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("ASS Subtitles", &["ass"])
                        .set_file_name("captions.ass")
                        .save_file()
                    {
                        match crate::text::export_ass(
                            &self.project.captions.segments,
                            self.project.settings.width,
                            self.project.settings.height,
                            &path,
                        ) {
                            Ok(()) => self.toasts.success("Exported ASS captions"),
                            Err(e) => self.toasts.error(format!("ASS export failed: {}", e)),
                        }
                    }
                }
                InspectorAction::GenerateAutoCaptions => {
                    self.trigger_auto_captions();
                }
                InspectorAction::OpenAiModelsDialog => {
                    self.ai_dialog.open = true;
                }
                InspectorAction::SetBrushRefine { mode, radius } => {
                    self.preview.brush_mode = mode;
                    self.preview.brush_radius_norm = radius;
                }
                InspectorAction::ClearCutoutBrushMask { clip_id } => {
                    self.brush_masks.remove(&clip_id);
                    let mask_path = crate::ai::MattingEngine::brush_mask_path(
                        &self.settings_dialog.settings.cache_directory,
                        &clip_id,
                    );
                    let _ = std::fs::remove_file(&mask_path);
                    for track in &mut self.project.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            let idx = crate::ui::panels::inspector::ensure_special_effect(clip, "ai_cutout");
                            clip.effects[idx].params.remove("brush_mask_path");
                            break;
                        }
                    }
                    self.project.modified = chrono::Utc::now().timestamp_micros();
                    self.toasts.info("Cleared manual cutout brush mask");
                }
                InspectorAction::RunMotionTrack { clip_id, norm_roi } => {
                    let found = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| {
                            c.asset_id.as_ref().and_then(|aid| {
                                self.project
                                    .media
                                    .iter()
                                    .find(|m| &m.id == aid)
                                    .map(|m| (m.clone(), c.source_in_us, c.source_in_us + c.duration_us))
                            })
                        });
                    if let Some((asset, start_us, end_us)) = found {
                        let _ = self.bg_worker.tx.send(BgJob::MotionTrack {
                            src_clip_id: clip_id,
                            asset,
                            start_us,
                            end_us,
                            norm_roi,
                        });
                        self.toasts.info("Running MAD motion tracking in background...");
                    } else {
                        self.toasts.warning("Select a video clip to motion track");
                    }
                }
                InspectorAction::AttachClipToLastTrack { clip_id, invert } => {
                    if self.inspector.last_tracked_points.is_empty() {
                        self.toasts.warning("Run Motion Track first");
                    } else {
                        self.push_undo();
                        let pts = self.inspector.last_tracked_points.clone();
                        for track in &mut self.project.tracks {
                            if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                                crate::ai::MotionTracker::apply_track_to_clip(clip, &pts, invert);
                                break;
                            }
                        }
                        self.project.modified = chrono::Utc::now().timestamp_micros();
                        self.toasts.success(if invert {
                            "Applied track stabilization keyframes to clip"
                        } else {
                            "Attached clip to motion track keyframes"
                        });
                    }
                }
                InspectorAction::StabilizeClip { clip_id, smoothness } => {
                    let info = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.as_ref())
                        .and_then(|aid| self.project.media.iter().find(|m| &m.id == aid))
                        .map(|m| m.path.clone());
                    if let Some(src_path) = info {
                        let out_mp4 = self
                            .settings_dialog
                            .settings
                            .cache_directory
                            .join("stabilized")
                            .join(format!("{}_stab.mp4", clip_id));
                        let _ = self.bg_worker.tx.send(BgJob::StabilizeClip {
                            src_clip_id: clip_id,
                            src_path,
                            out_mp4,
                            smoothness,
                        });
                        self.toasts.info("Stabilizing clip in background...");
                    }
                }
                InspectorAction::ApplyAutoReframe {
                    clip_id,
                    aspect,
                    center_x,
                    follow_track,
                } => {
                    self.push_undo();
                    let (dst_w, dst_h) = aspect.resolution();
                    let old_w = self.project.settings.width;
                    let old_h = self.project.settings.height;
                    self.project.settings.width = dst_w;
                    self.project.settings.height = dst_h;
                    let (src_w, src_h) = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.as_ref())
                        .and_then(|aid| self.project.media.iter().find(|m| &m.id == aid))
                        .map(|m| (m.width.max(old_w), m.height.max(old_h)))
                        .unwrap_or((old_w, old_h));

                    let (cover_scale, pan_x) = crate::ai::compute_reframe_transform(
                        src_w,
                        src_h,
                        dst_w,
                        dst_h,
                        center_x,
                    );
                    for track in &mut self.project.tracks {
                        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
                            clip.transform.scale_x = cover_scale;
                            clip.transform.scale_y = cover_scale;
                            clip.transform.x = pan_x;
                            if follow_track && !self.inspector.last_tracked_points.is_empty() {
                                crate::ai::MotionTracker::apply_track_to_clip(
                                    clip,
                                    &self.inspector.last_tracked_points,
                                    true,
                                );
                            }
                            break;
                        }
                    }
                    self.project.modified = chrono::Utc::now().timestamp_micros();
                    self.toasts.success(format!("Auto Reframed canvas to {} ({}x{})", aspect.label(), dst_w, dst_h));
                }
            }
        }
    }

    pub fn trigger_auto_captions(&mut self) {
        let selected_target = self.selected_clip_id.as_ref().and_then(|cid| {
            self.project
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| &c.id == cid)
                .and_then(|c| {
                    c.asset_id.as_ref().and_then(|aid| {
                        self.project
                            .media
                            .iter()
                            .find(|m| &m.id == aid && m.has_audio)
                            .map(|m| (m.path.clone(), c.timeline_start_us))
                    })
                })
        });

        let target = selected_target.or_else(|| {
            self.project
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find_map(|c| {
                    c.asset_id.as_ref().and_then(|aid| {
                        self.project
                            .media
                            .iter()
                            .find(|m| &m.id == aid && m.has_audio)
                            .map(|m| (m.path.clone(), c.timeline_start_us))
                    })
                })
        });

        if let Some((media_path, timeline_offset_us)) = target {
            let work_dir = self
                .settings_dialog
                .settings
                .cache_directory
                .join("whisper");
            let _ = self.bg_worker.tx.send(BgJob::AutoCaptions {
                media_path,
                timeline_offset_us,
                work_dir,
            });
            self.toasts.info("Running Auto Captions in background...");
        } else {
            self.toasts.warning("Add a clip with audio to generate Auto Captions");
        }
    }

    pub fn handle_timeline_actions(&mut self, actions: Vec<TimelineAction>) {
        for act in actions {
            match act {
                TimelineAction::SelectClip(id) => {
                    self.selected_clip_id = id.clone();
                    for t in &mut self.project.tracks {
                        for c in &mut t.clips {
                            c.is_selected = id.as_deref() == Some(c.id.as_str());
                        }
                    }
                }
                TimelineAction::PlayheadScrubbed(t) => {
                    self.seek_playhead(t);
                }
                TimelineAction::BeginClipEditUndo => {
                    self.push_undo();
                }
                TimelineAction::ToggleTrackMute(idx) => {
                    if self.project.tracks.get(idx).is_some() {
                        self.push_undo();
                        self.project.tracks[idx].muted = !self.project.tracks[idx].muted;
                    }
                }
                TimelineAction::ToggleTrackSolo(idx) => {
                    if self.project.tracks.get(idx).is_some() {
                        self.push_undo();
                        self.project.tracks[idx].solo = !self.project.tracks[idx].solo;
                    }
                }
                TimelineAction::ToggleTrackLock(idx) => {
                    if self.project.tracks.get(idx).is_some() {
                        self.push_undo();
                        self.project.tracks[idx].locked = !self.project.tracks[idx].locked;
                    }
                }
                TimelineAction::ToggleTrackHidden(idx) => {
                    if self.project.tracks.get(idx).is_some() {
                        self.push_undo();
                        self.project.tracks[idx].hidden = !self.project.tracks[idx].hidden;
                    }
                }
                TimelineAction::ToggleTrackCollapsed(idx) => {
                    if let Some(t) = self.project.tracks.get_mut(idx) {
                        t.collapsed = !t.collapsed;
                    }
                }
                TimelineAction::SetTrackVolume(idx, vol) => {
                    if let Some(t) = self.project.tracks.get_mut(idx) {
                        t.volume_db = vol;
                        self.audio_mix_dirty = true;
                    }
                }
                TimelineAction::RenameTrack(idx, name) => {
                    if self.project.tracks.get(idx).is_some() {
                        self.push_undo();
                        self.project.tracks[idx].name = name;
                    }
                }
                TimelineAction::MoveTrack(from, to) => {
                    self.push_undo();
                    move_track(&mut self.project, from, to);
                }
                TimelineAction::DeleteTrack(idx) => {
                    self.push_undo();
                    delete_track(&mut self.project, idx);
                }
                TimelineAction::BladeSplit { clip_id, time_us } => {
                    self.push_undo();
                    for t in &mut self.project.tracks {
                        if split_clip_at_time(t, &clip_id, time_us) {
                            self.toasts.info("Split clip with blade");
                            break;
                        }
                    }
                }
                TimelineAction::MoveClip {
                    clip_id,
                    target_track_idx,
                    new_start_us,
                    overwrite,
                } => {
                    if move_clip_to(&mut self.project, &clip_id, target_track_idx, new_start_us, overwrite) {
                        self.audio_mix_dirty = true;
                        self.project.modified = chrono::Utc::now().timestamp_micros();
                    }
                }
                TimelineAction::DuplicateClipAt {
                    clip_id,
                    target_track_idx,
                    new_start_us,
                } => {
                    self.push_undo();
                    if let Some(new_id) = duplicate_clip(&mut self.project, &clip_id) {
                        let _ = move_clip_to(&mut self.project, &new_id, target_track_idx, new_start_us, false);
                        self.selected_clip_id = Some(new_id);
                        self.toasts.info("Duplicated clip");
                    }
                }
                TimelineAction::TrimClipHead {
                    clip_id,
                    new_start_us,
                    ripple,
                } => {
                    for t in &mut self.project.tracks {
                        if trim_clip_head(t, &clip_id, new_start_us, ripple) {
                            self.audio_mix_dirty = true;
                            self.project.modified = chrono::Utc::now().timestamp_micros();
                            break;
                        }
                    }
                }
                TimelineAction::TrimClipTail {
                    clip_id,
                    new_end_us,
                    ripple,
                } => {
                    let asset_dur = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.as_ref())
                        .and_then(|aid| self.project.media.iter().find(|m| &m.id == aid))
                        .map(|m| if m.kind == MediaKind::Image { 3_600_000_000 } else { m.duration_us });

                    for t in &mut self.project.tracks {
                        if trim_clip_tail(t, &clip_id, new_end_us, ripple, asset_dur) {
                            self.audio_mix_dirty = true;
                            self.project.modified = chrono::Utc::now().timestamp_micros();
                            break;
                        }
                    }
                }
                TimelineAction::RetimeClipTail { clip_id, new_end_us } => {
                    for t in &mut self.project.tracks {
                        if retime_clip_tail(t, &clip_id, new_end_us) {
                            self.audio_mix_dirty = true;
                            self.project.modified = chrono::Utc::now().timestamp_micros();
                            break;
                        }
                    }
                }
                TimelineAction::SlipClip { clip_id, delta_us } => {
                    let asset_dur = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.as_ref())
                        .and_then(|aid| self.project.media.iter().find(|m| &m.id == aid))
                        .map(|m| m.duration_us);
                    for t in &mut self.project.tracks {
                        if slip_clip(t, &clip_id, delta_us, asset_dur) {
                            self.audio_mix_dirty = true;
                            self.project.modified = chrono::Utc::now().timestamp_micros();
                            break;
                        }
                    }
                }
                TimelineAction::SlideClip { clip_id, delta_us } => {
                    for t in &mut self.project.tracks {
                        if slide_clip(t, &clip_id, delta_us) {
                            self.audio_mix_dirty = true;
                            self.project.modified = chrono::Utc::now().timestamp_micros();
                            break;
                        }
                    }
                }
                TimelineAction::RenameMarker { marker_id, name } => {
                    self.push_undo();
                    if let Some(m) = self.project.markers.iter_mut().find(|m| m.id == marker_id) {
                        m.name = name;
                    }
                }
                TimelineAction::DeleteMarker { marker_id } => {
                    self.push_undo();
                    self.project.markers.retain(|m| m.id != marker_id);
                }
                TimelineAction::Toolbar(tb) => match tb {
                    ToolbarAction::SplitAtPlayhead => {
                        self.push_undo();
                        let count = split_at_playhead(&mut self.project, self.playhead.time_us, self.selected_clip_id.as_deref());
                        if count > 0 {
                            self.toasts.info(format!("Split {} clip(s)", count));
                        }
                    }
                    ToolbarAction::RippleDelete => {
                        if let Some(sel_id) = self.selected_clip_id.clone() {
                            self.push_undo();
                            if delete_clip_from_project(&mut self.project, &sel_id, self.timeline.toolbar.ripple_mode) {
                                self.selected_clip_id = None;
                            }
                        }
                    }
                    ToolbarAction::AddMarker => {
                        self.push_undo();
                        let idx = self.project.markers.len() + 1;
                        add_marker(&mut self.project, self.playhead.time_us, format!("M{}", idx));
                    }
                    ToolbarAction::PrevMarker => {
                        if let Some(t) = prev_marker_time(&self.project, self.playhead.time_us) {
                            self.seek_playhead(t);
                        }
                    }
                    ToolbarAction::NextMarker => {
                        if let Some(t) = next_marker_time(&self.project, self.playhead.time_us) {
                            self.seek_playhead(t);
                        }
                    }
                    ToolbarAction::Undo => self.undo(),
                    ToolbarAction::Redo => self.redo(),
                    ToolbarAction::AddTrack(kind) => {
                        self.push_undo();
                        add_track(&mut self.project, kind);
                    }
                    ToolbarAction::FitProject => {}
                },
                TimelineAction::SplitClipAtTime { clip_id, time_us } => {
                    self.push_undo();
                    let ph = self.playhead.time_us;
                    let mut done = false;
                    for t in &mut self.project.tracks {
                        if let Some(c) = t.clips.iter().find(|c| c.id == clip_id) {
                            let target_t = if ph > c.timeline_start_us + 10_000
                                && ph < c.timeline_start_us + c.duration_us - 10_000
                            {
                                ph
                            } else {
                                time_us
                            };
                            if split_clip_at_time(t, &clip_id, target_t) {
                                done = true;
                                break;
                            }
                        }
                    }
                    if done {
                        self.toasts.info("Split clip");
                    }
                }
                TimelineAction::DeleteClip { clip_id, ripple } => {
                    self.push_undo();
                    if delete_clip_from_project(&mut self.project, &clip_id, ripple) {
                        if self.selected_clip_id.as_deref() == Some(clip_id.as_str()) {
                            self.selected_clip_id = None;
                        }
                        self.audio_mix_dirty = true;
                        self.toasts.info(if ripple { "Ripple deleted clip" } else { "Deleted clip" });
                    }
                }
                TimelineAction::DuplicateClip { clip_id } => {
                    self.push_undo();
                    if let Some(new_id) = duplicate_clip(&mut self.project, &clip_id) {
                        self.selected_clip_id = Some(new_id);
                        self.audio_mix_dirty = true;
                        self.toasts.info("Duplicated clip");
                    }
                }
                TimelineAction::SetClipSpeedConstant { clip_id, rate } => {
                    self.push_undo();
                    for t in &mut self.project.tracks {
                        if let Some(c) = t.clips.iter_mut().find(|c| c.id == clip_id) {
                            let src_span = (c.source_out_us - c.source_in_us).max(100_000);
                            c.speed.mode = crate::project::model::SpeedMode::Constant { rate };
                            c.duration_us = ((src_span as f64) / (rate as f64)).max(50_000.0) as i64;
                            self.audio_mix_dirty = true;
                            self.project.modified = chrono::Utc::now().timestamp_micros().max(self.project.modified + 1);
                            self.toasts.info(format!("Set speed to {:.2}x", rate));
                            break;
                        }
                    }
                }
                TimelineAction::SetClipSpeedCurve { clip_id } => {
                    self.push_undo();
                    for t in &mut self.project.tracks {
                        if let Some(c) = t.clips.iter_mut().find(|c| c.id == clip_id) {
                            let pts = crate::effects::speed_curve_preset("Montage");
                            c.speed.mode = crate::project::model::SpeedMode::Curve { points: pts };
                            self.inspector.current_tab = InspectorTab::Speed;
                            self.project.modified = chrono::Utc::now().timestamp_micros().max(self.project.modified + 1);
                            self.toasts.info("Applied Speed Curve preset");
                            break;
                        }
                    }
                }
                TimelineAction::InsertFreezeFrame { clip_id } => {
                    self.push_undo();
                    let ph = self.playhead.time_us;
                    for t in &mut self.project.tracks {
                        if let Some(c) = t.clips.iter_mut().find(|c| c.id == clip_id) {
                            let rel_us = (ph - c.timeline_start_us).clamp(0, c.duration_us);
                            c.speed.freeze_frames.push(crate::project::model::FreezeFrame {
                                timeline_pos_us: rel_us,
                                duration_us: 2_000_000,
                            });
                            c.duration_us += 2_000_000;
                            self.inspector.current_tab = InspectorTab::Speed;
                            self.project.modified = chrono::Utc::now().timestamp_micros().max(self.project.modified + 1);
                            self.toasts.success("Inserted 2.0s Freeze Frame");
                            break;
                        }
                    }
                }
                TimelineAction::ToggleClipReverse { clip_id } => {
                    let mut media_info = None;
                    self.push_undo();
                    for t in &mut self.project.tracks {
                        if let Some(c) = t.clips.iter_mut().find(|c| c.id == clip_id) {
                            c.speed.reverse = !c.speed.reverse;
                            if c.speed.reverse {
                                media_info = c
                                    .asset_id
                                    .as_ref()
                                    .and_then(|aid| self.project.media.iter().find(|m| &m.id == aid))
                                    .map(|m| (m.path.clone(), m.has_audio));
                            }
                            self.audio_mix_dirty = true;
                            self.project.modified = chrono::Utc::now().timestamp_micros().max(self.project.modified + 1);
                            break;
                        }
                    }
                    if let Some((src_path, has_audio)) = media_info {
                        let out_mp4 = self
                            .settings_dialog
                            .settings
                            .cache_directory
                            .join("reversed")
                            .join(format!("{}_rev.mp4", clip_id));
                        let _ = self.bg_worker.tx.send(BgJob::ReverseClip {
                            src_clip_id: clip_id,
                            src_path,
                            has_audio,
                            out_mp4,
                        });
                        self.toasts.info("Reversing clip in background...");
                    } else {
                        self.toasts.info("Toggled clip reverse");
                    }
                }
                TimelineAction::CopyClip { clip_id } => {
                    self.copy_clip_to_clipboard(&clip_id);
                }
                TimelineAction::PasteClipAt { track_idx, time_us } => {
                    self.paste_clipboard_clip(track_idx, time_us);
                }
                TimelineAction::ReplaceClipMedia { clip_id } => {
                    let asset_id_opt = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.clone());
                    if let Some(asset_id) = asset_id_opt {
                        if let Some(new_path) = rfd::FileDialog::new()
                            .add_filter("Media Files", FfmpegEngine::supported_extensions())
                            .pick_file()
                        {
                            let _ = self.bg_worker.tx.send(BgJob::ReplaceMedia {
                                asset_id,
                                new_path,
                                cache_dir: self.settings_dialog.settings.cache_directory.clone(),
                                auto_proxy: self.settings_dialog.settings.auto_generate_proxies,
                            });
                            self.toasts.info("Replacing clip media...");
                        }
                    } else {
                        self.toasts.warning("Selected clip has no linked media asset");
                    }
                }
                TimelineAction::DetachClipAudio { clip_id } => {
                    let info = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| {
                            c.asset_id.as_ref().and_then(|aid| {
                                self.project.media.iter().find(|m| &m.id == aid).map(|m| {
                                    (m.path.clone(), m.has_audio, c.timeline_start_us)
                                })
                            })
                        });
                    if let Some((src_path, has_audio, tl_start)) = info {
                        if !has_audio {
                            self.toasts.warning("Clip has no audio stream to detach");
                        } else {
                            let out_wav = self
                                .settings_dialog
                                .settings
                                .cache_directory
                                .join("extracted")
                                .join(format!("{}_audio.wav", clip_id));
                            let _ = self.bg_worker.tx.send(BgJob::ExtractAudio {
                                src_clip_id: clip_id,
                                src_path,
                                out_wav,
                                timeline_start_us: tl_start,
                            });
                            self.toasts.info("Detaching audio track...");
                        }
                    }
                }
                TimelineAction::AddClipToFavorites { clip_id } => {
                    let aid_opt = self
                        .project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.id == clip_id)
                        .and_then(|c| c.asset_id.clone());
                    if let Some(aid) = aid_opt {
                        if !self.media_bin.favorite_assets.contains(&aid) {
                            self.media_bin.favorite_assets.push(aid);
                        }
                        self.toasts.success("Added media to Favorites");
                    } else {
                        self.toasts.info("Clip bookmarked to Favorites");
                    }
                }
                TimelineAction::InsertMarkerAt { time_us } => {
                    self.push_undo();
                    let idx = self.project.markers.len() + 1;
                    add_marker(&mut self.project, time_us, format!("M{}", idx));
                    self.toasts.info("Inserted marker");
                }
                TimelineAction::SelectAllClips => {
                    self.select_all_clips();
                }
                TimelineAction::AddTrackAt { index, kind } => {
                    self.push_undo();
                    add_track_at(&mut self.project, kind, index);
                    self.toasts.info("Added track");
                }
            }
        }
    }

    pub fn copy_clip_to_clipboard(&mut self, clip_id: &str) {
        for track in &self.project.tracks {
            if let Some(clip) = track.clips.iter().find(|c| c.id == clip_id) {
                self.clipboard_clip = Some((track.kind, clip.clone()));
                self.toasts.info("Copied clip");
                return;
            }
        }
    }

    pub fn paste_clipboard_clip(&mut self, preferred_track_idx: usize, time_us: i64) {
        let Some((src_kind, src_clip)) = self.clipboard_clip.clone() else {
            return;
        };
        self.push_undo();
        let target_ti = if self
            .project
            .tracks
            .get(preferred_track_idx)
            .map(|t| !t.locked)
            .unwrap_or(false)
        {
            preferred_track_idx
        } else if let Some(idx) = self
            .project
            .tracks
            .iter()
            .position(|t| t.kind == src_kind && !t.locked)
        {
            idx
        } else {
            add_track(&mut self.project, src_kind);
            self.project.tracks.len() - 1
        };

        let mut pasted = src_clip;
        let new_id = uuid::Uuid::new_v4().to_string();
        pasted.id = new_id.clone();
        pasted.timeline_start_us = time_us.max(0);
        pasted.is_selected = true;

        for t in &mut self.project.tracks {
            for c in &mut t.clips {
                c.is_selected = false;
            }
        }
        self.project.tracks[target_ti].clips.push(pasted);
        self.project.tracks[target_ti]
            .clips
            .sort_by_key(|c| c.timeline_start_us);
        self.selected_clip_id = Some(new_id);
        self.audio_mix_dirty = true;
        self.project.modified = chrono::Utc::now().timestamp_micros().max(self.project.modified + 1);
        self.toasts.info("Pasted clip");
    }

    pub fn select_all_clips(&mut self) {
        let mut first_id: Option<String> = None;
        let mut count = 0usize;
        for t in &mut self.project.tracks {
            for c in &mut t.clips {
                c.is_selected = true;
                if first_id.is_none() {
                    first_id = Some(c.id.clone());
                }
                count += 1;
            }
        }
        if first_id.is_some() {
            self.selected_clip_id = first_id;
        }
        self.toasts.info(format!("Selected {} clip(s)", count));
    }

    pub fn run_phase1_selftest(&mut self) {
        let test_files = [
            "assets/test/sync_test.mp4",
            "assets/test/speech.wav",
            "assets/test/portrait.png",
            "assets/test/4k_clip.mp4",
        ];
        let mut lines = Vec::new();
        for f in test_files {
            let p = PathBuf::from(f);
            if p.exists() {
                self.enqueue_import(p.clone());
                lines.push(format!("Enqueued: {}", p.display()));
            } else {
                lines.push(format!("MISSING test file: {}", p.display()));
            }
        }
        self.self_test_report = Some(lines.join("\n"));
    }
}

impl eframe::App for FrameForgeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_frame(ctx);
    }
}

impl FrameForgeApp {
    pub fn render_frame(&mut self, ctx: &egui::Context) {
        self.handle_shortcuts(ctx);
        self.poll_background_events(ctx);
        self.update_playback_clock(ctx);
        self.autosave.check_and_save(&self.project);
        if self.last_cache_refresh.elapsed().as_secs() >= 15 {
            self.last_cache_refresh = Instant::now();
            self.refresh_cache_stats();
        }

        // Remember window dimensions & splitter ratios & mark clean exit when closing
        if ctx.input(|i| i.viewport().close_requested()) {
            let rect = ctx.screen_rect();
            self.settings_dialog.settings.window_width = rect.width().clamp(1100.0, 1680.0);
            self.settings_dialog.settings.window_height = rect.height().clamp(680.0, 920.0);
            self.settings_dialog.settings.top_split_ratio = self.top_split_ratio;
            self.settings_dialog.settings.left_split_ratio = self.left_split_ratio;
            self.settings_dialog.settings.right_split_ratio = self.right_split_ratio;
            let _ = self.settings_dialog.settings.save();
            self.autosave.mark_session_clean_exit();
        }

        // Dynamic Window Title
        let dirty_mark = if self.has_unsaved_changes { " *" } else { "" };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "FrameForge — {}{}",
            self.project.name, dirty_mark
        )));

        // Handle Drag-and-Drop files onto window
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for df in dropped {
            if let Some(path) = df.path {
                self.enqueue_import(path);
            }
        }
        let is_hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());

        // Sync preview timecode
        self.preview.current_timecode = us_to_timecode(self.timeline.playhead_us, self.project.settings.fps);

        // Top Menu Bar
        egui::TopBottomPanel::top("top_menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.label(RichText::new("FRAMEFORGE").font(egui::FontId::proportional(15.0)).strong().color(Color32::from_rgb(0xF2, 0xA0, 0x3D)));
                ui.add_space(8.0);

                ui.menu_button("File", |ui| {
                    if ui.button("New Project (Ctrl+N)...").clicked() {
                        self.new_project_dialog.is_open = true;
                        ui.close_menu();
                    }
                    if ui.button("Open Project (Ctrl+O)...").clicked() {
                        ui.close_menu();
                        self.open_project_dialog();
                    }
                    ui.menu_button("Open Recent", |ui| {
                        let recents = self.settings_dialog.settings.recent_projects.clone();
                        if recents.is_empty() {
                            ui.label("No recent projects");
                        } else {
                            for p in recents {
                                let label = p.file_name().and_then(|n| n.to_str()).unwrap_or("Project").to_string();
                                if ui.button(label).on_hover_text(p.to_string_lossy()).clicked() {
                                    ui.close_menu();
                                    self.open_project_path(p);
                                }
                            }
                        }
                    });
                    if ui.button("Save (Ctrl+S)").clicked() {
                        ui.close_menu();
                        self.save_project();
                    }
                    if ui.button("Save As (Ctrl+Shift+S)...").clicked() {
                        ui.close_menu();
                        self.save_project_as_dialog();
                    }
                    ui.separator();
                    if ui.button("Import Media (Ctrl+I)...").clicked() {
                        ui.close_menu();
                        self.import_files_dialog();
                    }
                    if ui.button("Export Master (Ctrl+E)...").clicked() {
                        self.export_dialog.sync_from_project(&self.project);
                        self.export_dialog.is_open = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("Edit", |ui| {
                    if ui.button("Undo (Ctrl+Z)").clicked() {
                        self.undo();
                        ui.close_menu();
                    }
                    if ui.button("Redo (Ctrl+Y)").clicked() {
                        self.redo();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Preferences...").clicked() {
                        self.settings_dialog.is_open = true;
                        ui.close_menu();
                    }
                });

                ui.menu_button("View", |ui| {
                    if ui.button("Toggle Safe Guides (G)").clicked() {
                        self.preview.show_safe_guides = !self.preview.show_safe_guides;
                        ui.close_menu();
                    }
                    if ui.button("Full Screen Preview (F)").clicked() {
                        self.preview.fullscreen = !self.preview.fullscreen;
                        ui.close_menu();
                    }
                });

                ui.menu_button("Tools", |ui| {
                    if ui.button("Auto Captions (Whisper / VAD)").clicked() {
                        self.trigger_auto_captions();
                        ui.close_menu();
                    }
                    if ui.button("AI Models & Downloads...").clicked() {
                        self.ai_dialog.open = true;
                        ui.close_menu();
                    }
                    if ui.button("Open AI Models Folder").clicked() {
                        let d = crate::ai::models::models_dir();
                        let _ = std::fs::create_dir_all(&d);
                        let _ = std::process::Command::new("explorer.exe").arg(d).spawn();
                        ui.close_menu();
                    }
                });

                ui.menu_button("Help", |ui| {
                    if ui.button("Keyboard Shortcuts (?)").clicked() {
                        self.shortcuts_overlay.is_open = true;
                        ui.close_menu();
                    }
                    if ui.button("Run Phase 1 Import Self-Test").clicked() {
                        self.run_phase1_selftest();
                        ui.close_menu();
                    }
                    if ui.button("About FrameForge").clicked() {
                        self.toasts.info("FrameForge v1.0 — Native Windows 11 Video Editor");
                        ui.close_menu();
                    }
                });

                if let Some((ref label, progress)) = self.bg_task_status {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::ProgressBar::new(progress).desired_width(120.0).text(label));
                    });
                } else if self.export_dialog.is_exporting {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let p = self.export_dialog.export_progress;
                        ui.add(
                            egui::ProgressBar::new(p)
                                .desired_width(140.0)
                                .text(format!("Export {:.0}%", p * 100.0)),
                        );
                    });
                }
            });
        });

        let selected_transform = self.selected_clip_id.as_deref().and_then(|cid| {
            self.project
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id == cid)
                .map(|c| {
                    let rel = (self.playhead.time_us - c.timeline_start_us).clamp(0, c.duration_us.max(0));
                    crate::render::evaluate_clip_transform_and_opacity(c, rel).0
                })
        });

        let selected_clip_summary = self.selected_clip_id.as_deref().and_then(|cid| {
            self.project
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id == cid)
                .map(|c| {
                    let name = if let Some(ref txt) = c.text {
                        txt.blocks
                            .first()
                            .map(|b| b.text.clone())
                            .unwrap_or_else(|| "Text".to_string())
                    } else if let Some(ref st) = c.sticker {
                        st.sticker_id.clone()
                    } else if let Some(ref aid) = c.asset_id {
                        self.project
                            .media
                            .iter()
                            .find(|a| &a.id == aid)
                            .map(|a| a.display_name())
                            .unwrap_or_else(|| "Clip".to_string())
                    } else {
                        "Clip".to_string()
                    };
                    let dur_s = c.duration_us as f64 / 1_000_000.0;
                    format!("{} ({:.2}s)", name, dur_s)
                })
        });

        if !self.preview.fullscreen {
            // Fixed 28px Bottom Status Bar
            let status_frame = egui::Frame::none()
                .fill(Color32::from_rgb(0x18, 0x1A, 0x20))
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37)))
                .inner_margin(egui::Margin::symmetric(10.0, 4.0));
            egui::TopBottomPanel::bottom("bottom_status_bar")
                .exact_height(28.0)
                .frame(status_frame)
                .show(ctx, |ui| {
                    let sel_text = selected_clip_summary
                        .as_deref()
                        .map(|s| format!("Clip: {}", s))
                        .unwrap_or_else(|| "Selection: None".to_string());
                    let (peak, _rms) = self.audio_engine.get_levels();
                    let db_text = if peak > 1e-4 {
                        format!("{:.1} dB", 20.0 * peak.log10())
                    } else {
                        "-inf dB".to_string()
                    };
                    let cache_mb = self.timeline.cached_bytes as f64 / (1024.0 * 1024.0);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(sel_text)
                                .size(11.0)
                                .color(Color32::from_rgb(0xE8, 0xEA, 0xED)),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!("Zoom: {:.0} px/s", self.timeline.toolbar.zoom_level))
                                .size(11.0)
                                .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(format!(
                                "Media: {} | Tracks: {} | Markers: {}",
                                self.project.media.len(),
                                self.project.tracks.len(),
                                self.project.markers.len()
                            ))
                            .size(11.0)
                            .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new("Audio 48kHz")
                                .size(11.0)
                                .color(Color32::from_rgb(0x2F, 0x6F, 0x5E)),
                        );
                        let (m_rect, _) =
                            ui.allocate_exact_size(Vec2::new(72.0, 10.0), egui::Sense::hover());
                        let m_painter = ui.painter_at(m_rect);
                        m_painter.rect_filled(m_rect, 2.0, Color32::from_rgb(0x0E, 0x10, 0x13));
                        let fill_w = (m_rect.width() * peak.clamp(0.0, 1.0)).max(0.0);
                        let fill_col = if peak > 0.9 {
                            Color32::from_rgb(0xE5, 0x48, 0x4D)
                        } else {
                            Color32::from_rgb(0x2F, 0x6F, 0x5E)
                        };
                        m_painter.rect_filled(
                            egui::Rect::from_min_size(m_rect.min, Vec2::new(fill_w, m_rect.height())),
                            2.0,
                            fill_col,
                        );
                        ui.label(
                            RichText::new(db_text)
                                .size(11.0)
                                .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("Offline Engine Ready")
                                    .size(11.0)
                                    .color(Color32::from_rgb(0xF2, 0xA0, 0x3D)),
                            );
                            ui.separator();
                            ui.label(
                                RichText::new(format!(
                                    "Cache: {:.1} MB / {} GB",
                                    cache_mb, self.timeline.max_cache_gb
                                ))
                                .size(11.0)
                                .color(Color32::from_rgb(0x9A, 0xA0, 0xAA)),
                            );
                        });
                    });
                });
        }

        let mut media_actions = Vec::new();
        let mut inspector_actions = Vec::new();
        let mut preview_actions = Vec::new();
        let mut tl_actions = Vec::new();

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(0x14, 0x16, 0x1A))
                    .inner_margin(0.0),
            )
            .show(ctx, |ui| {
                if self.preview.fullscreen {
                    preview_actions = self.preview.show_with_gizmo(
                        ui,
                        self.project.settings.width,
                        self.project.settings.height,
                        selected_transform,
                    );
                    return;
                }

                let avail = ui.available_rect_before_wrap();
                const H_SPLIT_H: f32 = 6.0;
                const V_SPLIT_W: f32 = 6.0;
                let total_h = avail.height().max(1.0);
                let min_top_h = 200.0_f32.min(total_h * 0.60);
                let min_tl_h = 120.0_f32.min((total_h - H_SPLIT_H - min_top_h).max(40.0));
                let max_top_h = (total_h - H_SPLIT_H - min_tl_h).max(min_top_h);
                let top_h = (total_h * self.top_split_ratio).clamp(min_top_h, max_top_h);
                let tl_h = (total_h - H_SPLIT_H - top_h).max(min_tl_h);

                let usable_w = (avail.width() - V_SPLIT_W * 2.0).max(1.0);
                let min_left_w = 150.0_f32.min(usable_w * 0.25);
                let min_right_w = 200.0_f32.min(usable_w * 0.30);
                let min_prev_w = 300.0_f32.min((usable_w - min_left_w - min_right_w).max(120.0));

                let max_left_w = (usable_w - min_prev_w - min_right_w).max(min_left_w);
                let left_w = (usable_w * self.left_split_ratio).clamp(min_left_w, max_left_w);
                let max_right_w = (usable_w - left_w - min_prev_w).max(min_right_w);
                let right_w = (usable_w * self.right_split_ratio).clamp(min_right_w, max_right_w);
                let prev_w = (usable_w - left_w - right_w).max(1.0);

                let left_rect = egui::Rect::from_min_size(avail.min, Vec2::new(left_w, top_h));
                let v_split1_rect = egui::Rect::from_min_size(
                    egui::Pos2::new(left_rect.max.x, avail.min.y),
                    Vec2::new(V_SPLIT_W, top_h),
                );
                let preview_rect = egui::Rect::from_min_size(
                    egui::Pos2::new(v_split1_rect.max.x, avail.min.y),
                    Vec2::new(prev_w, top_h),
                );
                let v_split2_rect = egui::Rect::from_min_size(
                    egui::Pos2::new(preview_rect.max.x, avail.min.y),
                    Vec2::new(V_SPLIT_W, top_h),
                );
                let right_rect = egui::Rect::from_min_size(
                    egui::Pos2::new(v_split2_rect.max.x, avail.min.y),
                    Vec2::new(right_w, top_h),
                );
                let h_split_rect = egui::Rect::from_min_size(
                    egui::Pos2::new(avail.min.x, avail.min.y + top_h),
                    Vec2::new(avail.width(), H_SPLIT_H),
                );
                let tl_rect = egui::Rect::from_min_size(
                    egui::Pos2::new(avail.min.x, h_split_rect.max.y),
                    Vec2::new(avail.width(), tl_h),
                );

                // Register splitter interactions (12px hit targets) BEFORE rendering child panels
                let mut layout_changed = false;

                let h_hit = h_split_rect.expand2(Vec2::new(0.0, 3.0));
                let h_resp = ui.interact(h_hit, ui.id().with("main_h_splitter"), egui::Sense::drag());
                if h_resp.hovered() || h_resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                if h_resp.dragged() {
                    let new_top = (top_h + h_resp.drag_delta().y).clamp(min_top_h, max_top_h);
                    self.top_split_ratio = new_top / total_h;
                }
                if h_resp.drag_stopped() {
                    layout_changed = true;
                }

                let v1_hit = v_split1_rect.expand2(Vec2::new(3.0, 0.0));
                let v1_resp = ui.interact(v1_hit, ui.id().with("main_v_splitter_1"), egui::Sense::drag());
                if v1_resp.hovered() || v1_resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                if v1_resp.dragged() {
                    let new_left = (left_w + v1_resp.drag_delta().x).clamp(min_left_w, max_left_w);
                    self.left_split_ratio = new_left / usable_w;
                }
                if v1_resp.drag_stopped() {
                    layout_changed = true;
                }

                let v2_hit = v_split2_rect.expand2(Vec2::new(3.0, 0.0));
                let v2_resp = ui.interact(v2_hit, ui.id().with("main_v_splitter_2"), egui::Sense::drag());
                if v2_resp.hovered() || v2_resp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                if v2_resp.dragged() {
                    let new_right = (right_w - v2_resp.drag_delta().x).clamp(min_right_w, max_right_w);
                    self.right_split_ratio = new_right / usable_w;
                }
                if v2_resp.drag_stopped() {
                    layout_changed = true;
                }

                if layout_changed {
                    self.settings_dialog.settings.top_split_ratio = self.top_split_ratio;
                    self.settings_dialog.settings.left_split_ratio = self.left_split_ratio;
                    self.settings_dialog.settings.right_split_ratio = self.right_split_ratio;
                    let _ = self.settings_dialog.settings.save();
                }

                let panel_bg = Color32::from_rgb(0x1C, 0x1F, 0x26);
                let border_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(0x2A, 0x2E, 0x37));

                // Left: Media Browser
                ui.painter().rect_filled(left_rect, 0.0, panel_bg);
                ui.painter().rect_stroke(left_rect, 0.0, border_stroke);
                ui.push_id("panel_media_browser", |ui| {
                    ui.allocate_ui_at_rect(left_rect.shrink(6.0), |ui| {
                        ui.set_clip_rect(left_rect);
                        media_actions = self.media_bin.show(ui, &self.project);
                    });
                });

                // Center: Preview Viewport
                ui.painter().rect_filled(preview_rect, 0.0, Color32::from_rgb(0x14, 0x16, 0x1A));
                ui.painter().rect_stroke(preview_rect, 0.0, border_stroke);
                ui.push_id("panel_preview", |ui| {
                    ui.allocate_ui_at_rect(preview_rect.shrink(6.0), |ui| {
                        ui.set_clip_rect(preview_rect);
                        preview_actions = self.preview.show_with_gizmo(
                            ui,
                            self.project.settings.width,
                            self.project.settings.height,
                            selected_transform,
                        );
                    });
                });

                // Right: Inspector Panel
                self.inspector.voiceover_recording = self.voiceover_recorder.is_recording();
                self.inspector.voiceover_peak = self.voiceover_recorder.get_peak_level();
                ui.painter().rect_filled(right_rect, 0.0, panel_bg);
                ui.painter().rect_stroke(right_rect, 0.0, border_stroke);
                ui.push_id("panel_inspector", |ui| {
                    ui.allocate_ui_at_rect(right_rect.shrink(6.0), |ui| {
                        ui.set_clip_rect(right_rect);
                        inspector_actions = self.inspector.show(
                            ui,
                            &mut self.project,
                            self.selected_clip_id.as_deref(),
                            self.playhead.time_us,
                            &self.preview.last_histogram,
                        );
                    });
                });

                // Bottom: Timeline Panel
                self.timeline.has_clipboard = self.clipboard_clip.is_some();
                ui.painter().rect_filled(tl_rect, 0.0, panel_bg);
                ui.painter().rect_stroke(tl_rect, 0.0, border_stroke);
                ui.push_id("panel_timeline", |ui| {
                    ui.allocate_ui_at_rect(tl_rect.shrink(6.0), |ui| {
                        ui.set_clip_rect(tl_rect);
                        let audio_levels = self.audio_engine.get_levels();
                        tl_actions = self.timeline.show_with_project(
                            ui,
                            &self.project,
                            self.selected_clip_id.as_deref(),
                            audio_levels,
                            &self.media_bin.waveform_cache,
                            self.playhead.in_point_us,
                            self.playhead.out_point_us,
                            self.playhead.is_playing,
                        );
                    });
                });

                // Draw distinct 6px splitter tracks + accent grip handles
                let painter = ui.painter();
                let draw_v_splitter = |r: egui::Rect, active: bool| {
                    painter.rect_filled(r, 0.0, Color32::from_rgb(0x14, 0x16, 0x1A));
                    let line_col = if active {
                        Color32::from_rgb(0xF2, 0xA0, 0x3D)
                    } else {
                        Color32::from_rgba_unmultiplied(0xF2, 0xA0, 0x3D, 75)
                    };
                    painter.line_segment(
                        [
                            egui::Pos2::new(r.center().x, r.min.y),
                            egui::Pos2::new(r.center().x, r.max.y),
                        ],
                        egui::Stroke::new(if active { 2.0_f32 } else { 1.0_f32 }, line_col),
                    );
                    let grip = egui::Rect::from_center_size(r.center(), Vec2::new(3.0, 44.0));
                    painter.rect_filled(
                        grip,
                        1.5,
                        if active {
                            Color32::from_rgb(0xF2, 0xA0, 0x3D)
                        } else {
                            Color32::from_rgba_unmultiplied(0xF2, 0xA0, 0x3D, 150)
                        },
                    );
                };

                draw_v_splitter(v_split1_rect, v1_resp.hovered() || v1_resp.dragged());
                draw_v_splitter(v_split2_rect, v2_resp.hovered() || v2_resp.dragged());

                let h_active = h_resp.hovered() || h_resp.dragged();
                painter.rect_filled(h_split_rect, 0.0, Color32::from_rgb(0x14, 0x16, 0x1A));
                let h_line_col = if h_active {
                    Color32::from_rgb(0xF2, 0xA0, 0x3D)
                } else {
                    Color32::from_rgba_unmultiplied(0xF2, 0xA0, 0x3D, 85)
                };
                painter.line_segment(
                    [
                        egui::Pos2::new(h_split_rect.min.x, h_split_rect.center().y),
                        egui::Pos2::new(h_split_rect.max.x, h_split_rect.center().y),
                    ],
                    egui::Stroke::new(if h_active { 2.0_f32 } else { 1.0_f32 }, h_line_col),
                );
                let h_grip = egui::Rect::from_center_size(h_split_rect.center(), Vec2::new(56.0, 3.0));
                painter.rect_filled(
                    h_grip,
                    1.5,
                    if h_active {
                        Color32::from_rgb(0xF2, 0xA0, 0x3D)
                    } else {
                        Color32::from_rgba_unmultiplied(0xF2, 0xA0, 0x3D, 165)
                    },
                );
            });

        self.handle_media_bin_actions(media_actions);
        self.handle_inspector_actions(inspector_actions);
        self.handle_preview_actions(preview_actions);
        self.handle_timeline_actions(tl_actions);

        // Drag-and-drop overlay indicator
        if is_hovering_files {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop_overlay")));
            painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(20, 22, 26, 180));
            painter.rect_stroke(screen.shrink(16.0), 8.0, egui::Stroke::new(3.0_f32, Color32::from_rgb(0xF2, 0xA0, 0x3D)));
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "Drop media files to import into FrameForge",
                egui::FontId::proportional(24.0),
                Color32::from_rgb(0xF2, 0xA0, 0x3D),
            );
        }

        // Self-test diagnostic report window (when triggered)
        if let Some(report) = self.self_test_report.clone() {
            let mut open = true;
            egui::Window::new("FrameForge Diagnostics Report")
                .open(&mut open)
                .default_size(Vec2::new(480.0, 260.0))
                .show(ctx, |ui| {
                    ui.monospace(report);
                });
            if !open {
                self.self_test_report = None;
            }
        }

        // Modals & Overlays
        if let Some(new_proj) = self.new_project_dialog.show(ctx) {
            self.media_bin.thumb_textures.clear();
            self.media_bin.sheet_textures.clear();
            self.media_bin.waveform_cache.clear();
            self.undo_stack.clear();
            self.redo_stack.clear();
            self.selected_clip_id = None;
            self.clipboard_clip = None;
            self.current_project_path = None;
            self.has_unsaved_changes = false;
            self.playhead.time_us = 0;
            self.playhead.in_point_us = None;
            self.playhead.out_point_us = None;
            self.timeline.playhead_us = 0;
            self.preview.current_texture = None;
            self.preview.last_frame_rgba.clear();
            self.audio_mix_dirty = true;
            self.last_rendered_modified = -1;
            self.project = new_proj;
            self.toasts.success(format!("Created project: {}", self.project.name));
        }

        match self.crash_recovery_dialog.show(ctx) {
            CrashRecoveryChoice::Recover => {
                if let Some(recovered) = self.autosave.load_recovery() {
                    self.project = recovered;
                    self.has_unsaved_changes = true;
                    self.audio_mix_dirty = true;
                    self.preload_project_audio();
                    let missing = find_missing_media_ids(&self.project);
                    if !missing.is_empty() {
                        self.relink_dialog.missing_asset_ids = missing;
                        self.relink_dialog.is_open = true;
                    }
                    self.toasts.success("Recovered autosave snapshot");
                }
            }
            CrashRecoveryChoice::Discard => {
                self.autosave.clear_recovery();
                self.toasts.info("Discarded autosave snapshot");
            }
            CrashRecoveryChoice::None => {}
        }

        let relinked = self.relink_dialog.show(ctx, &self.project);
        for (asset_id, new_path) in relinked {
            self.relink_dialog.missing_asset_ids.retain(|id| id != &asset_id);
            let _ = self.bg_worker.tx.send(BgJob::ReplaceMedia {
                asset_id,
                new_path,
                cache_dir: self.settings_dialog.settings.cache_directory.clone(),
                auto_proxy: self.settings_dialog.settings.auto_generate_proxies,
            });
        }

        match self.export_dialog.show_with_project(
            ctx,
            &self.project,
            self.playhead.in_point_us,
            self.playhead.out_point_us,
            self.settings_dialog.settings.use_gpu_compositor,
        ) {
            crate::ui::panels::ExportDialogOutcome::None => {}
            crate::ui::panels::ExportDialogOutcome::Completed(p) => {
                self.toasts.success(format!("Export finished: {}", p.display()));
            }
            crate::ui::panels::ExportDialogOutcome::Failed(err) => {
                self.error_dialog.open_error(
                    "Export Failed",
                    err.message.clone(),
                    err.stderr_line.clone(),
                );
                if let Some(ref line) = err.stderr_line {
                    self.toasts.error(format!("{} | {}", err.message, line));
                } else {
                    self.toasts.error(err.message);
                }
            }
        }
        for act in self.ai_dialog.show(ctx) {
            match act {
                AiDialogAction::RunAutoCaptions => self.trigger_auto_captions(),
            }
        }
        if self.settings_dialog.show(ctx) {
            self.autosave.set_interval(self.settings_dialog.settings.autosave_interval_sec as u64);
            self.refresh_cache_stats();
            self.toasts.success("Settings saved");
        }
        self.shortcuts_overlay
            .show(ctx, &self.settings_dialog.settings.custom_shortcuts);
        self.error_dialog.show(ctx);
        self.toasts.show(ctx);

        // Request repaint if playing
        if self.preview.is_playing {
            ctx.request_repaint();
        }
    }
}

fn load_custom_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // Load Manrope
    if let Ok(manrope_bytes) = std::fs::read("assets/fonts/Manrope-Regular.ttf") {
        fonts.font_data.insert(
            "Manrope".to_owned(),
            egui::FontData::from_owned(manrope_bytes),
        );
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "Manrope".to_owned());
    }

    // Load Bebas Neue
    if let Ok(bebas_bytes) = std::fs::read("assets/fonts/BebasNeue-Regular.ttf") {
        fonts.font_data.insert(
            "BebasNeue".to_owned(),
            egui::FontData::from_owned(bebas_bytes),
        );
    }

    // Load Noto Sans
    if let Ok(noto_bytes) = std::fs::read("assets/fonts/NotoSans-Regular.ttf") {
        fonts.font_data.insert(
            "NotoSans".to_owned(),
            egui::FontData::from_owned(noto_bytes),
        );
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().push("NotoSans".to_owned());
    }

    ctx.set_fonts(fonts);
}

fn key_pressed_custom(
    input: &egui::InputState,
    custom: &std::collections::HashMap<String, String>,
    action_id: &str,
    default_key: egui::Key,
) -> bool {
    if let Some(binding) = custom.get(action_id) {
        let trimmed = binding.trim();
        if !trimmed.is_empty() {
            let mapped = match trimmed {
                "[" => Some(egui::Key::OpenBracket),
                "]" => Some(egui::Key::CloseBracket),
                "=" | "+" => Some(egui::Key::Equals),
                "-" => Some(egui::Key::Minus),
                _ => egui::Key::from_name(trimmed),
            };
            if let Some(k) = mapped {
                return input.key_pressed(k);
            }
        }
    }
    input.key_pressed(default_key)
}

#[cfg(test)]
mod ui_audit_tests {
    use super::*;
    use crate::project::model::{MediaAsset, MediaKind};

    fn make_raw(width: f32, height: f32, events: Vec<egui::Event>, modifiers: egui::Modifiers) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(width, height))),
            events,
            modifiers,
            ..Default::default()
        }
    }

    fn key_events(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]
    }

    fn setup_app() -> (egui::Context, FrameForgeApp) {
        let ctx = egui::Context::default();
        let mut app = FrameForgeApp::new_with_ctx(&ctx);
        app.crash_recovery_dialog.is_open = false;
        let asset = MediaAsset {
            id: "asset_test_1".to_string(),
            name: "test_clip.mp4".to_string(),
            path: PathBuf::from("assets/test/green_screen.mp4"),
            kind: MediaKind::Video,
            duration_us: 4_000_000,
            width: 1280,
            height: 720,
            fps: 30.0,
            has_audio: true,
            codec: "h264".to_string(),
            sample_rate: 48000,
            channels: 2,
            thumbnail_path: None,
            contact_sheet_path: None,
            waveform_path: None,
            proxy_path: None,
        };
        app.project.media.push(asset.clone());
        let mut c1 = Clip::new_video(&asset.id, 4_000_000);
        c1.id = "clip_1".to_string();
        app.project.tracks[0].clips.push(c1);
        app.selected_clip_id = Some("clip_1".to_string());
        app.project.tracks[0].clips[0].is_selected = true;
        // Warmup frame
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        (ctx, app)
    }

    #[test]
    fn audit_all_shortcuts_and_state() {
        let (ctx, mut app) = setup_app();
        let none = egui::Modifiers::NONE;
        let shift = egui::Modifiers { shift: true, ..Default::default() };
        let cmd = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        let alt = egui::Modifiers { alt: true, ..Default::default() };

        // 1. Playback & Shuttle
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Space, none), none), |c| app.render_frame(c));
        assert!(app.playhead.is_playing, "Space should start playback");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::K, none), none), |c| app.render_frame(c));
        assert!(!app.playhead.is_playing, "K should pause playback");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::L, none), none), |c| app.render_frame(c));
        assert!(app.playhead.shuttle.rate() > 0.0, "L should shuttle forward");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::J, none), none), |c| app.render_frame(c));
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::K, none), none), |c| app.render_frame(c));

        // 2. Navigation: Right, Left, Shift+Right, Home, End, I, O
        app.seek_playhead(0);
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::ArrowRight, none), none), |c| app.render_frame(c));
        assert!(app.playhead.time_us > 0, "ArrowRight step forward");
        let t1 = app.playhead.time_us;
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::ArrowRight, shift), shift), |c| app.render_frame(c));
        assert!(app.playhead.time_us > t1 * 5, "Shift+ArrowRight 10 frames");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::ArrowLeft, none), none), |c| app.render_frame(c));
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::I, none), none), |c| app.render_frame(c));
        assert!(app.playhead.in_point_us.is_some(), "I should set in point");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::End, none), none), |c| app.render_frame(c));
        assert_eq!(app.playhead.time_us, 4_000_000, "End jumps to project end");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::O, none), none), |c| app.render_frame(c));
        assert_eq!(app.playhead.out_point_us, Some(4_000_000), "O sets out point");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Home, none), none), |c| app.render_frame(c));
        assert_eq!(app.playhead.time_us, 0, "Home jumps to 0");

        // 3. View & Edit Tools: G, F, Escape, V/B/Y/U/Z, N, 1..9
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::G, none), none), |c| app.render_frame(c));
        assert!(app.preview.show_safe_guides, "G toggles guides");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::F, none), none), |c| app.render_frame(c));
        assert!(app.preview.fullscreen, "F toggles fullscreen");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Escape, none), none), |c| app.render_frame(c));
        assert!(!app.preview.fullscreen, "Escape exits fullscreen");

        for (k, tool) in [
            (egui::Key::B, EditTool::Blade),
            (egui::Key::Y, EditTool::Slip),
            (egui::Key::U, EditTool::Slide),
            (egui::Key::Z, EditTool::Zoom),
            (egui::Key::V, EditTool::Select),
        ] {
            let _ = ctx.run(make_raw(1440.0, 900.0, key_events(k, none), none), |c| app.render_frame(c));
            assert_eq!(app.timeline.toolbar.current_tool, tool, "Tool key {:?} failed", k);
        }
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Num5, none), none), |c| app.render_frame(c));
        assert_eq!(app.media_bin.current_tab, BrowserTab::Effects, "5 switches Browser to Effects");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Num9, none), none), |c| app.render_frame(c));
        assert_eq!(app.inspector.current_tab, InspectorTab::Color, "9 switches Inspector to Color");

        let snap_before = app.timeline.toolbar.snapping_enabled;
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::N, none), none), |c| app.render_frame(c));
        assert_ne!(app.timeline.toolbar.snapping_enabled, snap_before, "N toggles snap");

        // 4. Ctrl+N test specifically! (Check whether Ctrl+N ALSO triggers Snap toggle N)
        let snap_pre_ctrln = app.timeline.toolbar.snapping_enabled;
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::N, cmd), cmd), |c| app.render_frame(c));
        assert!(app.new_project_dialog.is_open, "Ctrl+N MUST open New Project dialog");
        assert_eq!(app.timeline.toolbar.snapping_enabled, snap_pre_ctrln, "Ctrl+N must NOT toggle Snap");
        app.new_project_dialog.is_open = false;

        // 5. Split (S), Marker (M), Copy (Ctrl+C), Paste (Ctrl+V), Duplicate (Ctrl+D), Select All (Ctrl+A), Delete, Alt+Delete, Undo/Redo
        app.seek_playhead(1_500_000);
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::S, none), none), |c| app.render_frame(c));
        assert_eq!(app.project.tracks[0].clips.len(), 2, "S should split clip at playhead");

        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::M, none), none), |c| app.render_frame(c));
        assert_eq!(app.project.markers.len(), 1, "M should add marker");

        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::C, cmd), cmd), |c| app.render_frame(c));
        assert!(app.clipboard_clip.is_some(), "Ctrl+C copies clip");
        app.seek_playhead(5_000_000);
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::V, cmd), cmd), |c| app.render_frame(c));
        assert_eq!(app.project.tracks[0].clips.len(), 3, "Ctrl+V pastes clip");

        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::D, cmd), cmd), |c| app.render_frame(c));
        assert_eq!(app.project.tracks[0].clips.len(), 4, "Ctrl+D duplicates clip");

        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::A, cmd), cmd), |c| app.render_frame(c));
        assert!(app.project.tracks[0].clips.iter().all(|c| c.is_selected), "Ctrl+A selects all clips");

        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Delete, alt), alt), |c| app.render_frame(c));
        assert_eq!(app.project.tracks[0].clips.len(), 0, "Alt+Delete deletes selected clips");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Z, cmd), cmd), |c| app.render_frame(c));
        assert_eq!(app.project.tracks[0].clips.len(), 4, "Ctrl+Z restores deleted clips");
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::Y, cmd), cmd), |c| app.render_frame(c));
        assert_eq!(app.project.tracks[0].clips.len(), 0, "Ctrl+Y redoes delete");

        // 6. Ctrl+E & F1 shortcuts
        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::E, cmd), cmd), |c| app.render_frame(c));
        assert!(app.export_dialog.is_open, "Ctrl+E opens Export dialog");
        app.export_dialog.is_open = false;

        let _ = ctx.run(make_raw(1440.0, 900.0, key_events(egui::Key::F1, none), none), |c| app.render_frame(c));
        assert!(app.shortcuts_overlay.is_open, "F1 opens Shortcuts overlay");
        app.shortcuts_overlay.is_open = false;

        println!("AUDIT_SHORTCUTS: ALL PASSED");
    }

    fn find_text_in_shapes(out: &egui::FullOutput, target: &str) -> Vec<(egui::Pos2, egui::Rect)> {
        fn walk(shape: &egui::epaint::Shape, clip: egui::Rect, target: &str, hits: &mut Vec<(egui::Pos2, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(ts) => {
                    if ts.galley.text().contains(target) {
                        hits.push((ts.pos, clip));
                    }
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk(s, clip, target, hits);
                    }
                }
                _ => {}
            }
        }
        let mut hits = Vec::new();
        for cs in &out.shapes {
            walk(&cs.shape, cs.clip_rect, target, &mut hits);
        }
        hits
    }

    fn click_at(ctx: &egui::Context, app: &mut FrameForgeApp, pos: egui::Pos2) -> egui::FullOutput {
        let evs = vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ];
        ctx.run(make_raw(1440.0, 900.0, evs, egui::Modifiers::NONE), |c| app.render_frame(c))
    }

    #[test]
    fn audit_modals_layout_and_chroma() {
        let (ctx, mut app) = setup_app();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1440.0, 900.0));

        // 1. Track Header Row 2 (M/S/L/H + 0.0dB) visibility check
        let main_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let m_hits = find_text_in_shapes(&main_out, "M");
        let track_m = m_hits.iter().find(|(p, c)| c.max.x <= 200.0 && p.y > 540.0);
        let m_visible = track_m.map(|(p, c)| c.contains(*p)).unwrap_or(false);
        println!("CHECK_TRACK_HEADER_M_CHIP: pos={:?} visible_in_clip={}", track_m, m_visible);
        assert!(m_visible, "Track header M chip must be visible inside clip rect");
        let db_hits = find_text_in_shapes(&main_out, "dB");
        let track_db = db_hits.iter().find(|(p, _)| p.x < 250.0 && p.y > 540.0);
        let db_visible = track_db.map(|(p, c)| c.contains(*p)).unwrap_or(false);
        println!("CHECK_TRACK_HEADER_DB: {:?} visible={}", track_db, db_visible);
        assert!(db_visible, "Track header dB DragValue must be visible inside clip rect");

        // 2. Check Welcome Toast floats cleanly above the 28px bottom status bar (y >= 872.0)
        let toast_hits = find_text_in_shapes(&main_out, "Welcome to FrameForge");
        let status_hits = find_text_in_shapes(&main_out, "Cache:");
        println!("CHECK_TOAST_POS: {:?} CHECK_STATUS_CACHE_POS: {:?}", toast_hits, status_hits);
        assert!(!toast_hits.is_empty(), "Welcome toast must render");
        assert!(toast_hits[0].0.y < 840.0, "Toast must sit cleanly above the 28px bottom status bar, got y={}", toast_hits[0].0.y);

        // 3. Test NewProjectDialog Create Project & Cancel
        app.new_project_dialog.is_open = true;
        app.new_project_dialog.name = "AuditProj".to_string();
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let dlg_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let create_hits = find_text_in_shapes(&dlg_out, "Create Project");
        println!("CHECK_NEW_PROJ_CREATE_BTN: {:?}", create_hits);
        let (pos, _) = create_hits.first().expect("Create Project button must be rendered");
        let _ = click_at(&ctx, &mut app, *pos + egui::Vec2::new(12.0, 6.0));
        println!("CHECK_NEW_PROJ_CREATE_CLOSED: is_open={} name={}", app.new_project_dialog.is_open, app.project.name);
        assert!(!app.new_project_dialog.is_open && app.project.name == "AuditProj");

        app.new_project_dialog.is_open = true;
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let dlg2_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let (c_pos, _) = find_text_in_shapes(&dlg2_out, "Cancel").into_iter().next().expect("Cancel button rendered");
        let _ = click_at(&ctx, &mut app, c_pos + egui::Vec2::new(10.0, 5.0));
        println!("CHECK_NEW_PROJ_CANCEL_CLOSED: is_open={}", app.new_project_dialog.is_open);
        assert!(!app.new_project_dialog.is_open);

        // 4. Test SettingsDialog Save & Close
        app.settings_dialog.is_open = true;
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let s_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let save_hits = find_text_in_shapes(&s_out, "Save & Close");
        println!("CHECK_SETTINGS_SAVE_HITS: {:?}", save_hits);
        let (s_pos, _) = save_hits.first().expect("Settings Save & Close button must be visible on 1440x900");
        assert!(screen.contains(*s_pos), "Save & Close must lie inside 1440x900 screen");
        let _ = click_at(&ctx, &mut app, *s_pos + egui::Vec2::new(10.0, 5.0));
        println!("CHECK_SETTINGS_SAVE_CLOSED: is_open={}", app.settings_dialog.is_open);
        assert!(!app.settings_dialog.is_open, "SettingsDialog must close on Save & Close");

        // 5. Test ExportDialog + Add to Batch Queue + Close
        app.export_dialog.is_open = true;
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let e_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        if let Some((pos, _)) = find_text_in_shapes(&e_out, "+ Add to Batch Queue").first() {
            let _ = click_at(&ctx, &mut app, *pos + egui::Vec2::new(10.0, 5.0));
        }
        let batch_len = app.export_dialog.batch_queue.len();
        let e_out2 = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let (ec_pos, _) = find_text_in_shapes(&e_out2, "Close").into_iter().last().expect("Export Close rendered");
        let _ = click_at(&ctx, &mut app, ec_pos + egui::Vec2::new(8.0, 5.0));
        println!("CHECK_EXPORT_MODAL: batch_len={} closed={}", batch_len, !app.export_dialog.is_open);
        assert!(batch_len == 1 && !app.export_dialog.is_open);

        // 6. Test ShortcutsOverlay Close & screen containment on frame 2+
        app.shortcuts_overlay.is_open = true;
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let sh_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let close_hits = find_text_in_shapes(&sh_out, "Close");
        let close_btn = close_hits.iter().find(|(p, c)| screen.contains(*p) && c.contains(*p) && p.y > 400.0);
        println!("CHECK_SHORTCUTS_CLOSE: hits={:?} visible={}", close_hits, close_btn.is_some());
        let (sh_pos, _) = close_btn.expect("ShortcutsOverlay Close button must remain visible on frame 2+");
        let _ = click_at(&ctx, &mut app, *sh_pos + egui::Vec2::new(8.0, 5.0));
        println!("CHECK_SHORTCUTS_CLOSED: is_open={}", app.shortcuts_overlay.is_open);
        assert!(!app.shortcuts_overlay.is_open, "ShortcutsOverlay must close when clicking Close");

        // 7. Test AiModelsDialog Close & ErrorDialog Dismiss
        app.ai_dialog.open = true;
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let ai_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let (ai_pos, _) = find_text_in_shapes(&ai_out, "Close").into_iter().last().expect("AI Close rendered");
        let _ = click_at(&ctx, &mut app, ai_pos + egui::Vec2::new(8.0, 5.0));
        println!("CHECK_AI_DIALOG_CLOSED: is_open={}", app.ai_dialog.open);
        assert!(!app.ai_dialog.open);

        app.error_dialog.open_error("Err", "Sample failure", Some("ffmpeg line".to_string()));
        let _ = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let er_out = ctx.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app.render_frame(c));
        let (er_pos, _) = find_text_in_shapes(&er_out, "Dismiss").into_iter().next().expect("Dismiss rendered");
        let _ = click_at(&ctx, &mut app, er_pos + egui::Vec2::new(8.0, 5.0));
        println!("CHECK_ERROR_DIALOG_CLOSED: is_open={}", app.error_dialog.is_open);
        assert!(!app.error_dialog.is_open);

        // 8. Test EditTool::Zoom click behavior on empty timeline lane
        app.timeline.toolbar.current_tool = EditTool::Zoom;
        let zoom_before = app.timeline.toolbar.zoom_level;
        let _ = click_at(&ctx, &mut app, egui::Pos2::new(500.0, 700.0));
        println!("CHECK_ZOOM_TOOL_CLICK: before={} after={} (changed={})", zoom_before, app.timeline.toolbar.zoom_level, (app.timeline.toolbar.zoom_level - zoom_before).abs() > 0.1);
        assert!(app.timeline.toolbar.zoom_level > zoom_before + 1.0, "Zoom tool click must zoom timeline in");

        // 9. Test Chroma Key via PreviewAction::EyedropColor + Timeline Context Actions + List badges/Favorites filter
        let (ctx2, mut app2) = setup_app();
        app2.handle_inspector_actions(vec![InspectorAction::ActivateEyedropper]);
        assert!(app2.preview.eyedropper_active, "ActivateEyedropper sets flag");
        app2.handle_preview_actions(vec![PreviewAction::EyedropColor([0.0, 1.0, 0.0])]);
        let ck_eff = app2.project.tracks[0].clips[0].effects.iter().find(|e| e.effect_id == "chroma_key");
        println!("CHECK_EYEDROP_CHROMA: enabled={:?}", ck_eff.map(|e| e.enabled));
        assert_eq!(ck_eff.map(|e| e.enabled), Some(true));

        app2.handle_timeline_actions(vec![
            TimelineAction::SetClipSpeedConstant { clip_id: "clip_1".to_string(), rate: 2.0 },
            TimelineAction::SetClipSpeedCurve { clip_id: "clip_1".to_string() },
            TimelineAction::InsertFreezeFrame { clip_id: "clip_1".to_string() },
            TimelineAction::AddClipToFavorites { clip_id: "clip_1".to_string() },
            TimelineAction::AddTrackAt { index: 0, kind: TrackKind::Video },
            TimelineAction::InsertMarkerAt { time_us: 1_200_000 },
            TimelineAction::SelectAllClips,
        ]);
        let ff_cnt = app2.project.tracks.iter().flat_map(|t| t.clips.iter()).find(|c| c.id == "clip_1").map(|c| c.speed.freeze_frames.len()).unwrap_or(0);
        println!(
            "CHECK_CTX_ACTIONS: tracks={} markers={} favorites={} freeze_frames={}",
            app2.project.tracks.len(),
            app2.project.markers.len(),
            app2.media_bin.favorite_assets.len(),
            ff_cnt
        );
        assert_eq!(app2.project.tracks.len(), 4);
        assert_eq!(app2.project.markers.len(), 1);
        assert_eq!(app2.media_bin.favorite_assets.len(), 1);
        assert_eq!(ff_cnt, 1);

        // Verify List view renders FAV badge & filter_favorites_only keeps favorited asset
        app2.media_bin.view_mode = crate::ui::panels::media_bin::MediaViewMode::List;
        app2.media_bin.filter_favorites_only = true;
        let list_out = ctx2.run(make_raw(1440.0, 900.0, vec![], egui::Modifiers::NONE), |c| app2.render_frame(c));
        let fav_hits = find_text_in_shapes(&list_out, "FAV");
        println!("CHECK_LIST_VIEW_FAV_BADGE: hits={:?}", fav_hits);
        assert!(!fav_hits.is_empty(), "List view must render FAV badge for favorited media");

        // 10. Verify preserve_pitch changes processed PCM at 2.0x speed
        let mut proj_pitch = Project::default();
        let speech_path = PathBuf::from("assets/test/speech.wav");
        let speech_asset = MediaAsset {
            id: "sp_1".to_string(),
            name: "speech.wav".to_string(),
            path: speech_path,
            kind: MediaKind::Audio,
            duration_us: 2_000_000,
            width: 0,
            height: 0,
            fps: 0.0,
            has_audio: true,
            codec: "pcm_s16le".to_string(),
            sample_rate: 48000,
            channels: 2,
            thumbnail_path: None,
            contact_sheet_path: None,
            waveform_path: None,
            proxy_path: None,
        };
        proj_pitch.media.push(speech_asset);
        let mut sp_clip = Clip::new_video("sp_1", 1_000_000);
        sp_clip.speed.mode = crate::project::model::SpeedMode::Constant { rate: 2.0 };
        sp_clip.speed.preserve_pitch = false;
        proj_pitch.tracks[1].clips.push(sp_clip);
        let pcm_raw = AudioEngine::mix_timeline_audio_offline(&proj_pitch, 0, 500_000);
        proj_pitch.tracks[1].clips[0].speed.preserve_pitch = true;
        let pcm_preserved = AudioEngine::mix_timeline_audio_offline(&proj_pitch, 0, 500_000);
        assert_ne!(pcm_raw, pcm_preserved, "preserve_pitch=true must apply rubato pitch compensation at 2.0x speed");
        println!("CHECK_PRESERVE_PITCH_AUDIO: diff_verified=true len={}", pcm_preserved.len());
    }

    #[test]
    fn audit_media_bin_scrolling() {
        let ctx = egui::Context::default();
        let mut app = FrameForgeApp::new_with_ctx(&ctx);
        app.crash_recovery_dialog.is_open = false;
        app.selected_clip_id = None;
        app.media_bin.view_mode = crate::ui::panels::media_bin::MediaViewMode::Grid;

        for i in 0..14 {
            app.project.media.push(MediaAsset {
                id: format!("scroll_asset_{:02}", i),
                name: format!("ScrollClip_{:02}.mp4", i),
                path: PathBuf::from("assets/test/green_screen.mp4"),
                kind: MediaKind::Video,
                duration_us: 3_000_000,
                width: 1280,
                height: 720,
                fps: 30.0,
                has_audio: true,
                codec: "h264".to_string(),
                sample_rate: 48000,
                channels: 2,
                thumbnail_path: None,
                contact_sheet_path: None,
                waveform_path: None,
                proxy_path: None,
            });
        }

        let mut time = 0.0_f64;
        let mut step_raw = |events: Vec<egui::Event>| -> egui::RawInput {
            time += 1.0 / 60.0;
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::new(1440.0, 900.0))),
                events,
                modifiers: egui::Modifiers::NONE,
                time: Some(time),
                predicted_dt: 1.0 / 60.0,
                ..Default::default()
            }
        };

        // Warmup frames (Grid view)
        let _ = ctx.run(step_raw(vec![]), |c| app.render_frame(c));
        let before_out = ctx.run(step_raw(vec![]), |c| app.render_frame(c));
        let y0_before = find_text_in_shapes(&before_out, "ScrollClip_00.mp4")
            .first()
            .map(|(p, _)| p.y)
            .expect("ScrollClip_00 visible before scroll");
        let y1_before = find_text_in_shapes(&before_out, "ScrollClip_01.mp4")
            .first()
            .map(|(p, _)| p.y)
            .expect("ScrollClip_01 visible before scroll");
        let y2_before = find_text_in_shapes(&before_out, "ScrollClip_02.mp4")
            .first()
            .map(|(p, _)| p.y);
        println!("GRID_BEFORE: clip00_y={y0_before} clip01_y={y1_before} clip02_y={y2_before:?}");

        // Send wheel down inside Media Browser left_rect
        let _ = ctx.run(
            step_raw(vec![
                egui::Event::PointerMoved(egui::Pos2::new(140.0, 320.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::Vec2::new(0.0, -320.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]),
            |c| app.render_frame(c),
        );
        let mut after_out = before_out;
        for _ in 0..10 {
            after_out = ctx.run(step_raw(vec![egui::Event::PointerMoved(egui::Pos2::new(140.0, 320.0))]), |c| app.render_frame(c));
        }

        let y1_after = find_text_in_shapes(&after_out, "ScrollClip_01.mp4")
            .first()
            .map(|(p, _)| p.y);
        let y2_after = find_text_in_shapes(&after_out, "ScrollClip_02.mp4")
            .first()
            .map(|(p, _)| p.y);
        println!("GRID_AFTER: clip01_y={y1_after:?} clip02_y={y2_after:?}");
        let y1_a = y1_after.expect("ScrollClip_01 should still be visible after scrolling down");
        let y2_a = y2_after.expect("ScrollClip_02 should scroll into view after scrolling down");
        assert!(
            y1_before - y1_a > 150.0,
            "Grid view must scroll ScrollClip_01 upward by >150px (before={y1_before}, after={y1_a})"
        );
        assert!(y2_before.is_none(), "ScrollClip_02 should start below the viewport");
        assert!(y2_a > 0.0 && y2_a < 580.0, "ScrollClip_02 should be inside left_rect bounds after scroll (y={y2_a})");

        // Ensure 2 idle frames do not reset scroll offset (Inspector runs with no clip selected!)
        let _ = ctx.run(step_raw(vec![]), |c| app.render_frame(c));
        let idle_out = ctx.run(step_raw(vec![]), |c| app.render_frame(c));
        let y2_idle = find_text_in_shapes(&idle_out, "ScrollClip_02.mp4")
            .first()
            .map(|(p, _)| p.y)
            .expect("ScrollClip_02 still visible after idle frames");
        println!("GRID_AFTER_IDLE: clip02_y={y2_idle}");
        assert!(
            (y2_idle - y2_a).abs() < 40.0,
            "Idle frames must not reset Media Browser scroll (scrolled={y2_a}, idle={y2_idle})"
        );

        // Verify List view scrolling with 25 items
        for i in 14..25 {
            app.project.media.push(MediaAsset {
                id: format!("scroll_asset_{:02}", i),
                name: format!("ScrollClip_{:02}.mp4", i),
                path: PathBuf::from("assets/test/green_screen.mp4"),
                kind: MediaKind::Video,
                duration_us: 3_000_000,
                width: 1280,
                height: 720,
                fps: 30.0,
                has_audio: true,
                codec: "h264".to_string(),
                sample_rate: 48000,
                channels: 2,
                thumbnail_path: None,
                contact_sheet_path: None,
                waveform_path: None,
                proxy_path: None,
            });
        }
        app.media_bin.view_mode = crate::ui::panels::media_bin::MediaViewMode::List;
        let _ = ctx.run(step_raw(vec![]), |c| app.render_frame(c));
        let list_before = ctx.run(step_raw(vec![]), |c| app.render_frame(c));
        let visible_clips = |out: &egui::FullOutput| -> Vec<(usize, f32)> {
            (0..25)
                .filter_map(|i| {
                    let name = format!("ScrollClip_{:02}.mp4", i);
                    find_text_in_shapes(out, &name)
                        .into_iter()
                        .find(|(p, c)| c.contains(*p))
                        .map(|(p, _)| (i, p.y))
                })
                .collect()
        };

        let vis_before = visible_clips(&list_before);

        let _ = ctx.run(
            step_raw(vec![
                egui::Event::PointerMoved(egui::Pos2::new(140.0, 320.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::Vec2::new(0.0, -320.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ]),
            |c| app.render_frame(c),
        );
        let mut list_after = list_before;
        for _ in 0..10 {
            list_after = ctx.run(step_raw(vec![egui::Event::PointerMoved(egui::Pos2::new(140.0, 320.0))]), |c| app.render_frame(c));
        }
        let vis_after = visible_clips(&list_after);
        println!("LIST_SCROLL: before={vis_before:?} after={vis_after:?}");
        assert!(!vis_before.is_empty() && !vis_after.is_empty(), "List view must show clips before and after scroll");
        assert!(
            vis_after.last().unwrap().0 > vis_before.last().unwrap().0,
            "Later clips must scroll into view in List view (before={vis_before:?}, after={vis_after:?})"
        );
        if let Some((idx, y_b)) = vis_before.iter().find(|(i, _)| vis_after.iter().any(|(j, _)| j == i)) {
            let y_a = vis_after.iter().find(|(j, _)| j == idx).unwrap().1;
            assert!(
                y_b - y_a > 150.0,
                "Clip {idx:02} must scroll upward by >150px in List view (before={y_b}, after={y_a})"
            );
        }
    }
}
