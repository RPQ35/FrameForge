use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct CubeLut {
    pub size: usize,
    pub table: Vec<[f32; 3]>,
}

impl CubeLut {
    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("Failed to read LUT: {}", e))?;
        let mut size = 0usize;
        let mut table = Vec::new();

        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') || line.is_empty() || line.starts_with("TITLE") {
                continue;
            }
            if line.starts_with("LUT_3D_SIZE") {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 2 {
                    if let Ok(s) = parts[1].parse::<usize>() {
                        size = s;
                    }
                }
            } else if line.starts_with("DOMAIN_MIN") || line.starts_with("DOMAIN_MAX") {
                continue;
            } else {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 3 {
                    if let (Ok(r), Ok(g), Ok(b)) = (
                        parts[0].parse::<f32>(),
                        parts[1].parse::<f32>(),
                        parts[2].parse::<f32>(),
                    ) {
                        table.push([r, g, b]);
                    }
                }
            }
        }

        if size < 2 || table.len() != size * size * size {
            return Err(format!(
                "Invalid 3D LUT size {} or entry count {}",
                size,
                table.len()
            ));
        }

        Ok(Self { size, table })
    }

    /// Trilinear interpolation in the 3D LUT cube.
    pub fn sample(&self, r: f32, g: f32, b: f32) -> [f32; 3] {
        let max_i = (self.size - 1) as f32;
        let rf = r.clamp(0.0, 1.0) * max_i;
        let gf = g.clamp(0.0, 1.0) * max_i;
        let bf = b.clamp(0.0, 1.0) * max_i;

        let r0 = (rf.floor() as usize).min(self.size - 2);
        let g0 = (gf.floor() as usize).min(self.size - 2);
        let b0 = (bf.floor() as usize).min(self.size - 2);
        let r1 = r0 + 1;
        let g1 = g0 + 1;
        let b1 = b0 + 1;

        let dr = rf - r0 as f32;
        let dg = gf - g0 as f32;
        let db = bf - b0 as f32;

        let s = self.size;
        let idx = |ri: usize, gi: usize, bi: usize| -> [f32; 3] {
            self.table[ri + gi * s + bi * s * s]
        };

        let c000 = idx(r0, g0, b0);
        let c100 = idx(r1, g0, b0);
        let c010 = idx(r0, g1, b0);
        let c110 = idx(r1, g1, b0);
        let c001 = idx(r0, g0, b1);
        let c101 = idx(r1, g0, b1);
        let c011 = idx(r0, g1, b1);
        let c111 = idx(r1, g1, b1);

        let mut out = [0.0f32; 3];
        for ch in 0..3 {
            let c00 = c000[ch] + (c100[ch] - c000[ch]) * dr;
            let c10 = c010[ch] + (c110[ch] - c010[ch]) * dr;
            let c01 = c001[ch] + (c101[ch] - c001[ch]) * dr;
            let c11 = c011[ch] + (c111[ch] - c011[ch]) * dr;
            let c0 = c00 + (c10 - c00) * dg;
            let c1 = c01 + (c11 - c01) * dg;
            out[ch] = (c0 + (c1 - c0) * db).clamp(0.0, 1.0);
        }
        out
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct HslBand {
    pub hue_shift: f32, // -0.5 .. 0.5
    pub sat_shift: f32, // -1.0 .. 1.0
    pub lum_shift: f32, // -1.0 .. 1.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ColorGradeSpec {
    pub exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub vibrance: f32,
    pub temperature: f32,
    pub tint: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub sharpen: f32,
    pub clarity: f32,
    pub grain: f32,
    pub fade: f32,
    pub vignette_amount: f32,
    pub vignette_size: f32,
    pub vignette_softness: f32,
    pub vignette_roundness: f32,
    pub hsl_bands: [HslBand; 8], // Red, Orange, Yellow, Green, Aqua, Blue, Purple, Magenta
    pub lut_path: Option<String>,
    pub lut_intensity: f32,
}

impl Default for ColorGradeSpec {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            vibrance: 0.0,
            temperature: 0.0,
            tint: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            sharpen: 0.0,
            clarity: 0.0,
            grain: 0.0,
            fade: 0.0,
            vignette_amount: 0.0,
            vignette_size: 0.7,
            vignette_softness: 0.5,
            vignette_roundness: 0.8,
            hsl_bands: [HslBand::default(); 8],
            lut_path: None,
            lut_intensity: 1.0,
        }
    }
}

