use crate::effects::{
    db_to_linear, evaluate_speed_rate, parse_audio_fx_from_clip, process_clip_audio_fx,
};
use crate::media::thumbnail::read_raw_audio_f32_stereo;
use crate::project::model::{Keyframe, Project, PropertyId, SpeedSpec, TrackKind};
use crate::render::eval_float_keyframe;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub struct AudioClipMixItem {
    pub timeline_start_us: i64,
    pub duration_us: i64,
    pub source_in_us: i64,
    pub source_out_us: i64,
    pub track_gain_linear: f32,
    pub speed: SpeedSpec,
    pub keyframes: Vec<Keyframe>,
    pub pcm: Arc<Vec<f32>>, // processed f32 stereo @ 48kHz
}

pub struct AudioEngine {
    pub is_playing: Arc<AtomicBool>,
    pub playhead_us: Arc<AtomicI64>,
    pub seek_epoch: Arc<AtomicI64>,
    pub playback_rate: Arc<Mutex<f32>>,
    pub peak_level: Arc<Mutex<f32>>,
    pub rms_level: Arc<Mutex<f32>>,
    pub mix_items: Arc<Mutex<Vec<AudioClipMixItem>>>,
    pcm_cache: Mutex<HashMap<String, Arc<Vec<f32>>>>,
    _stream: Option<cpal::Stream>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        let is_playing = Arc::new(AtomicBool::new(false));
        let playhead_us = Arc::new(AtomicI64::new(0));
        let seek_epoch = Arc::new(AtomicI64::new(0));
        let playback_rate = Arc::new(Mutex::new(1.0f32));
        let peak_level = Arc::new(Mutex::new(0.0f32));
        let rms_level = Arc::new(Mutex::new(0.0f32));
        let mix_items = Arc::new(Mutex::new(Vec::<AudioClipMixItem>::new()));

        let stream = Self::init_cpal_stream(
            is_playing.clone(),
            playhead_us.clone(),
            seek_epoch.clone(),
            playback_rate.clone(),
            peak_level.clone(),
            rms_level.clone(),
            mix_items.clone(),
        );

