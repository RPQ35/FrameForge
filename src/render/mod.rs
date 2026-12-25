pub mod color;
pub mod gpu;
pub mod keyframe;

pub use color::*;
pub use gpu::GpuCompositor;
pub use keyframe::*;

use crate::playback::frame_source::FrameBuffer;
use crate::project::model::{BlendMode, Transform};

pub struct CompositeLayer {
    pub frame: FrameBuffer,
    pub transform: Transform,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub chroma_key: crate::effects::ChromaKeySpec,
}

pub struct CompositeRequest {
    pub width: u32,
    pub height: u32,
    pub time_us: i64,
    pub background_color: [f32; 4],
    pub layers: Vec<CompositeLayer>,
}

pub struct CompositedFrame {
    pub width: u32,
    pub height: u32,
    pub time_us: i64,
    pub rgba_data: Vec<u8>,
}

pub trait Compositor: Send + Sync {
    fn composite(&mut self, request: &CompositeRequest) -> Result<CompositedFrame, String>;
    fn name(&self) -> &'static str;
}

pub struct CpuCompositor;

impl Default for CpuCompositor {
    fn default() -> Self {
        Self::new()
    }
}

impl CpuCompositor {
    pub fn new() -> Self {
        Self
    }
}

impl Compositor for CpuCompositor {
    fn composite(&mut self, request: &CompositeRequest) -> Result<CompositedFrame, String> {
        let out_w = request.width.max(2);
        let out_h = request.height.max(2);
        let len = (out_w * out_h * 4) as usize;
        let bg_r = (request.background_color[0].clamp(0.0, 1.0) * 255.0) as u8;
        let bg_g = (request.background_color[1].clamp(0.0, 1.0) * 255.0) as u8;
        let bg_b = (request.background_color[2].clamp(0.0, 1.0) * 255.0) as u8;
        let bg_a = (request.background_color[3].clamp(0.0, 1.0) * 255.0) as u8;

        let mut rgba = vec![0u8; len];
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = bg_r;
            px[1] = bg_g;
            px[2] = bg_b;
            px[3] = bg_a;
        }

        for layer in &request.layers {
            let opacity = layer.opacity.clamp(0.0, 1.0);
            if opacity <= 0.001 || layer.frame.width == 0 || layer.frame.height == 0 {
                continue;
            }
            blit_layer_cpu(&mut rgba, out_w, out_h, layer, opacity);
        }

        Ok(CompositedFrame {
            width: out_w,
            height: out_h,
            time_us: request.time_us,
            rgba_data: rgba,
        })
    }

    fn name(&self) -> &'static str {
        "CpuCompositor (SIMD Safe Fallback)"
    }
}

