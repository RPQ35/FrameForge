use crate::playback::frame_source::FrameDecoderPool;
use crate::project::model::{Clip, Easing, Keyframe, MediaAsset, PropertyId, PropertyValue};
use crate::render::upsert_float_keyframe;

#[derive(Clone, Debug)]
pub struct TrackedPoint {
    pub time_us: i64,
    pub x: f32, // Transform percentage (-100.0 .. 100.0) relative to frame center
    pub y: f32,
}

pub struct MotionTracker;

impl MotionTracker {
    #[allow(clippy::too_many_arguments)]
    pub fn track_template_mad(
        prev_frame: &[u8],
        curr_frame: &[u8],
        width: u32,
        height: u32,
        target_x: u32,
        target_y: u32,
        template_w: u32,
        template_h: u32,
        search_radius: u32,
    ) -> (u32, u32) {
        if width <= template_w + 1 || height <= template_h + 1 {
            return (target_x, target_y);
        }
        let mut best_x = target_x.min(width - template_w - 1);
        let mut best_y = target_y.min(height - template_h - 1);
        let mut min_mad = u64::MAX;

        let min_sy = best_y.saturating_sub(search_radius);
        let max_sy = (best_y + search_radius).min(height - template_h - 1);
        let min_sx = best_x.saturating_sub(search_radius);
        let max_sx = (best_x + search_radius).min(width - template_w - 1);

        let src_x0 = best_x.min(width - template_w - 1);
        let src_y0 = best_y.min(height - template_h - 1);

        for sy in min_sy..=max_sy {
            for sx in min_sx..=max_sx {
                let mut current_mad = 0u64;
                for ty in (0..template_h).step_by(2) {
                    for tx in (0..template_w).step_by(2) {
                        let prev_idx = (((src_y0 + ty) * width + (src_x0 + tx)) * 4) as usize;
                        let curr_idx = (((sy + ty) * width + (sx + tx)) * 4) as usize;

                        if prev_idx + 2 < prev_frame.len() && curr_idx + 2 < curr_frame.len() {
                            let dr = (prev_frame[prev_idx] as i32 - curr_frame[curr_idx] as i32).unsigned_abs() as u64;
                            let dg = (prev_frame[prev_idx + 1] as i32 - curr_frame[curr_idx + 1] as i32).unsigned_abs() as u64;
                            let db = (prev_frame[prev_idx + 2] as i32 - curr_frame[curr_idx + 2] as i32).unsigned_abs() as u64;
                            current_mad += dr + dg + db;
                        }
                    }
                }
                if current_mad < min_mad {
                    min_mad = current_mad;
                    best_x = sx;
                    best_y = sy;
                }
            }
        }
        (best_x, best_y)
    }

    /// Track a normalized ROI `[cx_norm, cy_norm, w_norm, h_norm]` in `0.0..1.0` across
    /// `start_us..=end_us` on downscaled 320x180 frames. Returns `TrackedPoint` positions
    /// in FrameForge Transform percentage coordinates (`x, y` in `-50..+50`).
    pub fn track_clip_region(
        asset: &MediaAsset,
        start_us: i64,
        end_us: i64,
        step_us: i64,
        norm_roi: [f32; 4],
        search_radius_px: u32,
    ) -> Result<Vec<TrackedPoint>, String> {
        let tw = 320u32;
        let th = 180u32;
        let step = step_us.max(66_667); // ~15Hz max track rate for smooth accuracy
        let mut pool = FrameDecoderPool::default();

        let tpl_w = ((norm_roi[2] * tw as f32).round() as u32).clamp(16, 120);
        let tpl_h = ((norm_roi[3] * th as f32).round() as u32).clamp(16, 90);
        let mut cur_x = ((norm_roi[0] * tw as f32) - tpl_w as f32 * 0.5)
            .clamp(0.0, (tw - tpl_w - 1) as f32) as u32;
        let mut cur_y = ((norm_roi[1] * th as f32) - tpl_h as f32 * 0.5)
            .clamp(0.0, (th - tpl_h - 1) as f32) as u32;

        let mut prev_fb = pool.decode_asset_frame(asset, start_us, tw, th, true)?;
        let mut results = Vec::new();
        let to_pct = |px: u32, py: u32| -> (f32, f32) {
            let cx = (px as f32 + tpl_w as f32 * 0.5) / tw as f32;
            let cy = (py as f32 + tpl_h as f32 * 0.5) / th as f32;
            ((cx - 0.5) * 100.0, (cy - 0.5) * 100.0)
        };
        let (x0_pct, y0_pct) = to_pct(cur_x, cur_y);
        results.push(TrackedPoint {
            time_us: start_us,
            x: x0_pct,
            y: y0_pct,
        });

        let mut t = start_us + step;
        while t <= end_us {
            if let Ok(curr_fb) = pool.decode_asset_frame(asset, t, tw, th, true) {
                let (nx, ny) = Self::track_template_mad(
                    &prev_fb.data,
                    &curr_fb.data,
                    tw,
                    th,
                    cur_x,
                    cur_y,
                    tpl_w,
                    tpl_h,
                    search_radius_px.clamp(8, 64),
                );
                cur_x = nx;
                cur_y = ny;
                prev_fb = curr_fb;
                let (xp, yp) = to_pct(cur_x, cur_y);
                results.push(TrackedPoint {
                    time_us: t,
                    x: xp,
                    y: yp,
                });
            }
            t += step;
        }
        Ok(results)
    }

    /// Writes tracked points as `PositionX` / `PositionY` keyframes relative to `clip.source_in_us`
    /// onto any clip (overlay, text, sticker, or centered crop).
    pub fn apply_track_to_clip(clip: &mut Clip, points: &[TrackedPoint], stabilize_invert: bool) {
        if points.is_empty() {
            return;
        }
        let origin_x = points[0].x;
        let origin_y = points[0].y;
        clip.keyframes.retain(|k| {
            k.property != PropertyId::PositionX && k.property != PropertyId::PositionY
        });

        for pt in points {
            let rel_t = (pt.time_us - clip.source_in_us).max(0);
            let (vx, vy) = if stabilize_invert {
                (origin_x - pt.x, origin_y - pt.y)
            } else {
                (pt.x, pt.y)
            };
            upsert_float_keyframe(clip, PropertyId::PositionX, rel_t, vx, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::PositionY, rel_t, vy, Easing::Linear);
        }
        // Keep compiler happy if Keyframe/PropertyValue imported for re-export
        let _ = Keyframe {
            property: PropertyId::PositionX,
            time_us: 0,
            value: PropertyValue::Float(0.0),
            easing: Easing::Linear,
        };
    }
}
