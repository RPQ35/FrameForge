use crate::effects::{
    apply_chroma_key, apply_mask_to_frame, apply_transition_inplace, apply_video_effect,
    map_clip_rel_to_source_us, ChromaKeySpec, MaskShapeKind, MaskSpec,
};
use crate::playback::frame_source::{FrameBuffer, FrameDecoderPool};
use crate::project::model::{
    Clip, EffectInstance, MediaAsset, MediaKind, Project, PropertyValue, TrackKind,
};
use crate::render::{
    apply_full_color_grade_to_frame, evaluate_clip_transform_and_opacity, filter_preset_grade,
    ColorGradeSpec, CompositeLayer, CompositeRequest, CompositedFrame, Compositor, CpuCompositor,
    CubeLut, GpuCompositor,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::collections::HashMap;
use std::path::Path;
use std::thread;

#[derive(Clone)]
pub struct RenderRequestMsg {
    pub project: Project,
    pub time_us: i64,
    pub target_w: u32,
    pub target_h: u32,
    pub prefer_proxy: bool,
    pub use_gpu: bool,
    pub before_after_split: Option<f32>,
}

pub struct RenderEngineThread {
    pub tx: Sender<RenderRequestMsg>,
    pub rx: Receiver<CompositedFrame>,
}

impl RenderEngineThread {
    pub fn spawn() -> Self {
        let (req_tx, req_rx) = unbounded::<RenderRequestMsg>();
        let (frame_tx, frame_rx) = unbounded::<CompositedFrame>();

        thread::Builder::new()
            .name("frameforge-render-worker".to_string())
            .spawn(move || {
                let mut pool = FrameDecoderPool::default();
                let mut gpu_comp = GpuCompositor::new();
                let mut cpu_comp = CpuCompositor::new();
                let mut lut_cache: HashMap<String, CubeLut> = HashMap::new();
                let mut font_cache = crate::text::FontCache::new();
                let mut sticker_cache = crate::stickers::StickerCache::new();

                while let Ok(mut req) = req_rx.recv() {
                    while let Ok(newer) = req_rx.try_recv() {
                        req = newer;
                    }

                    let comp: &mut dyn Compositor = if req.use_gpu {
                        &mut gpu_comp
                    } else {
                        &mut cpu_comp
                    };

                    if let Ok(mut after) = render_timeline_frame_with_caches(
                        &req.project,
                        req.time_us,
                        req.target_w,
                        req.target_h,
                        req.prefer_proxy,
                        true,
                        &mut pool,
                        comp,
                        &mut lut_cache,
                        &mut font_cache,
                        &mut sticker_cache,
                    ) {
                        if let Some(split_pos) = req.before_after_split {
                            if let Ok(before) = render_timeline_frame_with_caches(
                                &req.project,
                                req.time_us,
                                req.target_w,
                                req.target_h,
                                req.prefer_proxy,
                                false,
                                &mut pool,
                                comp,
                                &mut lut_cache,
                                &mut font_cache,
                                &mut sticker_cache,
                            ) {
                                let split_x = ((after.width as f32) * split_pos.clamp(0.0, 1.0)) as usize;
                                for y in 0..after.height as usize {
                                    let row_start = y * after.width as usize * 4;
                                    let split_byte = row_start + split_x * 4;
                                    after.rgba_data[row_start..split_byte]
                                        .copy_from_slice(&before.rgba_data[row_start..split_byte]);
                                }
                            }
                        }
                        let _ = frame_tx.send(after);
                    }
                }
            })
            .expect("Failed to spawn FrameForge render worker thread");

        Self {
            tx: req_tx,
            rx: frame_rx,
        }
    }
}

pub fn render_timeline_frame(
    project: &Project,
    time_us: i64,
    target_w: u32,
    target_h: u32,
    prefer_proxy: bool,
    pool: &mut FrameDecoderPool,
    compositor: &mut dyn Compositor,
) -> Result<CompositedFrame, String> {
    let mut lut_cache = HashMap::new();
    render_timeline_frame_with_luts(
        project,
        time_us,
        target_w,
        target_h,
        prefer_proxy,
        true,
        pool,
        compositor,
        &mut lut_cache,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_timeline_frame_with_luts(
    project: &Project,
    time_us: i64,
    target_w: u32,
    target_h: u32,
    prefer_proxy: bool,
    apply_fx: bool,
    pool: &mut FrameDecoderPool,
    compositor: &mut dyn Compositor,
    lut_cache: &mut HashMap<String, CubeLut>,
) -> Result<CompositedFrame, String> {
    let mut font_cache = crate::text::FontCache::new();
    let mut sticker_cache = crate::stickers::StickerCache::new();
    render_timeline_frame_with_caches(
        project,
        time_us,
        target_w,
        target_h,
        prefer_proxy,
        apply_fx,
        pool,
        compositor,
        lut_cache,
        &mut font_cache,
        &mut sticker_cache,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_timeline_frame_with_caches(
    project: &Project,
    time_us: i64,
    target_w: u32,
    target_h: u32,
    prefer_proxy: bool,
    apply_fx: bool,
    pool: &mut FrameDecoderPool,
    compositor: &mut dyn Compositor,
    lut_cache: &mut HashMap<String, CubeLut>,
    font_cache: &mut crate::text::FontCache,
    sticker_cache: &mut crate::stickers::StickerCache,
) -> Result<CompositedFrame, String> {
    let media_map: HashMap<&str, &MediaAsset> =
        project.media.iter().map(|m| (m.id.as_str(), m)).collect();

    let any_visual_solo = project.tracks.iter().any(|t| {
        t.solo
            && matches!(
                t.kind,
                TrackKind::Video | TrackKind::Sticker | TrackKind::Text
            )
    });

    // Build tracks bottom-to-top; when encountering an Adjustment track with active clip,
    // composite the underlying stack so far and apply adjustment effects!
    let mut layers = Vec::new();
    let mut current_canvas: Option<CompositedFrame> = None;

    for track in project.tracks.iter().rev() {
        if track.hidden || (any_visual_solo && !track.solo) {
            continue;
        }
        if track.kind == TrackKind::Adjustment {
            if !apply_fx {
                continue;
            }
            for adj_clip in &track.clips {
                if time_us >= adj_clip.timeline_start_us
                    && time_us < adj_clip.timeline_start_us + adj_clip.duration_us
                {
                    let mut canvas = compositor.composite(&CompositeRequest {
                        width: target_w,
                        height: target_h,
                        time_us,
                        background_color: if current_canvas.is_none() {
                            project.settings.background_color
                        } else {
                            [0.0, 0.0, 0.0, 0.0]
                        },
                        layers: std::mem::take(&mut layers),
                    })?;
                    if let Some(prev) = current_canvas.take() {
                        // prev was already composited underneath; pass as single full-screen layer if needed
                        let merged_req = CompositeRequest {
                            width: target_w,
                            height: target_h,
                            time_us,
                            background_color: project.settings.background_color,
                            layers: vec![
                                CompositeLayer {
                                    frame: FrameBuffer {
                                        width: prev.width,
                                        height: prev.height,
                                        data: prev.rgba_data,
                                    },
                                    transform: Default::default(),
                                    opacity: 1.0,
                                    blend_mode: crate::project::model::BlendMode::Normal,
                                    chroma_key: Default::default(),
                                },
                                CompositeLayer {
                                    frame: FrameBuffer {
                                        width: canvas.width,
                                        height: canvas.height,
                                        data: canvas.rgba_data,
                                    },
                                    transform: Default::default(),
                                    opacity: 1.0,
                                    blend_mode: crate::project::model::BlendMode::Normal,
                                    chroma_key: Default::default(),
                                },
                            ],
                        };
                        canvas = compositor.composite(&merged_req)?;
                    }
                    let rel_sec = (time_us - adj_clip.timeline_start_us) as f32 / 1_000_000.0;
                    apply_clip_pipeline(
                        &mut canvas.rgba_data,
                        canvas.width,
                        canvas.height,
                        adj_clip,
                        rel_sec,
                        lut_cache,
                    );
                    layers.push(CompositeLayer {
                        frame: FrameBuffer {
                            width: canvas.width,
                            height: canvas.height,
                            data: canvas.rgba_data,
                        },
                        transform: Default::default(),
                        opacity: 1.0,
                        blend_mode: crate::project::model::BlendMode::Normal,
                        chroma_key: Default::default(),
                    });
                }
            }
            continue;
        }

        if !matches!(
            track.kind,
            TrackKind::Video | TrackKind::Sticker | TrackKind::Text
        ) {
            continue;
        }

        for (ci, clip) in track.clips.iter().enumerate() {
            if time_us >= clip.timeline_start_us
                && time_us < clip.timeline_start_us + clip.duration_us
            {
                if let Some(mut layer) = decode_clip_layer(
                    clip,
                    time_us,
                    target_w,
                    target_h,
                    prefer_proxy,
                    apply_fx,
                    &media_map,
                    pool,
                    lut_cache,
                    font_cache,
                    sticker_cache,
                ) {
                    // Apply transition_in if active at start of clip
                    if apply_fx {
                        if let Some(ref tr) = clip.transition_in {
                            let rel_us = time_us - clip.timeline_start_us;
                            if tr.duration_us > 0 && rel_us < tr.duration_us {
                                let t_norm = (rel_us as f32 / tr.duration_us as f32).clamp(0.0, 1.0);
                                let mut from_buf = vec![0u8; (layer.frame.width * layer.frame.height * 4) as usize];
                                // Check previous clip on same track if touching/overlapping
                                if ci > 0 {
                                    let prev_clip = &track.clips[ci - 1];
                                    let prev_end = prev_clip.timeline_start_us + prev_clip.duration_us;
                                    if (clip.timeline_start_us - prev_end).abs() < 200_000 {
                                        if let Some(prev_layer) = decode_clip_layer(
                                            prev_clip,
                                            prev_end - 16_000,
                                            target_w,
                                            target_h,
                                            prefer_proxy,
                                            true,
                                            &media_map,
                                            pool,
                                            lut_cache,
                                            font_cache,
                                            sticker_cache,
                                        ) {
                                            if prev_layer.frame.data.len() == from_buf.len() {
                                                from_buf = prev_layer.frame.data;
                                            }
                                        }
                                    }
                                }
                                if layer.chroma_key.enabled {
                                    apply_chroma_key(&mut layer.frame.data, &layer.chroma_key);
                                    layer.chroma_key.enabled = false;
                                }
                                apply_transition_inplace(
                                    &from_buf,
                                    &mut layer.frame.data,
                                    layer.frame.width,
                                    layer.frame.height,
                                    &tr.transition_id,
                                    t_norm,
                                );
                            }
                        }
                    }
                    layers.push(layer);
                }
            }
        }
    }

    if let Some(cap_layer) = crate::text::render_active_caption_layer(
        &project.captions,
        time_us,
        target_w,
        target_h,
        font_cache,
    ) {
        layers.push(cap_layer);
    }

    compositor.composite(&CompositeRequest {
        width: target_w,
        height: target_h,
        time_us,
        background_color: project.settings.background_color,
        layers,
    })
}

#[allow(clippy::too_many_arguments, clippy::question_mark)]
fn decode_clip_layer(
    clip: &Clip,
    time_us: i64,
    target_w: u32,
    target_h: u32,
    prefer_proxy: bool,
    apply_fx: bool,
    media_map: &HashMap<&str, &MediaAsset>,
    pool: &mut FrameDecoderPool,
    lut_cache: &mut HashMap<String, CubeLut>,
    font_cache: &mut crate::text::FontCache,
    sticker_cache: &mut crate::stickers::StickerCache,
) -> Option<CompositeLayer> {
    let rel_us = (time_us - clip.timeline_start_us).max(0);
    let mut fb = if let Some(ref aid) = clip.asset_id {
        let asset = media_map.get(aid.as_str())?;
        if asset.kind == MediaKind::Audio {
            return None;
        }
        let src_us = map_clip_rel_to_source_us(clip, rel_us).max(0);

        pool.decode_asset_frame(asset, src_us, target_w, target_h, prefer_proxy)
            .ok()?
    } else if let Some(ref text_spec) = clip.text {
        crate::text::render_text_spec_to_rgba(
            text_spec,
            target_w,
            target_h,
            rel_us,
            clip.duration_us,
            font_cache,
        )
    } else if let Some(ref sticker_spec) = clip.sticker {
        let target_sz = (target_h / 2).clamp(128, 1024);
        sticker_cache.render_sticker_frame(sticker_spec, target_sz, rel_us, font_cache)
    } else {
        return None;
    };

    let mut chroma_key = ChromaKeySpec::default();
    if apply_fx {
        apply_clip_pipeline_inner(
            &mut fb.data,
            fb.width,
            fb.height,
            clip,
            rel_us as f32 / 1_000_000.0,
            lut_cache,
            true,
        );
        if let Some(ck_eff) = clip
            .effects
            .iter()
            .rev()
            .find(|e| e.effect_id == "chroma_key" && e.enabled && e.intensity > 0.001)
        {
            chroma_key = parse_chroma_key_from_effect(ck_eff);
        }
    }

    let (transform, opacity) = evaluate_clip_transform_and_opacity(clip, rel_us);

    Some(CompositeLayer {
        frame: fb,
        transform,
        opacity,
        blend_mode: clip.blend_mode,
        chroma_key,
    })
}

pub fn apply_clip_pipeline(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    clip: &Clip,
    rel_sec: f32,
    lut_cache: &mut HashMap<String, CubeLut>,
) {
    apply_clip_pipeline_inner(rgba, w, h, clip, rel_sec, lut_cache, false);
}

fn apply_clip_pipeline_inner(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    clip: &Clip,
    rel_sec: f32,
    lut_cache: &mut HashMap<String, CubeLut>,
    skip_chroma_key: bool,
) {
    for eff in &clip.effects {
        if !eff.enabled || eff.intensity <= 0.001 {
            continue;
        }
        if skip_chroma_key && eff.effect_id == "chroma_key" {
            continue;
        }
        if let Some(filter_name) = eff.effect_id.strip_prefix("filter:") {
            let mut grade = filter_preset_grade(filter_name);
            let k = eff.intensity;
            grade.exposure *= k;
            grade.brightness *= k;
            grade.contrast *= k;
            grade.saturation *= k;
            grade.temperature *= k;
            grade.tint *= k;
            grade.fade *= k;
            grade.vignette_amount *= k;
            apply_full_color_grade_to_frame(rgba, w, h, &grade, None);
        } else if eff.effect_id.starts_with("lut:") {
            if let Some(PropertyValue::String(path_str)) = eff.params.get("lut_path") {
                if !lut_cache.contains_key(path_str) {
                    if let Ok(lut) = CubeLut::load_from_file(Path::new(path_str)) {
                        lut_cache.insert(path_str.clone(), lut);
                    }
                }
                if let Some(lut) = lut_cache.get(path_str) {
                    let g = ColorGradeSpec {
                        lut_intensity: eff.intensity,
                        ..Default::default()
                    };
                    apply_full_color_grade_to_frame(rgba, w, h, &g, Some(lut));
                }
            }
        } else if eff.effect_id == "color_grade" {
            let grade = parse_color_grade_from_effect(eff);
            let lut = grade.lut_path.as_ref().and_then(|p| {
                if !lut_cache.contains_key(p) {
                    if let Ok(l) = CubeLut::load_from_file(Path::new(p)) {
                        lut_cache.insert(p.clone(), l);
                    }
                }
                lut_cache.get(p)
            });
            apply_full_color_grade_to_frame(rgba, w, h, &grade, lut);
        } else if eff.effect_id == "chroma_key" {
            let spec = parse_chroma_key_from_effect(eff);
            apply_chroma_key(rgba, &spec);
        } else if eff.effect_id == "mask" {
            let spec = parse_mask_from_effect(eff);
            apply_mask_to_frame(rgba, w, h, &spec);
        } else if eff.effect_id == "ai_cutout" {
            let gf = |k: &str, d: f32| match eff.params.get(k) {
                Some(PropertyValue::Float(v)) => *v,
                _ => d,
            };
            let gb = |k: &str, d: bool| match eff.params.get(k) {
                Some(PropertyValue::Bool(v)) => *v,
                _ => d,
            };
            let threshold = gf("threshold", 0.42);
            let feather = gf("feather", 3.0);
            let decontam = gf("decontaminate", 0.45);
            let matte_view = gb("matte_view", false);
            let loaded_brush = match eff.params.get("brush_mask_path") {
                Some(PropertyValue::String(p)) if !p.is_empty() => {
                    crate::ai::MattingEngine::load_brush_mask(Path::new(p))
                }
                _ => None,
            };
            let bw = match eff.params.get("brush_w") {
                Some(PropertyValue::Int(v)) => *v as u32,
                _ => 128,
            };
            let bh = match eff.params.get("brush_h") {
                Some(PropertyValue::Int(v)) => *v as u32,
                _ => 128,
            };
            let brush_ref = loaded_brush.as_deref().map(|b| (b, bw, bh));
            crate::ai::MattingEngine::cutout_rgba_inplace(
                rgba,
                w,
                h,
                threshold,
                feather,
                decontam,
                matte_view,
                brush_ref,
            );
        } else {
            apply_video_effect(rgba, w, h, eff, rel_sec);
        }
    }
}

pub fn parse_color_grade_from_effect(eff: &EffectInstance) -> ColorGradeSpec {
    let f = |k: &str, d: f32| match eff.params.get(k) {
        Some(PropertyValue::Float(v)) => *v,
        _ => d,
    };
    let mut g = ColorGradeSpec {
        exposure: f("exposure", 0.0),
        brightness: f("brightness", 0.0),
        contrast: f("contrast", 0.0),
        saturation: f("saturation", 0.0),
        vibrance: f("vibrance", 0.0),
        temperature: f("temperature", 0.0),
        tint: f("tint", 0.0),
        highlights: f("highlights", 0.0),
        shadows: f("shadows", 0.0),
        whites: f("whites", 0.0),
        blacks: f("blacks", 0.0),
        sharpen: f("sharpen", 0.0),
        clarity: f("clarity", 0.0),
        grain: f("grain", 0.0),
        fade: f("fade", 0.0),
        vignette_amount: f("vignette_amount", 0.0),
        vignette_size: f("vignette_size", 0.7),
        vignette_softness: f("vignette_softness", 0.5),
        vignette_roundness: f("vignette_roundness", 0.8),
        lut_path: match eff.params.get("lut_path") {
            Some(PropertyValue::String(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        },
        lut_intensity: f("lut_intensity", 1.0),
        ..Default::default()
    };
    for (i, band) in g.hsl_bands.iter_mut().enumerate() {
        band.hue_shift = f(&format!("hsl_{}_h", i), 0.0);
        band.sat_shift = f(&format!("hsl_{}_s", i), 0.0);
        band.lum_shift = f(&format!("hsl_{}_l", i), 0.0);
    }
    g
}

pub fn write_color_grade_to_effect(eff: &mut EffectInstance, g: &ColorGradeSpec) {
    let mut set = |k: &str, v: f32| {
        eff.params.insert(k.to_string(), PropertyValue::Float(v));
    };
    set("exposure", g.exposure);
    set("brightness", g.brightness);
    set("contrast", g.contrast);
    set("saturation", g.saturation);
    set("vibrance", g.vibrance);
    set("temperature", g.temperature);
    set("tint", g.tint);
    set("highlights", g.highlights);
    set("shadows", g.shadows);
    set("whites", g.whites);
    set("blacks", g.blacks);
    set("sharpen", g.sharpen);
    set("clarity", g.clarity);
    set("grain", g.grain);
    set("fade", g.fade);
    set("vignette_amount", g.vignette_amount);
    set("vignette_size", g.vignette_size);
    set("vignette_softness", g.vignette_softness);
    set("vignette_roundness", g.vignette_roundness);
    set("lut_intensity", g.lut_intensity);
    for (i, band) in g.hsl_bands.iter().enumerate() {
        set(&format!("hsl_{}_h", i), band.hue_shift);
        set(&format!("hsl_{}_s", i), band.sat_shift);
        set(&format!("hsl_{}_l", i), band.lum_shift);
    }
    if let Some(ref p) = g.lut_path {
        eff.params.insert("lut_path".to_string(), PropertyValue::String(p.clone()));
    } else {
        eff.params.remove("lut_path");
    }
}

pub fn parse_chroma_key_from_effect(eff: &EffectInstance) -> ChromaKeySpec {
    let f = |k: &str, d: f32| match eff.params.get(k) {
        Some(PropertyValue::Float(v)) => *v,
        _ => d,
    };
    ChromaKeySpec {
        enabled: eff.enabled,
        key_color: [f("key_r", 0.0), f("key_g", 1.0), f("key_b", 0.0)],
        tolerance: f("tolerance", 0.32),
        softness: f("softness", 0.12),
        spill_suppression: f("spill", 0.5),
        matte_view: match eff.params.get("matte_view") {
            Some(PropertyValue::Bool(b)) => *b,
            _ => false,
        },
    }
}

pub fn parse_mask_from_effect(eff: &EffectInstance) -> MaskSpec {
    let f = |k: &str, d: f32| match eff.params.get(k) {
        Some(PropertyValue::Float(v)) => *v,
        _ => d,
    };
    let shape_i = match eff.params.get("shape") {
        Some(PropertyValue::Int(i)) => *i,
        _ => 0,
    };
    let shape = match shape_i {
        1 => MaskShapeKind::Ellipse,
        2 => MaskShapeKind::LinearGradient,
        3 => MaskShapeKind::RadialGradient,
        _ => MaskShapeKind::Rectangle,
    };
    MaskSpec {
        enabled: eff.enabled,
        shape,
        pos_x: f("pos_x", 0.0),
        pos_y: f("pos_y", 0.0),
        scale_x: f("scale_x", 0.5),
        scale_y: f("scale_y", 0.5),
        rotation_deg: f("rotation", 0.0),
        feather: f("feather", 0.08),
        invert: matches!(eff.params.get("invert"), Some(PropertyValue::Bool(true))),
    }
}
