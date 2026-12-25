use crate::project::model::{EffectInstance, PropertyValue};

pub fn apply_vignette(rgba: &mut [u8], width: u32, height: u32, amount: f32) {
    let cx = width as f32 * 0.5;
    let cy = height as f32 * 0.5;
    let max_dist = (cx * cx + cy * cy).sqrt().max(1.0);

    for y in 0..height {
        for x in 0..width {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt() / max_dist;
            let factor = (1.0 - (dist * dist * amount * 1.5)).clamp(0.0, 1.0);

            let idx = ((y * width + x) * 4) as usize;
            rgba[idx] = (rgba[idx] as f32 * factor) as u8;
            rgba[idx + 1] = (rgba[idx + 1] as f32 * factor) as u8;
            rgba[idx + 2] = (rgba[idx + 2] as f32 * factor) as u8;
        }
    }
}

pub fn apply_invert(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        px[0] = 255 - px[0];
        px[1] = 255 - px[1];
        px[2] = 255 - px[2];
    }
}

pub fn apply_sepia(rgba: &mut [u8], amount: f32) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let r = px[0] as f32;
        let g = px[1] as f32;
        let b = px[2] as f32;

        let sr = (r * 0.393 + g * 0.769 + b * 0.189).clamp(0.0, 255.0);
        let sg = (r * 0.349 + g * 0.686 + b * 0.168).clamp(0.0, 255.0);
        let sb = (r * 0.272 + g * 0.534 + b * 0.131).clamp(0.0, 255.0);

        px[0] = (r + (sr - r) * amount) as u8;
        px[1] = (g + (sg - g) * amount) as u8;
        px[2] = (b + (sb - b) * amount) as u8;
    }
}

fn param_f32(inst: &EffectInstance, name: &str, default: f32) -> f32 {
    match inst.params.get(name) {
        Some(PropertyValue::Float(v)) => *v,
        _ => default,
    }
}