        Self {
            is_playing,
            playhead_us,
            seek_epoch,
            playback_rate,
            peak_level,
            rms_level,
            mix_items,
            pcm_cache: Mutex::new(HashMap::new()),
            _stream: stream,
        }
    }

    fn init_cpal_stream(
        is_playing: Arc<AtomicBool>,
        playhead_us: Arc<AtomicI64>,
        seek_epoch: Arc<AtomicI64>,
        playback_rate: Arc<Mutex<f32>>,
        peak_level: Arc<Mutex<f32>>,
        rms_level: Arc<Mutex<f32>>,
        mix_items: Arc<Mutex<Vec<AudioClipMixItem>>>,
    ) -> Option<cpal::Stream> {
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let supported_config = device.default_output_config().ok()?;
        let device_rate = supported_config.sample_rate().0 as f64;
        let channels = supported_config.channels() as usize;
        let config: cpal::StreamConfig = supported_config.into();

        let err_fn = |err| log::error!("cpal audio stream error: {}", err);
        let mut local_cursor_us = 0i64;
        let mut last_epoch = -1i64;

        let stream = device
            .build_output_stream(
                &config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    if !is_playing.load(Ordering::Relaxed) {
                        for s in data.iter_mut() {
                            *s = 0.0;
                        }
                        local_cursor_us = playhead_us.load(Ordering::Relaxed);
                        *peak_level.lock() = 0.0;
                        *rms_level.lock() = 0.0;
                        return;
                    }

                    let rate = *playback_rate.lock();
                    let cur_epoch = seek_epoch.load(Ordering::Relaxed);
                    let ui_time = playhead_us.load(Ordering::Relaxed);
                    if cur_epoch != last_epoch || (local_cursor_us - ui_time).abs() > 80_000 {
                        local_cursor_us = ui_time;
                        last_epoch = cur_epoch;
                    }
                    let start_us = local_cursor_us;
                    let items = mix_items.lock();

                    let frames = data.len() / channels.max(1);
                    let us_per_frame = (1_000_000.0 / device_rate) * (rate as f64);
                    local_cursor_us += ((frames as f64) * us_per_frame) as i64;

                    let mut peak = 0.0f32;
                    let mut sum_sq = 0.0f32;
                    let mut count = 0usize;

                    for f in 0..frames {
                        let t_us = start_us + ((f as f64) * us_per_frame) as i64;
                        let (l, r) = sample_mix_items_at(&items, t_us);
                        let base = f * channels;
                        if channels >= 2 {
                            data[base] = l;
                            data[base + 1] = r;
                            for c in 2..channels {
                                data[base + c] = 0.5 * (l + r);
                            }
                        } else if channels == 1 {
                            data[base] = 0.5 * (l + r);
                        }

                        let abs_m = l.abs().max(r.abs());
                        if abs_m > peak {
                            peak = abs_m;
                        }
                        sum_sq += 0.5 * (l * l + r * r);
                        count += 1;
                    }

                    let rms = if count > 0 {
                        (sum_sq / count as f32).sqrt()
                    } else {
                        0.0
                    };
                    *peak_level.lock() = peak;
                    *rms_level.lock() = rms;
                },
                err_fn,
                None,
            )
            .ok()?;

        let _ = stream.play();
        Some(stream)
    }

    pub fn preload_asset_audio(&self, asset_id: &str, path: &std::path::Path) {
        if self.pcm_cache.lock().contains_key(asset_id) {
            return;
        }
        if let Ok(samples) = read_raw_audio_f32_stereo(path, 0.0) {
            self.pcm_cache
                .lock()
                .insert(asset_id.to_string(), Arc::new(samples));
        }
    }

    pub fn has_cached_pcm(&self, asset_id: &str) -> bool {
        self.pcm_cache.lock().contains_key(asset_id)
    }

    pub fn get_cached_pcm(&self, asset_id: &str) -> Option<Arc<Vec<f32>>> {
        self.pcm_cache.lock().get(asset_id).cloned()
    }

    pub fn insert_cached_pcm(&self, asset_id: String, samples: Vec<f32>) {
        self.pcm_cache.lock().insert(asset_id, Arc::new(samples));
    }

    pub fn sync_project_audio(&self, project: &Project) {
        let cache = self.pcm_cache.lock();
        let mut items = Vec::new();
        let any_audio_solo = project
            .tracks
            .iter()
            .any(|t| t.solo && matches!(t.kind, TrackKind::Video | TrackKind::Audio));

        for track in &project.tracks {
            if track.muted
                || (any_audio_solo && !track.solo)
                || matches!(
                    track.kind,
                    TrackKind::Text | TrackKind::Sticker | TrackKind::Adjustment
                )
            {
                continue;
            }
            let track_gain = db_to_linear(track.volume_db);
            for clip in &track.clips {
                if let Some(ref aid) = clip.asset_id {
                    if let Some(raw_pcm) = cache.get(aid) {
                        let mut fx = parse_audio_fx_from_clip(clip);
                        if fx.mute {
                            continue;
                        }
                        if let Some(ref tr) = clip.transition_in {
                            fx.fade_in_sec = fx.fade_in_sec.max(tr.duration_us as f32 / 1e6);
                        }
                        if let Some(ref tr) = clip.transition_out {
                            fx.fade_out_sec = fx.fade_out_sec.max(tr.duration_us as f32 / 1e6);
                        }
                        if clip.speed.preserve_pitch {
                            let avg_rate = effective_clip_speed_rate(&clip.speed).clamp(0.1, 10.0);
                            if (avg_rate - 1.0).abs() > 0.03 {
                                fx.pitch_semitones = (fx.pitch_semitones - 12.0 * avg_rate.log2()).clamp(-24.0, 24.0);
                            }
                        }
                        let processed = process_clip_audio_fx(raw_pcm, &fx);
                        items.push(AudioClipMixItem {
                            timeline_start_us: clip.timeline_start_us,
                            duration_us: clip.duration_us,
                            source_in_us: clip.source_in_us,
                            source_out_us: clip.source_out_us,
                            track_gain_linear: track_gain,
                            speed: clip.speed.clone(),
                            keyframes: clip.keyframes.clone(),
                            pcm: Arc::new(processed),
                        });
                    }
                }
            }
        }
        *self.mix_items.lock() = items;
    }

    pub fn notify_seek(&self, time_us: i64) {
        self.playhead_us.store(time_us, Ordering::Relaxed);
        self.seek_epoch.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_transport(&self, playing: bool, time_us: i64, rate: f32) {
        self.is_playing.store(playing, Ordering::Relaxed);
        self.playhead_us.store(time_us, Ordering::Relaxed);
        *self.playback_rate.lock() = rate;
    }

    pub fn get_levels(&self) -> (f32, f32) {
        let peak = *self.peak_level.lock();
        let rms = *self.rms_level.lock();
        (peak, rms)
    }

    pub fn mix_timeline_to_f32(&self, project: &Project, start_us: i64, end_us: i64) -> Vec<f32> {
        self.sync_project_audio(project);
        let items = self.mix_items.lock();
        let dur_sec = ((end_us - start_us).max(0) as f64) / 1_000_000.0;
        let total_frames = (dur_sec * 48000.0).ceil() as usize;
        let mut out = vec![0.0f32; total_frames * 2];

        for f in 0..total_frames {
            let t_us = start_us + ((f as f64 / 48000.0) * 1_000_000.0) as i64;
            let (l, r) = sample_mix_items_at(&items, t_us);
            out[f * 2] = l;
            out[f * 2 + 1] = r;
        }
        out
    }

    pub fn mix_timeline_audio_offline(project: &Project, start_us: i64, end_us: i64) -> Vec<f32> {
        let mut local_pcm: HashMap<String, Arc<Vec<f32>>> = HashMap::new();
        for asset in &project.media {
            if asset.has_audio || asset.kind == crate::project::model::MediaKind::Audio {
                if let Ok(samples) = read_raw_audio_f32_stereo(&asset.path, 0.0) {
                    local_pcm.insert(asset.id.clone(), Arc::new(samples));
                }
            }
        }

        let mut items = Vec::new();
        let any_audio_solo = project
            .tracks
            .iter()
            .any(|t| t.solo && matches!(t.kind, TrackKind::Video | TrackKind::Audio));

        for track in &project.tracks {
            if track.muted
                || (any_audio_solo && !track.solo)
                || matches!(
                    track.kind,
                    TrackKind::Text | TrackKind::Sticker | TrackKind::Adjustment
                )
            {
                continue;
            }
            let track_gain = db_to_linear(track.volume_db);
            for clip in &track.clips {
                if let Some(ref aid) = clip.asset_id {
                    if let Some(raw_pcm) = local_pcm.get(aid) {
                        let mut fx = parse_audio_fx_from_clip(clip);
                        if fx.mute {
                            continue;
                        }
                        if let Some(ref tr) = clip.transition_in {
                            fx.fade_in_sec = fx.fade_in_sec.max(tr.duration_us as f32 / 1e6);
                        }
                        if let Some(ref tr) = clip.transition_out {
                            fx.fade_out_sec = fx.fade_out_sec.max(tr.duration_us as f32 / 1e6);
                        }
                        if clip.speed.preserve_pitch {
                            let avg_rate = effective_clip_speed_rate(&clip.speed).clamp(0.1, 10.0);
                            if (avg_rate - 1.0).abs() > 0.03 {
                                fx.pitch_semitones = (fx.pitch_semitones - 12.0 * avg_rate.log2()).clamp(-24.0, 24.0);
                            }
                        }
                        let processed = process_clip_audio_fx(raw_pcm, &fx);
                        items.push(AudioClipMixItem {
                            timeline_start_us: clip.timeline_start_us,
                            duration_us: clip.duration_us,
                            source_in_us: clip.source_in_us,
                            source_out_us: clip.source_out_us,
                            track_gain_linear: track_gain,
                            speed: clip.speed.clone(),
                            keyframes: clip.keyframes.clone(),
                            pcm: Arc::new(processed),
                        });
                    }
                }
            }
        }

        let dur_sec = ((end_us - start_us).max(0) as f64) / 1_000_000.0;
        let total_frames = (dur_sec * 48000.0).ceil() as usize;
        let mut out = vec![0.0f32; total_frames * 2];
        for f in 0..total_frames {
            let t_us = start_us + ((f as f64 / 48000.0) * 1_000_000.0) as i64;
            let (l, r) = sample_mix_items_at(&items, t_us);
            out[f * 2] = l;
            out[f * 2 + 1] = r;
        }
        out
    }
}

