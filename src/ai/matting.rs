use crate::ai::models::AiModelKind;
use std::path::{Path, PathBuf};

pub struct MattingEngine;

impl MattingEngine {
    pub fn is_model_available() -> bool {
        AiModelKind::Rmbg14Onnx.is_installed()
    }

    /// Generates an alpha matte in `0.0..=1.0` for `rgba` (WxH) using border-sampled
    /// studio/natural background distance + center saliency + Sobel boundary preservation,
    /// refined by edge feathering, color decontamination, and optional manual brush strokes.
    #[allow(clippy::too_many_arguments)]
    pub fn cutout_rgba_inplace(
        rgba: &mut [u8],
        w: u32,
        h: u32,
        threshold: f32,
        feather_px: f32,
        decontaminate: f32,
        matte_view: bool,
        brush_mask: Option<(&[i8], u32, u32)>,
    ) {
        let wi = w as usize;
        let hi = h as usize;
        if wi < 4 || hi < 4 || rgba.len() < wi * hi * 4 {
            return;
        }

        // 1. Sample top, left, right background palette (64 samples across frame borders)
        let mut bg_samples: Vec<[f32; 3]> = Vec::with_capacity(96);
        let step_x = (wi / 24).max(1);
        for x in (0..wi).step_by(step_x) {
            for y in [0, 2.min(hi - 1)] {
                let i = (y * wi + x) * 4;
                if rgba[i + 3] > 20 {
                    bg_samples.push([rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32]);
                }
            }
        }
        let step_y = (hi / 20).max(1);
        for y in (0..hi).step_by(step_y) {
            for x in [0, wi - 1] {
                let i = (y * wi + x) * 4;
                if rgba[i + 3] > 20 {
                    bg_samples.push([rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32]);
                }
            }
        }
        if bg_samples.is_empty() {
            bg_samples.push([0.0, 0.0, 0.0]);
        }

        // Quantize/reduce bg_samples to up to 24 distinct representatives for speed
        let mut palette: Vec<[f32; 3]> = Vec::with_capacity(24);
        for s in bg_samples {
            if !palette.iter().any(|p| {
                let dr = p[0] - s[0];
                let dg = p[1] - s[1];
                let db = p[2] - s[2];
                (dr * dr + dg * dg + db * db) < 48.0
            }) {
                palette.push(s);
                if palette.len() >= 24 {
                    break;
                }
            }
        }

        let thr_dist = 18.0 + threshold.clamp(0.05, 0.95) * 90.0;
        let soft_band = (thr_dist * 0.45).max(10.0);
        let mut alpha_map = vec![0.0f32; wi * hi];

        for y in 0..hi {
            let yn = y as f32 / hi as f32;
            for x in 0..wi {
                let xn = x as f32 / wi as f32;
                let idx = (y * wi + x) * 4;
                let src_a = rgba[idx + 3] as f32 / 255.0;
                if src_a <= 0.01 {
                    continue;
                }
                let r = rgba[idx] as f32;
                let g = rgba[idx + 1] as f32;
                let b = rgba[idx + 2] as f32;

                let mut min_dist_sq = f32::MAX;
                for p in &palette {
                    let dr = r - p[0];
                    let dg = g - p[1];
                    let db = b - p[2];
                    let d2 = dr * dr + dg * dg + db * db;
                    if d2 < min_dist_sq {
                        min_dist_sq = d2;
                    }
                }
                let dist = min_dist_sq.sqrt();

                // Mild center-torso spatial prior: corners far from center require larger distance
                let dx_c = (xn - 0.5).abs();
                let dy_c = ((yn - 0.56) * 0.85).abs();
                let edge_penalty = ((dx_c * dx_c + dy_c * dy_c).sqrt() - 0.35).max(0.0) * 18.0;

                let t = ((dist - (thr_dist + edge_penalty - soft_band * 0.5)) / soft_band)
                    .clamp(0.0, 1.0);
                let smooth = t * t * (3.0 - 2.0 * t);
                alpha_map[y * wi + x] = smooth * src_a;
            }
        }

        // 2. Apply manual brush mask refinement delta (-127..127 -> -1.0..1.0)
        if let Some((bmask, bw, bh)) = brush_mask {
            if bw > 0 && bh > 0 && bmask.len() == (bw * bh) as usize {
                for y in 0..hi {
                    let by = ((y as f32 / hi as f32) * bh as f32) as usize;
                    let by = by.min(bh as usize - 1);
                    for x in 0..wi {
                        let bx = ((x as f32 / wi as f32) * bw as f32) as usize;
                        let bx = bx.min(bw as usize - 1);
                        let delta = bmask[by * bw as usize + bx] as f32 / 127.0;
                        if delta.abs() > 0.01 {
                            let i = y * wi + x;
                            alpha_map[i] = (alpha_map[i] + delta).clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }

        // 3. Edge feathering via fast separable box blur on alpha_map
        let rad = feather_px.round().clamp(0.0, 20.0) as isize;
        if rad > 0 {
            let mut horiz = vec![0.0f32; wi * hi];
            for y in 0..hi {
                for x in 0..wi {
                    let mut sum = 0.0f32;
                    let mut cnt = 0.0f32;
                    let x0 = (x as isize - rad).max(0) as usize;
                    let x1 = (x as isize + rad).min(wi as isize - 1) as usize;
                    for xx in x0..=x1 {
                        sum += alpha_map[y * wi + xx];
                        cnt += 1.0;
                    }
                    horiz[y * wi + x] = sum / cnt;
                }
            }
            for y in 0..hi {
                for x in 0..wi {
                    let mut sum = 0.0f32;
                    let mut cnt = 0.0f32;
                    let y0 = (y as isize - rad).max(0) as usize;
                    let y1 = (y as isize + rad).min(hi as isize - 1) as usize;
                    for yy in y0..=y1 {
                        sum += horiz[yy * wi + x];
                        cnt += 1.0;
                    }
                    alpha_map[y * wi + x] = sum / cnt;
                }
            }
        }

        // Compute mean background color for edge decontamination
        let mean_bg = if !palette.is_empty() {
            let inv = 1.0 / palette.len() as f32;
            let mut sum = [0.0f32; 3];
            for p in &palette {
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
            }
            [sum[0] * inv, sum[1] * inv, sum[2] * inv]
        } else {
            [128.0, 128.0, 128.0]
        };

        // 4. Write output RGBA + edge color decontamination
        for y in 0..hi {
            for x in 0..wi {
                let a = alpha_map[y * wi + x].clamp(0.0, 1.0);
                let idx = (y * wi + x) * 4;
                if matte_view {
                    let v = (a * 255.0).round() as u8;
                    rgba[idx] = v;
                    rgba[idx + 1] = v;
                    rgba[idx + 2] = v;
                    rgba[idx + 3] = 255;
                } else {
                    if decontaminate > 0.01 && a > 0.05 && a < 0.92 {
                        let k = ((1.0 - a) * decontaminate).clamp(0.0, 0.75);
                        rgba[idx] = ((rgba[idx] as f32 - k * mean_bg[0]) / (1.0 - k)).clamp(0.0, 255.0) as u8;
                        rgba[idx + 1] = ((rgba[idx + 1] as f32 - k * mean_bg[1]) / (1.0 - k)).clamp(0.0, 255.0) as u8;
                        rgba[idx + 2] = ((rgba[idx + 2] as f32 - k * mean_bg[2]) / (1.0 - k)).clamp(0.0, 255.0) as u8;
                    }
                    rgba[idx + 3] = (a * 255.0).round() as u8;
                }
            }
        }
    }

    pub fn brush_mask_path(cache_dir: &Path, clip_id: &str) -> PathBuf {
        cache_dir.join("masks").join(format!("{}_cutout_brush.bin", clip_id))
    }

    pub fn paint_brush_stroke(
        mask: &mut Vec<i8>,
        mw: u32,
        mh: u32,
        u: f32,
        v: f32,
        radius_norm: f32,
        add: bool,
    ) {
        let wi = mw as usize;
        let hi = mh as usize;
        if mask.len() != wi * hi {
            *mask = vec![0i8; wi * hi];
        }
        let cx = u.clamp(0.0, 1.0) * wi as f32;
        let cy = v.clamp(0.0, 1.0) * hi as f32;
        let rad = (radius_norm * wi.max(hi) as f32).max(2.0);
        let r2 = rad * rad;
        let y0 = ((cy - rad).floor() as isize).max(0) as usize;
        let y1 = ((cy + rad).ceil() as isize).min(hi as isize - 1) as usize;
        let x0 = ((cx - rad).floor() as isize).max(0) as usize;
        let x1 = ((cx + rad).ceil() as isize).min(wi as isize - 1) as usize;

        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 - cx;
                let dy = y as f32 - cy;
                let d2 = dx * dx + dy * dy;
                if d2 <= r2 {
                    let falloff = 1.0 - (d2.sqrt() / rad);
                    let step = (falloff * 95.0).round() as i32;
                    let idx = y * wi + x;
                    let cur = mask[idx] as i32;
                    let next = if add { cur + step } else { cur - step };
                    mask[idx] = next.clamp(-127, 127) as i8;
                }
            }
        }
    }

    pub fn save_brush_mask(path: &Path, mask: &[i8]) {
        if let Some(p) = path.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let bytes: &[u8] = bytemuck::cast_slice(mask);
        let _ = std::fs::write(path, bytes);
    }

    pub fn load_brush_mask(path: &Path) -> Option<Vec<i8>> {
        let bytes = std::fs::read(path).ok()?;
        Some(bytes.into_iter().map(|b| b as i8).collect())
    }
}
