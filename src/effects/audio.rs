use crate::project::model::{Clip, EffectInstance, PropertyValue, SpeedMode, SpeedPoint, SpeedSpec};
use rubato::{
    Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqPreset {
    #[default]
    Custom,
    Flat,
    Voice,
    Music,
    BassBoost,
    Telephone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceChangerPreset {
    #[default]
    None,
    Deep,
    Chipmunk,
    Robot,
    Radio,
    Megaphone,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct AudioEq3Band {
    pub low_gain_db: f32,
    pub mid_gain_db: f32,
    pub high_gain_db: f32,
}

impl Default for AudioEq3Band {
    fn default() -> Self {
        Self {
            low_gain_db: 0.0,
            mid_gain_db: 0.0,
            high_gain_db: 0.0,
        }
    }
}

impl AudioEq3Band {
    pub fn from_preset(p: EqPreset) -> Self {
        match p {
            EqPreset::Flat | EqPreset::Custom => Self::default(),
            EqPreset::Voice => Self { low_gain_db: -3.0, mid_gain_db: 4.5, high_gain_db: 2.5 },
            EqPreset::Music => Self { low_gain_db: 3.5, mid_gain_db: -1.5, high_gain_db: 3.5 },
            EqPreset::BassBoost => Self { low_gain_db: 9.0, mid_gain_db: 0.0, high_gain_db: -1.0 },
            EqPreset::Telephone => Self { low_gain_db: -18.0, mid_gain_db: 6.0, high_gain_db: -18.0 },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioFxSpec {
    pub volume_db: f32,
    pub mute: bool,
    pub pan: f32, // -1.0 (left) .. 1.0 (right)
    pub fade_in_sec: f32,
    pub fade_out_sec: f32,
    pub eq: AudioEq3Band,
    pub eq_preset: EqPreset,
    pub denoise_amount: f32, // 0.0 .. 1.0
    pub pitch_semitones: f32, // -12.0 .. 12.0
    pub pitch_preserve_on_speed: bool,
    pub reverb_mix: f32, // 0.0 .. 1.0
    pub voice_changer: VoiceChangerPreset,
}

impl Default for AudioFxSpec {
    fn default() -> Self {
        Self {
            volume_db: 0.0,
            mute: false,
            pan: 0.0,
            fade_in_sec: 0.0,
            fade_out_sec: 0.0,
            eq: AudioEq3Band::default(),
            eq_preset: EqPreset::Flat,
            denoise_amount: 0.0,
            pitch_semitones: 0.0,
            pitch_preserve_on_speed: true,
            reverb_mix: 0.0,
            voice_changer: VoiceChangerPreset::None,
        }
    }
}

pub fn parse_audio_fx_from_clip(clip: &Clip) -> AudioFxSpec {
    let mut spec = AudioFxSpec::default();
    if let Some(eff) = clip.effects.iter().find(|e| e.effect_id == "audio_fx") {
        let f = |k: &str, d: f32| match eff.params.get(k) {
            Some(PropertyValue::Float(v)) => *v,
            _ => d,
        };
        let i = |k: &str, d: i64| match eff.params.get(k) {
            Some(PropertyValue::Int(v)) => *v,
            _ => d,
        };
        spec.volume_db = f("volume_db", 0.0);
        spec.mute = matches!(eff.params.get("mute"), Some(PropertyValue::Bool(true)));
        spec.pan = f("pan", 0.0);
        spec.fade_in_sec = f("fade_in_sec", 0.0);
        spec.fade_out_sec = f("fade_out_sec", 0.0);
        spec.eq.low_gain_db = f("eq_low", 0.0);
        spec.eq.mid_gain_db = f("eq_mid", 0.0);
        spec.eq.high_gain_db = f("eq_high", 0.0);
        spec.denoise_amount = f("denoise", 0.0);
        spec.pitch_semitones = f("pitch", 0.0);
        spec.pitch_preserve_on_speed =
            !matches!(eff.params.get("pitch_preserve"), Some(PropertyValue::Bool(false)));
        spec.reverb_mix = f("reverb", 0.0);
        spec.voice_changer = match i("voice_changer", 0) {
            1 => VoiceChangerPreset::Deep,
            2 => VoiceChangerPreset::Chipmunk,
            3 => VoiceChangerPreset::Robot,
            4 => VoiceChangerPreset::Radio,
            5 => VoiceChangerPreset::Megaphone,
            _ => VoiceChangerPreset::None,
        };
    }
    spec
}

pub fn write_audio_fx_to_clip(clip: &mut Clip, spec: &AudioFxSpec) {
    let pos = if let Some(p) = clip.effects.iter().position(|e| e.effect_id == "audio_fx") {
        p
    } else {
        clip.effects.push(EffectInstance {
            effect_id: "audio_fx".to_string(),
            enabled: true,
            intensity: 1.0,
            params: HashMap::new(),
            keyframes: Vec::new(),
        });
        clip.effects.len() - 1
    };
    let eff = &mut clip.effects[pos];
    eff.params.insert("volume_db".into(), PropertyValue::Float(spec.volume_db));
    eff.params.insert("mute".into(), PropertyValue::Bool(spec.mute));
    eff.params.insert("pan".into(), PropertyValue::Float(spec.pan));
    eff.params.insert("fade_in_sec".into(), PropertyValue::Float(spec.fade_in_sec));
    eff.params.insert("fade_out_sec".into(), PropertyValue::Float(spec.fade_out_sec));
    eff.params.insert("eq_low".into(), PropertyValue::Float(spec.eq.low_gain_db));
    eff.params.insert("eq_mid".into(), PropertyValue::Float(spec.eq.mid_gain_db));
    eff.params.insert("eq_high".into(), PropertyValue::Float(spec.eq.high_gain_db));
    eff.params.insert("denoise".into(), PropertyValue::Float(spec.denoise_amount));
    eff.params.insert("pitch".into(), PropertyValue::Float(spec.pitch_semitones));
    eff.params.insert("pitch_preserve".into(), PropertyValue::Bool(spec.pitch_preserve_on_speed));
    eff.params.insert("reverb".into(), PropertyValue::Float(spec.reverb_mix));
    let vc = match spec.voice_changer {
        VoiceChangerPreset::None => 0,
        VoiceChangerPreset::Deep => 1,
        VoiceChangerPreset::Chipmunk => 2,
        VoiceChangerPreset::Robot => 3,
        VoiceChangerPreset::Radio => 4,
        VoiceChangerPreset::Megaphone => 5,
    };
    eff.params.insert("voice_changer".into(), PropertyValue::Int(vc));
}

pub fn db_to_linear(db: f32) -> f32 {
    if db <= -60.0 {
        0.0
    } else {
        10.0f32.powf(db / 20.0)
    }
}

pub fn linear_to_db(linear: f32) -> f32 {
    if linear <= 0.00001 {
        -100.0
    } else {
        20.0 * linear.log10()
    }
}

pub fn normalize_gain_db(pcm: &[f32]) -> f32 {
    let peak = pcm.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    if peak <= 1e-5 {
        return 0.0;
    }
    let target = db_to_linear(-1.0);
    linear_to_db(target / peak).clamp(-24.0, 24.0)
}

/// Resample interleaved 48kHz stereo PCM using `rubato` SincFixedIn by `ratio`
/// (ratio > 1.0 slows/stretches or raises output sample count; used for pitch shift / rate conversion).
pub fn resample_stereo_rubato(input_stereo: &[f32], ratio: f64) -> Vec<f32> {
    let frames = input_stereo.len() / 2;
    if frames < 64 || (ratio - 1.0).abs() < 0.002 {
        return input_stereo.to_vec();
    }
    let params = SincInterpolationParameters {
        sinc_len: 64,
        f_cutoff: 0.92,
        interpolation: SincInterpolationType::Linear,
        oversampling_factor: 64,
        window: WindowFunction::BlackmanHarris2,
    };
    let chunk_size = 1024usize;
    let Ok(mut resampler) = SincFixedIn::<f32>::new(ratio.clamp(0.1, 10.0), 2.0, params, chunk_size, 2) else {
        return input_stereo.to_vec();
    };

    let mut ch_l = Vec::with_capacity(frames);
    let mut ch_r = Vec::with_capacity(frames);
    for px in input_stereo.as_chunks::<2>().0 {
        ch_l.push(px[0]);
        ch_r.push(px[1]);
    }

    let mut out_l = Vec::new();
    let mut out_r = Vec::new();
    let mut pos = 0usize;
    while pos < frames {
        let end = (pos + chunk_size).min(frames);
        let mut blk_l = ch_l[pos..end].to_vec();
        let mut blk_r = ch_r[pos..end].to_vec();
        if blk_l.len() < chunk_size {
            blk_l.resize(chunk_size, 0.0);
            blk_r.resize(chunk_size, 0.0);
        }
        if let Ok(out) = resampler.process(&[blk_l, blk_r], None) {
            out_l.extend_from_slice(&out[0]);
            out_r.extend_from_slice(&out[1]);
        }
        pos += chunk_size;
    }

    let mut interleaved = Vec::with_capacity(out_l.len() * 2);
    for (l, r) in out_l.into_iter().zip(out_r) {
        interleaved.push(l);
        interleaved.push(r);
    }
    interleaved
}

/// Applies full AudioFxSpec chain on interleaved 48kHz stereo f32 PCM.
pub fn process_clip_audio_fx(pcm: &[f32], spec: &AudioFxSpec) -> Vec<f32> {
    if spec.mute || pcm.is_empty() {
        return vec![0.0f32; pcm.len()];
    }

    // 1. Optional pitch shift (via rubato resampling + simple WSOLA duration match)
    let mut semitones = spec.pitch_semitones;
    match spec.voice_changer {
        VoiceChangerPreset::Deep => semitones -= 5.0,
        VoiceChangerPreset::Chipmunk => semitones += 6.0,
        _ => {}
    }

    let mut buf = if semitones.abs() > 0.05 {
        let pitch_factor = 2.0f64.powf(semitones as f64 / 12.0);
        let resampled = resample_stereo_rubato(pcm, 1.0 / pitch_factor);
        // Stretch/map resampled frames back onto original frame count via overlap-add grains
        time_stretch_match_len(&resampled, pcm.len() / 2)
    } else {
        pcm.to_vec()
    };

    // 2. Denoise (smooth adaptive noise gate)
    if spec.denoise_amount > 0.01 {
        let thresh = 0.008 + spec.denoise_amount * 0.045;
        let mut env = 0.0f32;
        for px in buf.as_chunks_mut::<2>().0 {
            let amp = px[0].abs().max(px[1].abs());
            env = env * 0.992 + amp * 0.008;
            if env < thresh {
                let atten = (env / thresh).powf(1.5 + spec.denoise_amount * 2.0);
                px[0] *= atten;
                px[1] *= atten;
            }
        }
    }

    // 3. 3-Band EQ (2-pole crossover split: <250Hz low, 250-3500Hz mid, >3500Hz high)
    let mut eq = spec.eq;
    if spec.voice_changer == VoiceChangerPreset::Radio {
        eq = AudioEq3Band::from_preset(EqPreset::Telephone);
    } else if spec.voice_changer == VoiceChangerPreset::Megaphone {
        eq.low_gain_db -= 14.0;
        eq.mid_gain_db += 7.0;
        eq.high_gain_db -= 6.0;
    }

    if eq.low_gain_db.abs() > 0.1 || eq.mid_gain_db.abs() > 0.1 || eq.high_gain_db.abs() > 0.1 {
        let g_low = db_to_linear(eq.low_gain_db);
        let g_mid = db_to_linear(eq.mid_gain_db);
        let g_high = db_to_linear(eq.high_gain_db);
        let a_lp = 0.032f32; // ~250Hz @ 48kHz
        let a_hp = 0.36f32;  // ~3500Hz @ 48kHz
        let (mut lp_l, mut lp_r) = (0.0f32, 0.0f32);
        let (mut hp_l, mut hp_r) = (0.0f32, 0.0f32);

        for px in buf.as_chunks_mut::<2>().0 {
            lp_l += a_lp * (px[0] - lp_l);
            lp_r += a_lp * (px[1] - lp_r);
            hp_l += a_hp * (px[0] - hp_l);
            hp_r += a_hp * (px[1] - hp_r);
            let high_l = px[0] - hp_l;
            let high_r = px[1] - hp_r;
            let mid_l = px[0] - lp_l - high_l;
            let mid_r = px[1] - lp_r - high_r;
            px[0] = (lp_l * g_low + mid_l * g_mid + high_l * g_high).clamp(-1.0, 1.0);
            px[1] = (lp_r * g_low + mid_r * g_mid + high_r * g_high).clamp(-1.0, 1.0);
        }
    }

    // 4. Voice Changer Robot (35Hz ring mod) / Megaphone saturation
    if spec.voice_changer == VoiceChangerPreset::Robot {
        for (i, px) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let mod_s = (2.0 * std::f32::consts::PI * 55.0 * (i as f32 / 48000.0)).sin();
            px[0] *= mod_s;
            px[1] *= mod_s;
        }
    } else if spec.voice_changer == VoiceChangerPreset::Megaphone {
        for s in buf.iter_mut() {
            *s = (*s * 2.4).tanh() * 0.7;
        }
    }

    // 5. Schroeder-style multi-tap reverb
    if spec.reverb_mix > 0.01 {
        let mix = spec.reverb_mix.clamp(0.0, 1.0);
        let delays = [1557usize, 1617, 1491, 1422];
        let src = buf.clone();
        let frames = buf.len() / 2;
        for f in 0..frames {
            let mut wet_l = 0.0f32;
            let mut wet_r = 0.0f32;
            for (k, &d) in delays.iter().enumerate() {
                if f >= d {
                    let decay = 0.45 - (k as f32 * 0.05);
                    wet_l += src[(f - d) * 2] * decay;
                    wet_r += src[(f - d) * 2 + 1] * decay;
                }
            }
            buf[f * 2] = (buf[f * 2] * (1.0 - mix * 0.4) + wet_l * mix * 0.35).clamp(-1.0, 1.0);
            buf[f * 2 + 1] = (buf[f * 2 + 1] * (1.0 - mix * 0.4) + wet_r * mix * 0.35).clamp(-1.0, 1.0);
        }
    }

    // 6. Gain + Pan + Fades
    let fade_in_frames = (spec.fade_in_sec.max(0.0) * 48000.0) as usize;
    let fade_out_frames = (spec.fade_out_sec.max(0.0) * 48000.0) as usize;
    let total_frames = buf.len() / 2;
    let base_gain = db_to_linear(spec.volume_db);
    let pan_l = (1.0 - spec.pan.clamp(-1.0, 1.0)).min(1.0);
    let pan_r = (1.0 + spec.pan.clamp(-1.0, 1.0)).min(1.0);

    for (f, px) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let mut g = base_gain;
        if fade_in_frames > 0 && f < fade_in_frames {
            g *= f as f32 / fade_in_frames as f32;
        }
        if fade_out_frames > 0 && f >= total_frames.saturating_sub(fade_out_frames) {
            g *= (total_frames - f) as f32 / fade_out_frames as f32;
        }
        px[0] = (px[0] * g * pan_l).clamp(-1.0, 1.0);
        px[1] = (px[1] * g * pan_r).clamp(-1.0, 1.0);
    }

    buf
}

fn time_stretch_match_len(src_stereo: &[f32], target_frames: usize) -> Vec<f32> {
    let src_frames = src_stereo.len() / 2;
    if src_frames < 2 || target_frames == 0 {
        return vec![0.0; target_frames * 2];
    }
    let grain = 2048usize;
    let hop_out = grain / 2;
    let mut out = vec![0.0f32; target_frames * 2];
    let mut weight = vec![0.0f32; target_frames];

    let mut out_pos = 0usize;
    while out_pos < target_frames {
        let ratio = out_pos as f64 / target_frames as f64;
        let src_start = ((ratio * src_frames as f64) as usize).min(src_frames.saturating_sub(1));
        for k in 0..grain {
            let oi = out_pos + k;
            let si = src_start + k;
            if oi >= target_frames || si >= src_frames {
                break;
            }
            let w = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * k as f32 / grain as f32).cos());
            out[oi * 2] += src_stereo[si * 2] * w;
            out[oi * 2 + 1] += src_stereo[si * 2 + 1] * w;
            weight[oi] += w;
        }
        out_pos += hop_out;
    }

    for i in 0..target_frames {
        if weight[i] > 1e-4 {
            out[i * 2] /= weight[i];
            out[i * 2 + 1] /= weight[i];
        }
    }
    out
}

/// Energy-based onset beat detection over 48kHz stereo PCM. Returns beat timestamps in microseconds.
pub fn detect_beats_us(pcm_stereo_48k: &[f32], sensitivity: f32) -> Vec<i64> {
    let frames = pcm_stereo_48k.len() / 2;
    let hop = 960usize; // 20ms @ 48kHz
    if frames < hop * 4 {
        return Vec::new();
    }

    let mut energies = Vec::with_capacity(frames / hop);
    for chunk in pcm_stereo_48k.chunks_exact(hop * 2) {
        let mut e = 0.0f32;
        for px in chunk.as_chunks::<2>().0 {
            let m = 0.5 * (px[0] + px[1]);
            e += m * m;
        }
        energies.push((e / hop as f32).sqrt());
    }

    let mut beats = Vec::new();
    let win = 16usize;
    let min_gap_hops = 10usize; // >= 200ms between beats (<=300 BPM)
    let mut last_beat_hop = 0isize - min_gap_hops as isize;
    let thresh_mul = 2.0 - sensitivity.clamp(0.1, 0.95); // ~1.05 .. 1.9

    for i in 1..energies.len() {
        let lo = i.saturating_sub(win);
        let hi = (i + 2).min(energies.len());
        let avg = energies[lo..hi].iter().sum::<f32>() / (hi - lo).max(1) as f32;
        let flux = energies[i] - energies[i - 1];
        if flux > avg * 0.35 * thresh_mul && energies[i] > 0.04 && (i as isize - last_beat_hop) >= min_gap_hops as isize {
            let time_us = ((i * hop) as f64 / 48000.0 * 1_000_000.0) as i64;
            beats.push(time_us);
            last_beat_hop = i as isize;
        }
    }
    beats
}

/// Evaluates speed multiplier at normalized curve ratio `0.0..1.0`.
pub fn evaluate_speed_rate(spec: &SpeedSpec, ratio: f32) -> f32 {
    let r = ratio.clamp(0.0, 1.0);
    match &spec.mode {
        SpeedMode::Constant { rate } => rate.clamp(0.1, 10.0),
        SpeedMode::Curve { points } => {
            if points.is_empty() {
                return 1.0;
            }
            if points.len() == 1 || r <= points[0].time_ratio {
                return points[0].rate.clamp(0.1, 10.0);
            }
            if r >= points.last().unwrap().time_ratio {
                return points.last().unwrap().rate.clamp(0.1, 10.0);
            }
            for w in points.windows(2) {
                let p0 = &w[0];
                let p1 = &w[1];
                if r >= p0.time_ratio && r <= p1.time_ratio {
                    let span = (p1.time_ratio - p0.time_ratio).max(1e-4);
                    let u = ((r - p0.time_ratio) / span).clamp(0.0, 1.0);
                    // Smoothstep Hermite interpolation
                    let s = u * u * (3.0 - 2.0 * u);
                    return (p0.rate + (p1.rate - p0.rate) * s).clamp(0.1, 10.0);
                }
            }
            1.0
        }
    }
}

/// Maps clip-relative timeline time `rel_us` -> source media offset `source_us`,
/// supporting constant speed, smooth speed curves, freeze frames, and reverse!
pub fn map_clip_rel_to_source_us(clip: &Clip, rel_us: i64) -> i64 {
    let dur = clip.duration_us.max(1);
    let mut effective_rel = rel_us.clamp(0, dur);

    // Handle freeze frames inside the clip
    for ff in &clip.speed.freeze_frames {
        if effective_rel >= ff.timeline_pos_us {
            if effective_rel < ff.timeline_pos_us + ff.duration_us {
                effective_rel = ff.timeline_pos_us;
                break;
            } else {
                effective_rel -= ff.duration_us;
            }
        }
    }

    let source_delta_us = match &clip.speed.mode {
        SpeedMode::Constant { rate } => ((effective_rel as f64) * (*rate as f64)) as i64,
        SpeedMode::Curve { .. } => {
            let steps = 32i64;
            let dt = effective_rel as f64 / steps as f64;
            let mut acc = 0.0f64;
            for s in 0..steps {
                let mid_us = (s as f64 + 0.5) * dt;
                let ratio = (mid_us / dur as f64) as f32;
                acc += dt * evaluate_speed_rate(&clip.speed, ratio) as f64;
            }
            acc as i64
        }
    };

    if clip.speed.reverse {
        (clip.source_out_us - source_delta_us).max(clip.source_in_us)
    } else {
        clip.source_in_us + source_delta_us
    }
}

pub fn speed_curve_preset(name: &str) -> Vec<SpeedPoint> {
    match name {
        "Montage" => vec![
            SpeedPoint { time_ratio: 0.0, rate: 0.5 },
            SpeedPoint { time_ratio: 0.25, rate: 2.5 },
            SpeedPoint { time_ratio: 0.5, rate: 0.4 },
            SpeedPoint { time_ratio: 0.75, rate: 2.5 },
            SpeedPoint { time_ratio: 1.0, rate: 0.8 },
        ],
        "Hero Time" => vec![
            SpeedPoint { time_ratio: 0.0, rate: 1.5 },
            SpeedPoint { time_ratio: 0.3, rate: 0.25 },
            SpeedPoint { time_ratio: 0.7, rate: 0.25 },
            SpeedPoint { time_ratio: 1.0, rate: 1.5 },
        ],
        "Bullet" => vec![
            SpeedPoint { time_ratio: 0.0, rate: 0.4 },
            SpeedPoint { time_ratio: 0.2, rate: 4.0 },
            SpeedPoint { time_ratio: 0.8, rate: 0.4 },
            SpeedPoint { time_ratio: 1.0, rate: 1.0 },
        ],
        "Jump Cut" => vec![
            SpeedPoint { time_ratio: 0.0, rate: 3.0 },
            SpeedPoint { time_ratio: 0.5, rate: 0.5 },
            SpeedPoint { time_ratio: 1.0, rate: 3.0 },
        ],
        "Flash In" => vec![
            SpeedPoint { time_ratio: 0.0, rate: 4.0 },
            SpeedPoint { time_ratio: 0.35, rate: 1.0 },
            SpeedPoint { time_ratio: 1.0, rate: 1.0 },
        ],
        "Flash Out" => vec![
            SpeedPoint { time_ratio: 0.0, rate: 1.0 },
            SpeedPoint { time_ratio: 0.65, rate: 1.0 },
            SpeedPoint { time_ratio: 1.0, rate: 4.0 },
        ],
        _ => vec![
            SpeedPoint { time_ratio: 0.0, rate: 1.0 },
            SpeedPoint { time_ratio: 0.5, rate: 1.0 },
            SpeedPoint { time_ratio: 1.0, rate: 1.0 },
        ],
    }
}