/// Applies any registered Video Effect to an RGBA frame buffer cleanly.
pub fn apply_video_effect(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    inst: &EffectInstance,
    time_sec: f32,
) {
    if !inst.enabled || inst.intensity <= 0.001 || w == 0 || h == 0 {
        return;
    }
    let intensity = inst.intensity.clamp(0.0, 1.0);
    let orig = if intensity < 0.999 { Some(rgba.to_vec()) } else { None };

    match inst.effect_id.as_str() {
        "glitch" => {
            let shift = param_f32(inst, "shift", 16.0) as i32;
            let jitter = param_f32(inst, "jitter", 0.35);
            let src = rgba.to_vec();
            let wi = w as i32;
            for y in 0..h as i32 {
                let band_seed = ((y / 8) as f32 + time_sec * 18.0).sin();
                let line_off = if band_seed.abs() > (1.0 - jitter * 0.6) {
                    (band_seed * shift as f32) as i32
                } else {
                    0
                };
                for x in 0..wi {
                    let rx = (x + shift + line_off).clamp(0, wi - 1) as usize;
                    let gx = (x + line_off).clamp(0, wi - 1) as usize;
                    let bx = (x - shift + line_off).clamp(0, wi - 1) as usize;
                    let row = (y as usize) * (w as usize);
                    let d = (row + x as usize) * 4;
                    rgba[d] = src[(row + rx) * 4];
                    rgba[d + 1] = src[(row + gx) * 4 + 1];
                    rgba[d + 2] = src[(row + bx) * 4 + 2];
                }
            }
        }
        "datamosh" => {
            let block = param_f32(inst, "block_shift", 18.0).max(4.0) as i32;
            let src = rgba.to_vec();
            let wi = w as i32;
            let hi = h as i32;
            for y in 0..hi {
                for x in 0..wi {
                    let bx = x / 16;
                    let by = y / 16;
                    let hash = ((bx.wrapping_mul(374761393) ^ by.wrapping_mul(668265263)) % block).abs();
                    let sx = (x + hash).clamp(0, wi - 1) as usize;
                    let sy = (y + (hash / 2)).clamp(0, hi - 1) as usize;
                    let s = (sy * w as usize + sx) * 4;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d] = src[s];
                    rgba[d + 1] = src[s + 1];
                    rgba[d + 2] = src[s + 2];
                }
            }
        }
        "chromatic_aberration" => {
            let offset = param_f32(inst, "offset", 10.0);
            let angle = param_f32(inst, "angle", 30.0).to_radians();
            let dx = (angle.cos() * offset).round() as i32;
            let dy = (angle.sin() * offset).round() as i32;
            let src = rgba.to_vec();
            let wi = w as i32;
            let hi = h as i32;
            for y in 0..hi {
                for x in 0..wi {
                    let rx = (x + dx).clamp(0, wi - 1) as usize;
                    let ry = (y + dy).clamp(0, hi - 1) as usize;
                    let bx = (x - dx).clamp(0, wi - 1) as usize;
                    let by = (y - dy).clamp(0, hi - 1) as usize;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d] = src[(ry * w as usize + rx) * 4];
                    rgba[d + 2] = src[(by * w as usize + bx) * 4 + 2];
                }
            }
        }
        "vignette" => {
            let amount = param_f32(inst, "amount", 0.55);
            apply_vignette(rgba, w, h, amount);
        }
        "grain" | "noise" => {
            let amount = param_f32(inst, "amount", param_f32(inst, "strength", 0.35));
            let seed = (time_sec * 60.0) as u32;
            for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let hval = ((i as u32).wrapping_mul(747796405).wrapping_add(seed.wrapping_mul(2891336453)) >> 24) as f32 / 255.0 - 0.5;
                let n = hval * amount * 95.0;
                px[0] = (px[0] as f32 + n).clamp(0.0, 255.0) as u8;
                px[1] = (px[1] as f32 + n).clamp(0.0, 255.0) as u8;
                px[2] = (px[2] as f32 + n).clamp(0.0, 255.0) as u8;
            }
        }
        "gaussian_blur" | "box_blur" => {
            let radius = param_f32(inst, "radius", 5.0).clamp(1.0, 16.0) as i32;
            separable_box_blur(rgba, w, h, radius);
        }
        "motion_blur" => {
            let angle = param_f32(inst, "angle", 0.0).to_radians();
            let dist = param_f32(inst, "distance", 10.0).clamp(1.0, 24.0) as i32;
            let src = rgba.to_vec();
            let dx = angle.cos();
            let dy = angle.sin();
            let steps = 7i32;
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
                    for s in -steps..=steps {
                        let t = (s as f32 / steps as f32) * dist as f32;
                        let sx = (x as f32 + dx * t).round().clamp(0.0, (w - 1) as f32) as usize;
                        let sy = (y as f32 + dy * t).round().clamp(0.0, (h - 1) as f32) as usize;
                        let idx = (sy * w as usize + sx) * 4;
                        sr += src[idx] as f32;
                        sg += src[idx + 1] as f32;
                        sb += src[idx + 2] as f32;
                    }
                    let div = (steps * 2 + 1) as f32;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d] = (sr / div) as u8;
                    rgba[d + 1] = (sg / div) as u8;
                    rgba[d + 2] = (sb / div) as u8;
                }
            }
        }
        "sharpen" | "emboss" | "edge_detect" => {
            let src = rgba.to_vec();
            let wi = w as i32;
            let hi = h as i32;
            let mode = inst.effect_id.as_str();
            let amt = param_f32(inst, "amount", param_f32(inst, "strength", param_f32(inst, "threshold", 1.2)));
            for y in 1..(hi - 1) {
                for x in 1..(wi - 1) {
                    let c = (y as usize * w as usize + x as usize) * 4;
                    let l = (y as usize * w as usize + (x - 1) as usize) * 4;
                    let r = (y as usize * w as usize + (x + 1) as usize) * 4;
                    let u = ((y - 1) as usize * w as usize + x as usize) * 4;
                    let d = ((y + 1) as usize * w as usize + x as usize) * 4;
                    for ch in 0..3 {
                        let out = match mode {
                            "sharpen" => {
                                let lap = src[c + ch] as f32 * 5.0 - src[l + ch] as f32 - src[r + ch] as f32 - src[u + ch] as f32 - src[d + ch] as f32;
                                src[c + ch] as f32 + (lap - src[c + ch] as f32) * amt * 0.5
                            }
                            "emboss" => {
                                128.0 + (src[c + ch] as f32 - src[u + ch] as f32 + src[r + ch] as f32 - src[l + ch] as f32) * amt
                            }
                            _ => {
                                ((src[l + ch] as f32 - src[r + ch] as f32).abs() + (src[u + ch] as f32 - src[d + ch] as f32).abs()) * amt
                            }
                        };
                        rgba[c + ch] = out.clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        "glow" | "bloom" | "dreamy" => {
            let thresh = param_f32(inst, "threshold", 0.65);
            let boost = param_f32(inst, "intensity", param_f32(inst, "glow", 1.1));
            let mut blurred = rgba.to_vec();
            for px in blurred.as_chunks_mut::<4>().0 {
                let lum = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
                if lum < thresh {
                    px[0] = 0;
                    px[1] = 0;
                    px[2] = 0;
                }
            }
            separable_box_blur(&mut blurred, w, h, 5);
            for (d, s) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(blurred.as_chunks::<4>().0) {
                d[0] = (d[0] as f32 + s[0] as f32 * boost).clamp(0.0, 255.0) as u8;
                d[1] = (d[1] as f32 + s[1] as f32 * boost).clamp(0.0, 255.0) as u8;
                d[2] = (d[2] as f32 + s[2] as f32 * boost).clamp(0.0, 255.0) as u8;
            }
        }
        "lens_distortion" | "fisheye" => {
            let k1 = param_f32(inst, "k1", param_f32(inst, "strength", 0.5));
            let src = rgba.to_vec();
            let wf = w as f32;
            let hf = h as f32;
            for y in 0..h {
                let ny = (y as f32 / hf) * 2.0 - 1.0;
                for x in 0..w {
                    let nx = (x as f32 / wf) * 2.0 - 1.0;
                    let r2 = nx * nx + ny * ny;
                    let f = 1.0 + k1 * r2 * 0.45;
                    let sx = (((nx * f + 1.0) * 0.5) * wf).round() as i32;
                    let sy = (((ny * f + 1.0) * 0.5) * hf).round() as i32;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    if sx >= 0 && sx < w as i32 && sy >= 0 && sy < h as i32 {
                        let s = (sy as usize * w as usize + sx as usize) * 4;
                        rgba[d..d + 4].copy_from_slice(&src[s..s + 4]);
                    } else {
                        rgba[d..d + 3].fill(0);
                    }
                }
            }
        }
        "mirror" => {
            let axis = param_f32(inst, "axis", 0.0);
            let src = rgba.to_vec();
            for y in 0..h {
                for x in 0..w {
                    let sx = if axis < 0.5 && x >= w / 2 { w - 1 - x } else { x };
                    let sy = if axis >= 0.5 && y >= h / 2 { h - 1 - y } else { y };
                    let s = (sy as usize * w as usize + sx as usize) * 4;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d..d + 4].copy_from_slice(&src[s..s + 4]);
                }
            }
        }
        "kaleidoscope" => {
            let segs = param_f32(inst, "segments", 6.0).max(2.0);
            let rot = param_f32(inst, "rotation", 0.0).to_radians();
            let src = rgba.to_vec();
            let cx = w as f32 * 0.5;
            let cy = h as f32 * 0.5;
            let sector = std::f32::consts::TAU / segs;
            for y in 0..h {
                for x in 0..w {
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let r = (dx * dx + dy * dy).sqrt();
                    let mut a = dy.atan2(dx) + rot;
                    a = a.rem_euclid(sector);
                    if a > sector * 0.5 {
                        a = sector - a;
                    }
                    let sx = (cx + r * a.cos()).round().clamp(0.0, (w - 1) as f32) as usize;
                    let sy = (cy + r * a.sin()).round().clamp(0.0, (h - 1) as f32) as usize;
                    let s = (sy * w as usize + sx) * 4;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d..d + 4].copy_from_slice(&src[s..s + 4]);
                }
            }
        }
        "wave" | "ripple" => {
            let amp = param_f32(inst, "amplitude", 10.0);
            let freq = param_f32(inst, "frequency", 6.0);
            let is_ripple = inst.effect_id == "ripple";
            let src = rgba.to_vec();
            let cx = w as f32 * 0.5;
            let cy = h as f32 * 0.5;
            for y in 0..h {
                for x in 0..w {
                    let (sx, sy) = if is_ripple {
                        let dx = x as f32 - cx;
                        let dy = y as f32 - cy;
                        let dist = (dx * dx + dy * dy).sqrt().max(1.0);
                        let off = (dist * 0.08 - time_sec * 8.0).sin() * amp;
                        ((x as f32 + (dx / dist) * off), (y as f32 + (dy / dist) * off))
                    } else {
                        let off = ((y as f32 / h as f32) * freq * std::f32::consts::TAU + time_sec * 6.0).sin() * amp;
                        (x as f32 + off, y as f32)
                    };
                    let ix = sx.round().clamp(0.0, (w - 1) as f32) as usize;
                    let iy = sy.round().clamp(0.0, (h - 1) as f32) as usize;
                    let s = (iy * w as usize + ix) * 4;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d..d + 4].copy_from_slice(&src[s..s + 4]);
                }
            }
        }
        "pixelate" => {
            let b = param_f32(inst, "block_size", 12.0).max(2.0) as u32;
            let src = rgba.to_vec();
            for y in 0..h {
                let by = ((y / b) * b).min(h - 1);
                for x in 0..w {
                    let bx = ((x / b) * b).min(w - 1);
                    let s = (by as usize * w as usize + bx as usize) * 4;
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d..d + 3].copy_from_slice(&src[s..s + 3]);
                }
            }
        }
        "posterize" => {
            let levels = param_f32(inst, "levels", 5.0).clamp(2.0, 32.0);
            let step = 255.0 / (levels - 1.0);
            for px in rgba.as_chunks_mut::<4>().0 {
                for ch in px.iter_mut().take(3) {
                    *ch = (((*ch as f32 / step).round() * step).clamp(0.0, 255.0)) as u8;
                }
            }
        }
        "halftone" => {
            let dot = param_f32(inst, "dot_size", 6.0).max(3.0) as i32;
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let d = (y as usize * w as usize + x as usize) * 4;
                    let lum = (0.299 * rgba[d] as f32 + 0.587 * rgba[d + 1] as f32 + 0.114 * rgba[d + 2] as f32) / 255.0;
                    let cx = (x % dot) - dot / 2;
                    let cy = (y % dot) - dot / 2;
                    let r_px = ((cx * cx + cy * cy) as f32).sqrt() / (dot as f32 * 0.55);
                    let v = if lum > r_px { 245 } else { 18 };
                    rgba[d] = v;
                    rgba[d + 1] = v;
                    rgba[d + 2] = v;
                }
            }
        }
        "old_film" => {
            apply_sepia(rgba, 0.55);
            apply_vignette(rgba, w, h, 0.65);
            let scratches = param_f32(inst, "scratches", 0.5);
            let scratch_x = ((time_sec * 97.0).sin().abs() * w as f32) as u32;
            for y in 0..h {
                let d = (y as usize * w as usize + scratch_x.min(w - 1) as usize) * 4;
                if scratches > 0.25 && !(y + (time_sec * 30.0) as u32).is_multiple_of(7) {
                    rgba[d] = 220;
                    rgba[d + 1] = 215;
                    rgba[d + 2] = 200;
                }
            }
        }
        "vhs" => {
            let track = param_f32(inst, "tracking", 0.35);
            let src = rgba.to_vec();
            for y in 0..h {
                let scan_dim = if y % 3 == 0 { 0.86 } else { 1.0 };
                let warp = if (y as f32 / h as f32 - (time_sec * 0.4).fract()).abs() < 0.04 {
                    (track * 24.0) as i32
                } else {
                    0
                };
                for x in 0..w as i32 {
                    let rx = (x + 2 + warp).clamp(0, w as i32 - 1) as usize;
                    let bx = (x - 2 + warp).clamp(0, w as i32 - 1) as usize;
                    let gx = (x + warp).clamp(0, w as i32 - 1) as usize;
                    let row = y as usize * w as usize;
                    let d = (row + x as usize) * 4;
                    rgba[d] = (src[(row + rx) * 4] as f32 * scan_dim) as u8;
                    rgba[d + 1] = (src[(row + gx) * 4 + 1] as f32 * scan_dim) as u8;
                    rgba[d + 2] = (src[(row + bx) * 4 + 2] as f32 * scan_dim) as u8;
                }
            }
        }
        "invert" => apply_invert(rgba),
        "bw" => {
            let contrast = param_f32(inst, "contrast", 1.15);
            for px in rgba.as_chunks_mut::<4>().0 {
                let l = 0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32;
                let c = (((l / 255.0 - 0.5) * contrast + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                px[0] = c;
                px[1] = c;
                px[2] = c;
            }
        }
        "sepia" => apply_sepia(rgba, param_f32(inst, "intensity", 0.9)),
        "sparkle" => {
            let thresh = (param_f32(inst, "threshold", 0.85) * 255.0) as u8;
            let src = rgba.to_vec();
            let arm = param_f32(inst, "density", 6.0).clamp(2.0, 12.0) as i32;
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let s = (y as usize * w as usize + x as usize) * 4;
                    if src[s] > thresh && src[s + 1] > thresh && src[s + 2] > thresh && (x + y) % 5 == 0 {
                        for k in -arm..=arm {
                            if x + k >= 0 && x + k < w as i32 {
                                let d = (y as usize * w as usize + (x + k) as usize) * 4;
                                rgba[d] = 255;
                                rgba[d + 1] = 255;
                                rgba[d + 2] = 230;
                            }
                            if y + k >= 0 && y + k < h as i32 {
                                let d = ((y + k) as usize * w as usize + x as usize) * 4;
                                rgba[d] = 255;
                                rgba[d + 1] = 255;
                                rgba[d + 2] = 230;
                            }
                        }
                    }
                }
            }
        }
        "strobe" => {
            let rate = param_f32(inst, "rate", 8.0);
            let mix = param_f32(inst, "flash_mix", 0.7);
            if (time_sec * rate).sin() > 0.3 {
                for px in rgba.as_chunks_mut::<4>().0 {
                    px[0] = (px[0] as f32 + (255.0 - px[0] as f32) * mix) as u8;
                    px[1] = (px[1] as f32 + (255.0 - px[1] as f32) * mix) as u8;
                    px[2] = (px[2] as f32 + (255.0 - px[2] as f32) * mix) as u8;
                }
            }
        }
        "zoom_blur" => {
            let strength = param_f32(inst, "strength", 0.4).clamp(0.0, 0.9);
            let cx = param_f32(inst, "center_x", 0.5) * w as f32;
            let cy = h as f32 * 0.5;
            let src = rgba.to_vec();
            for y in 0..h {
                for x in 0..w {
                    let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
                    for s in 0..5 {
                        let scale = 1.0 - (s as f32 / 5.0) * strength * 0.25;
                        let sx = (cx + (x as f32 - cx) * scale).round().clamp(0.0, (w - 1) as f32) as usize;
                        let sy = (cy + (y as f32 - cy) * scale).round().clamp(0.0, (h - 1) as f32) as usize;
                        let idx = (sy * w as usize + sx) * 4;
                        sr += src[idx] as f32;
                        sg += src[idx + 1] as f32;
                        sb += src[idx + 2] as f32;
                    }
                    let d = (y as usize * w as usize + x as usize) * 4;
                    rgba[d] = (sr / 5.0) as u8;
                    rgba[d + 1] = (sg / 5.0) as u8;
                    rgba[d + 2] = (sb / 5.0) as u8;
                }
            }
        }
        "tilt_shift" => {
            let focus_y = param_f32(inst, "focus_y", 0.5);
            let band = param_f32(inst, "blur_width", 0.2).max(0.05);
            let mut blurred = rgba.to_vec();
            separable_box_blur(&mut blurred, w, h, 6);
            for y in 0..h {
                let ny = y as f32 / h.max(1) as f32;
                let blur_mix = ((ny - focus_y).abs() / band).clamp(0.0, 1.0);
                for x in 0..w {
                    let d = (y as usize * w as usize + x as usize) * 4;
                    for c in 0..3 {
                        rgba[d + c] = (rgba[d + c] as f32 * (1.0 - blur_mix) + blurred[d + c] as f32 * blur_mix) as u8;
                    }
                }
            }
        }
        "frosted_glass" => {
            let disp = param_f32(inst, "dispersion", 0.5) * 14.0;
            let src = rgba.to_vec();
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let idx = y as u32 * w + x as u32;
                    let hx = (((idx.wrapping_mul(747796405) >> 24) as f32 / 255.0 - 0.5) * disp) as i32;
                    let hy = (((idx.wrapping_mul(2891336453) >> 24) as f32 / 255.0 - 0.5) * disp) as i32;
                    let sx = (x + hx).clamp(0, w as i32 - 1) as usize;
                    let sy = (y + hy).clamp(0, h as i32 - 1) as usize;
                    let s = (sy * w as usize + sx) * 4;
                    let d = idx as usize * 4;
                    rgba[d..d + 4].copy_from_slice(&src[s..s + 4]);
                }
            }
        }
        _ => {}
    }

    if let Some(orig_buf) = orig {
        for (d, o) in rgba.iter_mut().zip(orig_buf.iter()) {
            *d = (*o as f32 * (1.0 - intensity) + *d as f32 * intensity) as u8;
        }
    }
}