#[inline]
fn effective_clip_speed_rate(speed: &SpeedSpec) -> f32 {
    match speed.mode {
        crate::project::model::SpeedMode::Constant { rate } => rate,
        crate::project::model::SpeedMode::Curve { .. } => {
            let mut sum = 0.0_f32;
            for i in 0..9 {
                sum += evaluate_speed_rate(speed, i as f32 / 8.0);
            }
            sum / 9.0
        }
    }
}

#[inline]
fn sample_mix_items_at(items: &[AudioClipMixItem], t_us: i64) -> (f32, f32) {
    let mut mix_l = 0.0f32;
    let mut mix_r = 0.0f32;

    for item in items.iter() {
        if t_us >= item.timeline_start_us && t_us < item.timeline_start_us + item.duration_us {
            let rel_us = t_us - item.timeline_start_us;
            let ratio = rel_us as f32 / item.duration_us.max(1) as f32;
            let rate = evaluate_speed_rate(&item.speed, ratio) as f64;
            let src_us = if item.speed.reverse {
                (item.source_out_us - ((rel_us as f64) * rate) as i64).max(item.source_in_us)
            } else {
                item.source_in_us + ((rel_us as f64) * rate) as i64
            };
            let idx = ((src_us.max(0) as f64 / 1_000_000.0) * 48000.0).floor() as usize;
            let s_idx = idx * 2;
            if s_idx + 1 < item.pcm.len() {
                let kf_db = eval_float_keyframe(&item.keyframes, PropertyId::VolumeDb, rel_us, 0.0);
                let g = item.track_gain_linear * db_to_linear(kf_db);
                mix_l += item.pcm[s_idx] * g;
                mix_r += item.pcm[s_idx + 1] * g;
            }
        }
    }

    (mix_l.clamp(-1.0, 1.0), mix_r.clamp(-1.0, 1.0))
}
