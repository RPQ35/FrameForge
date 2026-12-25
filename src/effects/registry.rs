use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectCategory {
    Distortion,
    BlurAndSharpen,
    ColorAndLight,
    Stylize,
    RetroAndFilm,
    Motion,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectParamDef {
    pub name: String,
    pub label: String,
    pub min_val: f32,
    pub max_val: f32,
    pub default_val: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectDef {
    pub id: String,
    pub name: String,
    pub category: EffectCategory,
    pub params: Vec<EffectParamDef>,
}

pub struct EffectRegistry;

impl EffectRegistry {
    pub fn find(effect_id: &str) -> Option<EffectDef> {
        Self::all_video_effects().into_iter().find(|e| e.id == effect_id)
    }

    pub fn all_video_effects() -> Vec<EffectDef> {
        let p = |name: &str, label: &str, min_val: f32, max_val: f32, default_val: f32| EffectParamDef {
            name: name.to_string(),
            label: label.to_string(),
            min_val,
            max_val,
            default_val,
        };
        let eff = |id: &str, name: &str, category: EffectCategory, params: Vec<EffectParamDef>| EffectDef {
            id: id.to_string(),
            name: name.to_string(),
            category,
            params,
        };

        vec![
            eff("glitch", "Glitch Shift", EffectCategory::Distortion, vec![p("shift", "RGB Shift", 0.0, 60.0, 16.0), p("jitter", "Scanline Jitter", 0.0, 1.0, 0.35)]),
            eff("datamosh", "Datamosh Blocks", EffectCategory::Distortion, vec![p("block_shift", "Block Displacement", 0.0, 64.0, 18.0), p("decay", "Trail Mix", 0.0, 1.0, 0.4)]),
            eff("chromatic_aberration", "Chromatic Aberration", EffectCategory::Distortion, vec![p("offset", "Color Separation", 0.0, 40.0, 10.0), p("angle", "Angle (deg)", 0.0, 360.0, 30.0)]),
            eff("vignette", "Cinematic Vignette", EffectCategory::ColorAndLight, vec![p("amount", "Amount", 0.0, 1.0, 0.55), p("roundness", "Roundness", 0.2, 1.5, 0.8)]),
            eff("grain", "Film Grain", EffectCategory::RetroAndFilm, vec![p("amount", "Grain Amount", 0.0, 1.0, 0.35), p("size", "Grain Scale", 1.0, 4.0, 1.5)]),
            eff("gaussian_blur", "Gaussian Blur", EffectCategory::BlurAndSharpen, vec![p("radius", "Radius (px)", 1.0, 24.0, 5.0), p("passes", "Passes", 1.0, 4.0, 2.0)]),
            eff("box_blur", "Box Blur", EffectCategory::BlurAndSharpen, vec![p("radius", "Radius (px)", 1.0, 24.0, 4.0), p("iterations", "Iterations", 1.0, 3.0, 1.0)]),
            eff("motion_blur", "Directional Motion Blur", EffectCategory::Motion, vec![p("angle", "Direction (deg)", 0.0, 360.0, 0.0), p("distance", "Blur Length (px)", 1.0, 30.0, 10.0)]),
            eff("sharpen", "Sharp Detail", EffectCategory::BlurAndSharpen, vec![p("amount", "Clarity Amount", 0.0, 3.0, 1.0), p("radius", "Detail Radius", 1.0, 3.0, 1.0)]),
            eff("glow", "Radiant Glow", EffectCategory::ColorAndLight, vec![p("threshold", "Threshold", 0.1, 1.0, 0.65), p("intensity", "Glow Strength", 0.0, 3.0, 1.2)]),
            eff("bloom", "Soft Bloom", EffectCategory::ColorAndLight, vec![p("threshold", "Threshold", 0.1, 1.0, 0.6), p("radius", "Spread", 1.0, 16.0, 6.0)]),
            eff("lens_distortion", "Lens Distortion", EffectCategory::Distortion, vec![p("k1", "Curvature", -1.0, 1.0, 0.35), p("zoom", "Edge Zoom", 0.5, 1.5, 1.0)]),
            eff("fisheye", "Fisheye Lens", EffectCategory::Distortion, vec![p("strength", "Strength", 0.0, 1.0, 0.65), p("radius", "Radius", 0.3, 1.5, 1.0)]),
            eff("mirror", "Symmetry Mirror", EffectCategory::Stylize, vec![p("axis", "Axis (0=H, 1=V)", 0.0, 1.0, 0.0), p("offset", "Center Offset", -0.5, 0.5, 0.0)]),
            eff("kaleidoscope", "Kaleidoscope", EffectCategory::Stylize, vec![p("segments", "Segments", 3.0, 16.0, 6.0), p("rotation", "Rotation (deg)", 0.0, 360.0, 0.0)]),
            eff("wave", "Sine Wave", EffectCategory::Distortion, vec![p("amplitude", "Amplitude (px)", 0.0, 40.0, 10.0), p("frequency", "Frequency", 1.0, 20.0, 6.0)]),
            eff("ripple", "Water Ripple", EffectCategory::Distortion, vec![p("amplitude", "Amplitude", 0.0, 30.0, 12.0), p("wavelength", "Wavelength", 0.05, 0.5, 0.15)]),
            eff("pixelate", "Retro Pixelate", EffectCategory::Stylize, vec![p("block_size", "Block Size (px)", 2.0, 64.0, 12.0), p("color_depth", "Color Levels", 2.0, 32.0, 16.0)]),
            eff("posterize", "Posterize Pop", EffectCategory::Stylize, vec![p("levels", "Levels", 2.0, 16.0, 5.0), p("gamma", "Gamma", 0.5, 2.0, 1.0)]),
            eff("halftone", "Print Halftone", EffectCategory::Stylize, vec![p("dot_size", "Dot Size (px)", 3.0, 20.0, 6.0), p("contrast", "Contrast", 0.5, 2.0, 1.2)]),
            eff("old_film", "Vintage 16mm Film", EffectCategory::RetroAndFilm, vec![p("grain", "Film Grain", 0.0, 1.0, 0.4), p("scratches", "Dust & Weave", 0.0, 1.0, 0.5)]),
            eff("vhs", "VHS Artifacts", EffectCategory::RetroAndFilm, vec![p("tracking", "Tracking Warp", 0.0, 1.0, 0.35), p("noise", "Tape Noise", 0.0, 1.0, 0.4)]),
            eff("noise", "Digital Noise", EffectCategory::RetroAndFilm, vec![p("strength", "Noise Strength", 0.0, 1.0, 0.3), p("monochrome", "Monochrome", 0.0, 1.0, 0.5)]),
            eff("emboss", "Relief Emboss", EffectCategory::Stylize, vec![p("strength", "Relief Depth", 0.2, 4.0, 1.5), p("angle", "Light Angle", 0.0, 360.0, 45.0)]),
            eff("edge_detect", "Edge Detect", EffectCategory::Stylize, vec![p("threshold", "Edge Gain", 0.5, 4.0, 1.5), p("mix", "Original Mix", 0.0, 1.0, 0.0)]),
            eff("invert", "Color Invert", EffectCategory::ColorAndLight, vec![p("amount", "Invert Mix", 0.0, 1.0, 1.0), p("preserve_luma", "Preserve Luma", 0.0, 1.0, 0.0)]),
            eff("bw", "Black & White", EffectCategory::ColorAndLight, vec![p("contrast", "Contrast", 0.5, 2.5, 1.15), p("red_weight", "Red Channel Bias", 0.0, 1.0, 0.35)]),
            eff("sepia", "Classic Sepia", EffectCategory::ColorAndLight, vec![p("intensity", "Sepia Tone", 0.0, 1.0, 0.9), p("warmth", "Paper Warmth", 0.0, 1.0, 0.5)]),
            eff("dreamy", "Dreamy Diffusion", EffectCategory::ColorAndLight, vec![p("softness", "Soft Radius", 1.0, 16.0, 5.0), p("glow", "Highlight Lift", 0.0, 1.0, 0.5)]),
            eff("sparkle", "Star Sparkle", EffectCategory::ColorAndLight, vec![p("threshold", "Luma Threshold", 0.5, 0.99, 0.85), p("density", "Glint Size", 1.0, 12.0, 6.0)]),
            eff("strobe", "Rhythm Strobe", EffectCategory::Motion, vec![p("rate", "Strobe Hz", 1.0, 24.0, 8.0), p("flash_mix", "Flash Brightness", 0.0, 1.0, 0.7)]),
            eff("zoom_blur", "Radial Zoom Blur", EffectCategory::Motion, vec![p("strength", "Zoom Strength", 0.0, 1.0, 0.4), p("center_x", "Center X", 0.0, 1.0, 0.5)]),
            eff("tilt_shift", "Tilt-Shift Miniature", EffectCategory::BlurAndSharpen, vec![p("focus_y", "Focus Y", 0.0, 1.0, 0.5), p("blur_width", "Focus Band", 0.05, 0.5, 0.2)]),
            eff("frosted_glass", "Frosted Glass", EffectCategory::Stylize, vec![p("dispersion", "Scatter Radius", 0.0, 1.0, 0.5), p("frost_scale", "Crystal Scale", 1.0, 20.0, 8.0)]),
        ]
    }
}