pub const HSL_BAND_NAMES: [&str; 8] = [
    "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
];

pub fn apply_full_color_grade_to_frame(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    grade: &ColorGradeSpec,
    lut: Option<&CubeLut>,
) {
    let w_f = width.max(1) as f32;
    let h_f = height.max(1) as f32;
    let has_hsl = grade
        .hsl_bands
        .iter()
        .any(|b| b.hue_shift.abs() > 0.001 || b.sat_shift.abs() > 0.001 || b.lum_shift.abs() > 0.001);

    let exp_factor = 2.0f32.powf(grade.exposure);

    for (idx, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (idx % width as usize) as f32;
        let y = (idx / width as usize) as f32;

        let mut r = (px[0] as f32 / 255.0) * exp_factor + grade.brightness * 0.25;
        let mut g = (px[1] as f32 / 255.0) * exp_factor + grade.brightness * 0.25;
        let mut b = (px[2] as f32 / 255.0) * exp_factor + grade.brightness * 0.25;

        // Temperature & Tint
        r += grade.temperature * 0.12;
        b -= grade.temperature * 0.12;
        g += grade.tint * 0.12;

        // Highlights / Shadows / Whites / Blacks
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        let shadow_w = (1.0 - luma).powf(2.0);
        let high_w = luma.powf(2.0);
        let delta = grade.shadows * shadow_w * 0.35
            + grade.highlights * high_w * 0.35
            + grade.whites * luma * 0.2
            + grade.blacks * (1.0 - luma) * 0.2;
        r += delta;
        g += delta;
        b += delta;

        // Contrast
        let c_mul = (grade.contrast + 1.0).max(0.0);
        r = (r - 0.5) * c_mul + 0.5;
        g = (g - 0.5) * c_mul + 0.5;
        b = (b - 0.5) * c_mul + 0.5;

        // Vibrance & Saturation
        let lum2 = 0.299 * r + 0.587 * g + 0.114 * b;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat_est = max_c - min_c;
        let vib_boost = grade.vibrance * (1.0 - sat_est);
        let sat_mul = (grade.saturation + vib_boost + 1.0).max(0.0);
        r = lum2 + (r - lum2) * sat_mul;
        g = lum2 + (g - lum2) * sat_mul;
        b = lum2 + (b - lum2) * sat_mul;

        // Fade lift blacks
        if grade.fade > 0.001 {
            let f = grade.fade * 0.25;
            r = r * (1.0 - f) + f;
            g = g * (1.0 - f) + f;
            b = b * (1.0 - f) + f;
        }

        // HSL Secondary (8 bands)
        if has_hsl {
            let (mut h, mut s, mut l) = rgb_to_hsl(r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
            if s > 0.03 {
                let band_f = h * 8.0;
                let b0 = (band_f.floor() as usize) % 8;
                let b1 = (b0 + 1) % 8;
                let frac = band_f.fract();
                let band = HslBand {
                    hue_shift: grade.hsl_bands[b0].hue_shift * (1.0 - frac) + grade.hsl_bands[b1].hue_shift * frac,
                    sat_shift: grade.hsl_bands[b0].sat_shift * (1.0 - frac) + grade.hsl_bands[b1].sat_shift * frac,
                    lum_shift: grade.hsl_bands[b0].lum_shift * (1.0 - frac) + grade.hsl_bands[b1].lum_shift * frac,
                };
                h = (h + band.hue_shift).rem_euclid(1.0);
                s = (s * (1.0 + band.sat_shift)).clamp(0.0, 1.0);
                l = (l + band.lum_shift * 0.25).clamp(0.0, 1.0);
                let (nr, ng, nb) = hsl_to_rgb(h, s, l);
                r = nr;
                g = ng;
                b = nb;
            }
        }

        // 3D LUT
        if let Some(l) = lut {
            let sampled = l.sample(r, g, b);
            let k = grade.lut_intensity.clamp(0.0, 1.0);
            r = r * (1.0 - k) + sampled[0] * k;
            g = g * (1.0 - k) + sampled[1] * k;
            b = b * (1.0 - k) + sampled[2] * k;
        }

        // Grain
        if grade.grain.abs() > 0.001 {
            let hash = (((idx as u32).wrapping_mul(747796405).wrapping_add(2891336453)) >> 24) as f32 / 255.0 - 0.5;
            let g_amt = hash * grade.grain * 0.22;
            r += g_amt;
            g += g_amt;
            b += g_amt;
        }

        // Vignette
        if grade.vignette_amount.abs() > 0.001 {
            let nx = (x / w_f - 0.5) * 2.0;
            let ny = (y / h_f - 0.5) * 2.0;
            let round = grade.vignette_roundness.clamp(0.1, 1.0);
            let dist = (nx.abs().powf(2.0 * round) + ny.abs().powf(2.0 * round)).sqrt();
            let edge = grade.vignette_size.clamp(0.2, 1.4);
            let soft = grade.vignette_softness.clamp(0.05, 1.0);
            let v_mask = ((dist - edge) / soft).clamp(0.0, 1.0);
            let factor = 1.0 - v_mask * grade.vignette_amount.clamp(0.0, 1.0);
            r *= factor;
            g *= factor;
            b *= factor;
        }

        px[0] = (r.clamp(0.0, 1.0) * 255.0) as u8;
        px[1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
        px[2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
    }
}

pub fn filter_preset_list() -> &'static [&'static str] {
    &[
        "Cinematic", "Vintage", "Warm", "Cool", "Teal & Orange", "B&W Film",
        "Fade", "Vivid", "Portrait", "Night", "Retro", "Cyber",
        "Pastel", "High Contrast", "Golden Hour", "Noir", "Bleach Bypass", "Sepia Tone",
        "Matte Film", "Arctic", "Sunset", "Neon Tokyo", "Kodak 2383", "Fuji Classic",
        "Forest", "Desert", "Moody Dark", "Clean Bright", "Soft Glow", "Documentary",
        "Action", "Velvet",
    ]
}

pub fn filter_preset_grade(name: &str) -> ColorGradeSpec {
    let mut g = ColorGradeSpec::default();
    match name {
        "Cinematic" => { g.contrast = 0.25; g.saturation = -0.1; g.shadows = -0.2; g.highlights = -0.15; g.vignette_amount = 0.35; }
        "Vintage" => { g.fade = 0.4; g.temperature = 0.25; g.saturation = -0.25; g.grain = 0.35; }
        "Warm" => { g.temperature = 0.45; g.tint = 0.08; g.vibrance = 0.15; }
        "Cool" => { g.temperature = -0.45; g.tint = -0.05; g.contrast = 0.1; }
        "Teal & Orange" => { g.temperature = 0.25; g.contrast = 0.3; g.hsl_bands[5].hue_shift = -0.05; g.hsl_bands[1].sat_shift = 0.35; }
        "B&W Film" => { g.saturation = -1.0; g.contrast = 0.35; g.grain = 0.25; }
        "Fade" => { g.fade = 0.6; g.contrast = -0.15; g.saturation = -0.15; }
        "Vivid" => { g.saturation = 0.45; g.vibrance = 0.35; g.contrast = 0.15; }
        "Portrait" => { g.exposure = 0.15; g.shadows = 0.25; g.highlights = -0.15; g.temperature = 0.1; }
        "Night" => { g.exposure = -0.35; g.temperature = -0.35; g.contrast = 0.25; g.vignette_amount = 0.4; }
        "Retro" => { g.fade = 0.35; g.tint = 0.15; g.grain = 0.45; g.saturation = -0.15; }
        "Cyber" => { g.tint = 0.35; g.temperature = -0.3; g.contrast = 0.4; g.saturation = 0.3; }
        "Pastel" => { g.fade = 0.3; g.saturation = -0.25; g.brightness = 0.2; g.contrast = -0.2; }
        "High Contrast" => { g.contrast = 0.65; g.blacks = -0.25; g.whites = 0.25; }
        "Golden Hour" => { g.temperature = 0.55; g.exposure = 0.2; g.highlights = 0.15; g.vibrance = 0.25; }
        "Noir" => { g.saturation = -1.0; g.contrast = 0.7; g.blacks = -0.35; g.vignette_amount = 0.55; }
        "Bleach Bypass" => { g.saturation = -0.55; g.contrast = 0.5; g.highlights = 0.2; }
        "Sepia Tone" => { g.saturation = -0.8; g.temperature = 0.6; g.fade = 0.2; }
        "Matte Film" => { g.fade = 0.45; g.contrast = 0.1; g.grain = 0.2; }
        "Arctic" => { g.temperature = -0.55; g.whites = 0.3; g.saturation = -0.2; }
        "Sunset" => { g.temperature = 0.5; g.tint = 0.25; g.contrast = 0.2; }
        "Neon Tokyo" => { g.tint = 0.45; g.temperature = -0.4; g.saturation = 0.5; g.blacks = -0.2; }
        "Kodak 2383" => { g.contrast = 0.3; g.shadows = -0.15; g.temperature = 0.15; g.saturation = 0.15; }
        "Fuji Classic" => { g.tint = -0.12; g.fade = 0.2; g.saturation = -0.1; g.contrast = 0.15; }
        "Forest" => { g.tint = -0.25; g.shadows = -0.15; g.hsl_bands[3].sat_shift = 0.3; }
        "Desert" => { g.temperature = 0.5; g.highlights = 0.2; g.saturation = -0.1; }
        "Moody Dark" => { g.exposure = -0.25; g.contrast = 0.35; g.saturation = -0.3; g.vignette_amount = 0.5; }
        "Clean Bright" => { g.exposure = 0.25; g.shadows = 0.3; g.contrast = 0.1; }
        "Soft Glow" => { g.brightness = 0.15; g.contrast = -0.15; g.fade = 0.2; }
        "Documentary" => { g.contrast = 0.2; g.saturation = -0.15; g.clarity = 0.3; }
        "Action" => { g.contrast = 0.45; g.saturation = 0.25; g.temperature = -0.15; }
        _ => { g.contrast = 0.2; g.tint = 0.1; g.fade = 0.25; g.vignette_amount = 0.3; } // Velvet
    }
    g
}

pub fn compute_histogram_64(rgba: &[u8]) -> ([u32; 64], [u32; 64], [u32; 64], [u32; 64]) {
    let mut hr = [0u32; 64];
    let mut hg = [0u32; 64];
    let mut hb = [0u32; 64];
    let mut hl = [0u32; 64];
    // Stride by 4 pixels for real-time speed
    for px in rgba.as_chunks::<16>().0 {
        let r = px[0] as usize;
        let g = px[1] as usize;
        let b = px[2] as usize;
        let l = ((r * 77 + g * 150 + b * 29) >> 8).min(255);
        hr[r >> 2] += 1;
        hg[g >> 2] += 1;
        hb[b >> 2] += 1;
        hl[l >> 2] += 1;
    }
    (hr, hg, hb, hl)
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-5 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 1e-5 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue2rgb = |mut t: f32| -> f32 {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue2rgb(h + 1.0 / 3.0), hue2rgb(h), hue2rgb(h - 1.0 / 3.0))
}
