pub mod matting;
pub mod models;
pub mod stabilize;
pub mod tracker;
pub mod whisper;

pub use matting::*;
pub use stabilize::*;
pub use tracker::*;
pub use whisper::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReframeAspect {
    Widescreen16_9,
    Vertical9_16,
    Square1_1,
    Portrait4_5,
}

impl ReframeAspect {
    pub fn label(&self) -> &'static str {
        match self {
            ReframeAspect::Widescreen16_9 => "16:9 (1920x1080)",
            ReframeAspect::Vertical9_16 => "9:16 (1080x1920)",
            ReframeAspect::Square1_1 => "1:1 (1080x1080)",
            ReframeAspect::Portrait4_5 => "4:5 (1080x1350)",
        }
    }

    pub fn resolution(&self) -> (u32, u32) {
        match self {
            ReframeAspect::Widescreen16_9 => (1920, 1080),
            ReframeAspect::Vertical9_16 => (1080, 1920),
            ReframeAspect::Square1_1 => (1080, 1080),
            ReframeAspect::Portrait4_5 => (1080, 1350),
        }
    }
}

/// Computes uniform cover scale & X/Y offset for auto-reframe onto a target canvas.
pub fn compute_reframe_transform(
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    subject_center_x_norm: f32,
) -> (f32, f32) {
    let sw = src_w.max(1) as f32;
    let sh = src_h.max(1) as f32;
    let dw = dst_w.max(1) as f32;
    let dh = dst_h.max(1) as f32;
    let src_ar = sw / sh;
    let dst_ar = dw / dh;

    // GpuCompositor/CpuCompositor draws scaled around aspect; scale_needed fills target frame
    let cover_scale = if src_ar > dst_ar {
        (src_ar / dst_ar).clamp(1.0, 4.0)
    } else {
        (dst_ar / src_ar).clamp(1.0, 4.0)
    };
    let pan_x_pct = ((0.5 - subject_center_x_norm.clamp(0.05, 0.95)) * 100.0 * cover_scale * 0.5)
        .clamp(-45.0, 45.0);
    (cover_scale, pan_x_pct)
}