fn blit_layer_cpu(dst: &mut [u8], dst_w: u32, dst_h: u32, layer: &CompositeLayer, opacity: f32) {
    let src_w = layer.frame.width as f32;
    let src_h = layer.frame.height as f32;
    let dw = dst_w as f32;
    let dh = dst_h as f32;

    // Fit layer inside output canvas preserving aspect ratio, then apply Transform
    let fit_scale = (dw / src_w).min(dh / src_h);
    let sx = layer.transform.scale_x * fit_scale;
    let sy = layer.transform.scale_y * fit_scale;
    if sx.abs() < 1e-4 || sy.abs() < 1e-4 {
        return;
    }

    let rad = -layer.transform.rotation_deg.to_radians();
    let cos_r = rad.cos();
    let sin_r = rad.sin();

    // Percentage offsets (-100..100 mapped to canvas dimensions)
    let cx = dw * 0.5 + (layer.transform.x * 0.01) * dw;
    let cy = dh * 0.5 + (layer.transform.y * 0.01) * dh;
    let anchor_px_x = layer.transform.anchor_x * src_w;
    let anchor_px_y = layer.transform.anchor_y * src_h;

    let src = &layer.frame.data;
    let sw_i = layer.frame.width as i32;
    let sh_i = layer.frame.height as i32;

    for dy in 0..dst_h {
        let rel_y = dy as f32 - cy;
        for dx in 0..dst_w {
            let rel_x = dx as f32 - cx;
            // Inverse rotate & scale to source coordinates
            let rx = rel_x * cos_r - rel_y * sin_r;
            let ry = rel_x * sin_r + rel_y * cos_r;
            let mut u = (rx / sx) + anchor_px_x;
            let mut v = (ry / sy) + anchor_px_y;

            if layer.transform.flip_h {
                u = src_w - 1.0 - u;
            }
            if layer.transform.flip_v {
                v = src_h - 1.0 - v;
            }

            let ix = u.floor() as i32;
            let iy = v.floor() as i32;
            if ix < 0 || ix >= sw_i || iy < 0 || iy >= sh_i {
                continue;
            }

            let s_idx = ((iy as usize) * (layer.frame.width as usize) + (ix as usize)) * 4;
            let [sr, sg, sb, src_alpha] = crate::effects::apply_chroma_key_pixel(
                src[s_idx] as f32 / 255.0,
                src[s_idx + 1] as f32 / 255.0,
                src[s_idx + 2] as f32 / 255.0,
                src[s_idx + 3] as f32 / 255.0,
                &layer.chroma_key,
            );
            let sa = src_alpha * opacity;
            if sa <= 0.001 {
                continue;
            }

            let d_idx = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 4;

            let dr = dst[d_idx] as f32 / 255.0;
            let dg = dst[d_idx + 1] as f32 / 255.0;
            let db = dst[d_idx + 2] as f32 / 255.0;

            let (br, bg, bb) = blend_rgb(layer.blend_mode, dr, dg, db, sr, sg, sb);
            let out_r = dr * (1.0 - sa) + br * sa;
            let out_g = dg * (1.0 - sa) + bg * sa;
            let out_b = db * (1.0 - sa) + bb * sa;

            dst[d_idx] = (out_r.clamp(0.0, 1.0) * 255.0) as u8;
            dst[d_idx + 1] = (out_g.clamp(0.0, 1.0) * 255.0) as u8;
            dst[d_idx + 2] = (out_b.clamp(0.0, 1.0) * 255.0) as u8;
            dst[d_idx + 3] = 255;
        }
    }
}

#[inline]
fn blend_rgb(
    mode: BlendMode,
    dr: f32,
    dg: f32,
    db: f32,
    sr: f32,
    sg: f32,
    sb: f32,
) -> (f32, f32, f32) {
    match mode {
        BlendMode::Normal => (sr, sg, sb),
        BlendMode::Multiply => (dr * sr, dg * sg, db * sb),
        BlendMode::Screen => (
            1.0 - (1.0 - dr) * (1.0 - sr),
            1.0 - (1.0 - dg) * (1.0 - sg),
            1.0 - (1.0 - db) * (1.0 - sb),
        ),
        BlendMode::Overlay => (
            if dr < 0.5 { 2.0 * dr * sr } else { 1.0 - 2.0 * (1.0 - dr) * (1.0 - sr) },
            if dg < 0.5 { 2.0 * dg * sg } else { 1.0 - 2.0 * (1.0 - dg) * (1.0 - sg) },
            if db < 0.5 { 2.0 * db * sb } else { 1.0 - 2.0 * (1.0 - db) * (1.0 - sb) },
        ),
        BlendMode::SoftLight => (
            (1.0 - 2.0 * sr) * dr * dr + 2.0 * sr * dr,
            (1.0 - 2.0 * sg) * dg * dg + 2.0 * sg * dg,
            (1.0 - 2.0 * sb) * db * db + 2.0 * sb * db,
        ),
        BlendMode::HardLight => (
            if sr < 0.5 { 2.0 * dr * sr } else { 1.0 - 2.0 * (1.0 - dr) * (1.0 - sr) },
            if sg < 0.5 { 2.0 * dg * sg } else { 1.0 - 2.0 * (1.0 - dg) * (1.0 - sg) },
            if sb < 0.5 { 2.0 * db * sb } else { 1.0 - 2.0 * (1.0 - db) * (1.0 - sb) },
        ),
        BlendMode::Lighten => (dr.max(sr), dg.max(sg), db.max(sb)),
        BlendMode::Darken => (dr.min(sr), dg.min(sg), db.min(sb)),
        BlendMode::Add => ((dr + sr).min(1.0), (dg + sg).min(1.0), (db + sb).min(1.0)),
        BlendMode::Difference => ((dr - sr).abs(), (dg - sg).abs(), (db - sb).abs()),
    }
}