fn separable_box_blur(rgba: &mut [u8], w: u32, h: u32, radius: i32) {
    let wi = w as i32;
    let hi = h as i32;
    let r = radius.clamp(1, 16);
    let mut tmp = vec![0u8; rgba.len()];
    let div = (r * 2 + 1) as f32;

    // Horizontal pass
    for y in 0..hi {
        let row = y as usize * w as usize;
        for x in 0..wi {
            let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
            for k in -r..=r {
                let sx = (x + k).clamp(0, wi - 1) as usize;
                let s = (row + sx) * 4;
                sr += rgba[s] as f32;
                sg += rgba[s + 1] as f32;
                sb += rgba[s + 2] as f32;
            }
            let d = (row + x as usize) * 4;
            tmp[d] = (sr / div) as u8;
            tmp[d + 1] = (sg / div) as u8;
            tmp[d + 2] = (sb / div) as u8;
            tmp[d + 3] = rgba[d + 3];
        }
    }
    // Vertical pass
    for y in 0..hi {
        for x in 0..wi {
            let (mut sr, mut sg, mut sb) = (0.0f32, 0.0f32, 0.0f32);
            for k in -r..=r {
                let sy = (y + k).clamp(0, hi - 1) as usize;
                let s = (sy * w as usize + x as usize) * 4;
                sr += tmp[s] as f32;
                sg += tmp[s + 1] as f32;
                sb += tmp[s + 2] as f32;
            }
            let d = (y as usize * w as usize + x as usize) * 4;
            rgba[d] = (sr / div) as u8;
            rgba[d + 1] = (sg / div) as u8;
            rgba[d + 2] = (sb / div) as u8;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskShapeKind {
    Rectangle,
    Ellipse,
    LinearGradient,
    RadialGradient,
}

#[derive(Clone, Copy, Debug)]
pub struct MaskSpec {
    pub enabled: bool,
    pub shape: MaskShapeKind,
    pub pos_x: f32,      // -1.0 .. 1.0
    pub pos_y: f32,      // -1.0 .. 1.0
    pub scale_x: f32,    // 0.05 .. 2.0
    pub scale_y: f32,    // 0.05 .. 2.0
    pub rotation_deg: f32,
    pub feather: f32,    // 0.0 .. 0.5
    pub invert: bool,
}

impl Default for MaskSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            shape: MaskShapeKind::Rectangle,
            pos_x: 0.0,
            pos_y: 0.0,
            scale_x: 0.5,
            scale_y: 0.5,
            rotation_deg: 0.0,
            feather: 0.08,
            invert: false,
        }
    }
}

pub fn apply_mask_to_frame(rgba: &mut [u8], w: u32, h: u32, mask: &MaskSpec) {
    if !mask.enabled || w == 0 || h == 0 {
        return;
    }
    let wf = w as f32;
    let hf = h as f32;
    let rad = -mask.rotation_deg.to_radians();
    let cos_r = rad.cos();
    let sin_r = rad.sin();
    let feather = mask.feather.max(0.002);

    for y in 0..h {
        let ny = (y as f32 / hf) * 2.0 - 1.0 - mask.pos_y;
        for x in 0..w {
            let nx = (x as f32 / wf) * 2.0 - 1.0 - mask.pos_x;
            let rx = (nx * cos_r - ny * sin_r) / mask.scale_x.max(0.02);
            let ry = (nx * sin_r + ny * cos_r) / mask.scale_y.max(0.02);

            let mut alpha = match mask.shape {
                MaskShapeKind::Rectangle => {
                    let dx = rx.abs() - 1.0;
                    let dy = ry.abs() - 1.0;
                    let dist = dx.max(dy);
                    (1.0 - (dist + feather) / (2.0 * feather)).clamp(0.0, 1.0)
                }
                MaskShapeKind::Ellipse => {
                    let d = (rx * rx + ry * ry).sqrt() - 1.0;
                    (1.0 - (d + feather) / (2.0 * feather)).clamp(0.0, 1.0)
                }
                MaskShapeKind::LinearGradient => {
                    let d = (ry + 1.0) * 0.5;
                    (1.0 - (d - 0.5 + feather) / (2.0 * feather)).clamp(0.0, 1.0)
                }
                MaskShapeKind::RadialGradient => {
                    let d = (rx * rx + ry * ry).sqrt();
                    (1.0 - d).clamp(0.0, 1.0)
                }
            };

            if mask.invert {
                alpha = 1.0 - alpha;
            }

            let idx = (y as usize * w as usize + x as usize) * 4;
            rgba[idx + 3] = (rgba[idx + 3] as f32 * alpha) as u8;
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ChromaKeySpec {
    pub enabled: bool,
    pub key_color: [f32; 3], // 0..1 RGB
    pub tolerance: f32,       // 0.05 .. 0.8
    pub softness: f32,        // 0.0 .. 0.4
    pub spill_suppression: f32,
    pub matte_view: bool,
}

impl Default for ChromaKeySpec {
    fn default() -> Self {
        Self {
            enabled: false,
            key_color: [0.0, 1.0, 0.0],
            tolerance: 0.32,
            softness: 0.12,
            spill_suppression: 0.5,
            matte_view: false,
        }
    }
}

#[inline]
pub fn apply_chroma_key_pixel(
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    spec: &ChromaKeySpec,
) -> [f32; 4] {
    if !spec.enabled {
        return [r, g, b, a];
    }
    let kr = spec.key_color[0];
    let kg = spec.key_color[1];
    let kb = spec.key_color[2];
    let tol = spec.tolerance.clamp(0.02, 0.9);
    let soft = spec.softness.max(0.01);

    // Weighted YCbCr chroma distance so compressed greens across brightness levels key cleanly
    let y_px = 0.299 * r + 0.587 * g + 0.114 * b;
    let cb_px = 0.564 * (b - y_px);
    let cr_px = 0.713 * (r - y_px);

    let y_k = 0.299 * kr + 0.587 * kg + 0.114 * kb;
    let cb_k = 0.564 * (kb - y_k);
    let cr_k = 0.713 * (kr - y_k);

    let chroma_dist = ((cb_px - cb_k).powi(2) + (cr_px - cr_k).powi(2)).sqrt() * 1.4;
    let luma_dist = (y_px - y_k).abs() * 0.25;
    let dist = chroma_dist + luma_dist;

    let ck_alpha = if dist < tol {
        0.0
    } else if dist < tol + soft {
        ((dist - tol) / soft).clamp(0.0, 1.0)
    } else {
        1.0
    };

    if spec.matte_view {
        return [ck_alpha, ck_alpha, ck_alpha, 1.0];
    }

    let out_r = r;
    let mut out_g = g;
    let mut out_b = b;
    if spec.spill_suppression > 0.001 && ck_alpha > 0.0 {
        let s = spec.spill_suppression.clamp(0.0, 1.0);
        if kg >= kr && kg >= kb {
            let max_rb = r.max(b);
            if g > max_rb {
                out_g = (g - (g - max_rb) * s).clamp(0.0, 1.0);
            }
        } else if kb >= kr && kb >= kg {
            let max_rg = r.max(g);
            if b > max_rg {
                out_b = (b - (b - max_rg) * s).clamp(0.0, 1.0);
            }
        }
    }
    [out_r, out_g, out_b, (a * ck_alpha).clamp(0.0, 1.0)]
}

pub fn apply_chroma_key(rgba: &mut [u8], spec: &ChromaKeySpec) {
    if !spec.enabled {
        return;
    }
    for px in rgba.as_chunks_mut::<4>().0 {
        let [nr, ng, nb, na] = apply_chroma_key_pixel(
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
            px[3] as f32 / 255.0,
            spec,
        );
        px[0] = (nr * 255.0) as u8;
        px[1] = (ng * 255.0) as u8;
        px[2] = (nb * 255.0) as u8;
        px[3] = (na * 255.0) as u8;
    }
}
