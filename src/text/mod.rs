pub mod captions;
pub mod tts;

pub use captions::*;

use crate::playback::frame_source::FrameBuffer;
use crate::project::model::{TextAnimation, TextBlock, TextSpec};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use std::collections::HashMap;
use std::path::PathBuf;

pub struct FontCache {
    loaded: HashMap<String, FontArc>,
    available: Vec<(String, PathBuf)>,
}

impl Default for FontCache {
    fn default() -> Self {
        Self::new()
    }
}

impl FontCache {
    pub fn new() -> Self {
        let mut available = Vec::new();
        for (id, path) in [
            ("Manrope", "assets/fonts/Manrope-Regular.ttf"),
            ("BebasNeue", "assets/fonts/BebasNeue-Regular.ttf"),
            ("NotoSans", "assets/fonts/NotoSans-Regular.ttf"),
        ] {
            let p = PathBuf::from(path);
            if p.exists() {
                available.push((id.to_string(), p));
            }
        }

        // Enumerate standard Windows system TrueType fonts
        if let Ok(entries) = std::fs::read_dir(r"C:\Windows\Fonts") {
            let mut sys_fonts = Vec::new();
            for entry in entries.flatten() {
                let p = entry.path();
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    if ext.eq_ignore_ascii_case("ttf") {
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                            if !available.iter().any(|(n, _)| n.eq_ignore_ascii_case(stem)) {
                                sys_fonts.push((stem.to_string(), p));
                            }
                        }
                    }
                }
            }
            sys_fonts.sort_by(|a, b| a.0.cmp(&b.0));
            available.extend(sys_fonts.into_iter().take(60));
        }

        Self {
            loaded: HashMap::new(),
            available,
        }
    }

    pub fn available_font_ids(&self) -> Vec<String> {
        self.available.iter().map(|(n, _)| n.clone()).collect()
    }

    pub fn get_font(&mut self, font_id: &str) -> Option<&FontArc> {
        if !self.loaded.contains_key(font_id) {
            let path = self
                .available
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(font_id))
                .map(|(_, p)| p.clone())
                .or_else(|| self.available.first().map(|(_, p)| p.clone()));
            if let Some(p) = path {
                if let Ok(bytes) = std::fs::read(&p) {
                    if let Ok(font) = FontArc::try_from_vec(bytes) {
                        self.loaded.insert(font_id.to_string(), font);
                    }
                }
            }
        }
        self.loaded.get(font_id)
    }
}

pub fn render_text_spec_to_rgba(
    spec: &TextSpec,
    canvas_w: u32,
    canvas_h: u32,
    rel_us: i64,
    clip_dur_us: i64,
    fonts: &mut FontCache,
) -> FrameBuffer {
    let w = canvas_w.max(2);
    let h = canvas_h.max(2);
    let mut data = vec![0u8; (w * h * 4) as usize];

    let scale_factor = (h as f32 / 1080.0).max(0.25);
    let total_blocks = spec.blocks.len().max(1);
    let block_slot_h = (h as f32 * 0.6) / total_blocks as f32;

    for (bi, block) in spec.blocks.iter().enumerate() {
        let base_cy = (h as f32 * 0.5) + ((bi as f32) - (total_blocks as f32 - 1.0) * 0.5) * block_slot_h;
        render_text_block(
            &mut data,
            w,
            h,
            block,
            base_cy,
            scale_factor,
            rel_us,
            clip_dur_us,
            fonts,
        );
    }

    FrameBuffer {
        width: w,
        height: h,
        data,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_text_block(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    block: &TextBlock,
    base_cy: f32,
    scale_factor: f32,
    rel_us: i64,
    clip_dur_us: i64,
    fonts: &mut FontCache,
) {
    let Some(font) = fonts.get_font(&block.font_id).cloned() else {
        return;
    };

    let mut alpha_mul = 1.0f32;
    let mut off_x = 0.0f32;
    let mut off_y = 0.0f32;
    let mut anim_scale = 1.0f32;
    let mut visible_chars = usize::MAX;
    let mut wavy_amp = 0.0f32;
    let mut glitch_shift = 0.0f32;

    let in_t = if block.in_duration_us > 0 {
        (rel_us as f32 / block.in_duration_us as f32).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let rem_us = (clip_dur_us - rel_us).max(0);
    let out_t = if block.out_duration_us > 0 && rem_us < block.out_duration_us {
        (rem_us as f32 / block.out_duration_us as f32).clamp(0.0, 1.0)
    } else {
        1.0
    };

    match block.animation {
        TextAnimation::None => {}
        TextAnimation::Fade => {
            alpha_mul = in_t.min(out_t);
        }
        TextAnimation::Typewriter => {
            let total_c = block.text.chars().count().max(1);
            visible_chars = ((in_t * total_c as f32).ceil() as usize).max(1);
            alpha_mul = out_t;
        }
        TextAnimation::SlideUp => {
            let ease = 1.0 - (1.0 - in_t).powi(3);
            off_y = (1.0 - ease) * (h as f32 * 0.18);
            alpha_mul = in_t.min(out_t);
        }
        TextAnimation::SlideLeft => {
            let ease = 1.0 - (1.0 - in_t).powi(3);
            off_x = (1.0 - ease) * (w as f32 * 0.25);
            alpha_mul = in_t.min(out_t);
        }
        TextAnimation::Bounce => {
            let b = if in_t < 1.0 {
                (in_t * std::f32::consts::PI * 2.5).sin().abs() * (1.0 - in_t)
            } else {
                0.0
            };
            off_y = -b * (h as f32 * 0.08);
            alpha_mul = out_t;
        }
        TextAnimation::Pop => {
            let ease = if in_t < 0.7 {
                (in_t / 0.7) * 1.15
            } else {
                1.15 - ((in_t - 0.7) / 0.3) * 0.15
            };
            anim_scale = ease.max(0.05) * out_t.max(0.05);
            alpha_mul = in_t.min(out_t);
        }
        TextAnimation::Wavy => {
            wavy_amp = 10.0 * scale_factor;
            alpha_mul = out_t;
        }
        TextAnimation::Glitch => {
            let t_sec = rel_us as f32 / 1_000_000.0;
            if in_t < 1.0 || (t_sec * 12.0).sin() > 0.75 {
                glitch_shift = (t_sec * 63.0).sin() * 14.0 * scale_factor;
            }
            alpha_mul = out_t;
        }
    }

    if alpha_mul <= 0.005 {
        return;
    }

    let px_size = (block.size * scale_factor * anim_scale).clamp(8.0, 400.0);
    let scale = PxScale::from(px_size);
    let scaled_font = font.as_scaled(scale);
    let line_h = px_size * block.line_spacing.clamp(0.7, 3.0);

    let full_lines: Vec<String> = block.text.lines().map(|l| l.to_string()).collect();
    if full_lines.is_empty() {
        return;
    }

    // Measure lines for alignment and optional background pill
    let mut line_widths = Vec::with_capacity(full_lines.len());
    let mut max_line_w = 0.0f32;
    for line in &full_lines {
        let mut lw = 0.0f32;
        let mut prev_g = None;
        for ch in line.chars() {
            let gid = scaled_font.glyph_id(ch);
            if let Some(pg) = prev_g {
                lw += scaled_font.kern(pg, gid);
            }
            lw += scaled_font.h_advance(gid) + block.letter_spacing * scale_factor;
            prev_g = Some(gid);
        }
        max_line_w = max_line_w.max(lw);
        line_widths.push(lw);
    }

    let total_text_h = line_h * full_lines.len() as f32;
    let start_y = base_cy - total_text_h * 0.5 + off_y;

    // Background Pill
    if let Some(bg_col) = block.background_color {
        let pad = block.background_padding * scale_factor;
        let box_w = max_line_w + pad * 2.0;
        let box_h = total_text_h + pad * 1.4;
        let bx0 = ((w as f32 * 0.5 + off_x) - box_w * 0.5) as i32;
        let by0 = (start_y - pad * 0.7) as i32;
        let bx1 = (bx0 as f32 + box_w) as i32;
        let by1 = (by0 as f32 + box_h) as i32;
        let rad = block.background_radius * scale_factor;
        draw_rounded_rect(rgba, w, h, bx0, by0, bx1, by1, rad, bg_col, alpha_mul);
    }

    // Collect glyph positions
    let t_sec = rel_us as f32 / 1_000_000.0;
    let mut chars_emitted = 0usize;
    let mut glyphs_to_draw = Vec::new();

    for (li, line) in full_lines.iter().enumerate() {
        let lw = line_widths[li];
        let mut pen_x = match block.align.as_str() {
            "left" => w as f32 * 0.1 + off_x,
            "right" => w as f32 * 0.9 - lw + off_x,
            _ => (w as f32 - lw) * 0.5 + off_x,
        };
        let baseline_y = start_y + (li as f32) * line_h + scaled_font.ascent();
        let mut prev_g = None;

        for (ci, ch) in line.chars().enumerate() {
            if chars_emitted >= visible_chars {
                break;
            }
            chars_emitted += 1;
            let gid = scaled_font.glyph_id(ch);
            if let Some(pg) = prev_g {
                pen_x += scaled_font.kern(pg, gid);
            }
            let wave_dy = if wavy_amp > 0.0 {
                (t_sec * 8.0 + ci as f32 * 0.6).sin() * wavy_amp
            } else {
                0.0
            };
            let glyph = gid.with_scale_and_position(
                scale,
                ab_glyph::point(pen_x + glitch_shift, baseline_y + wave_dy),
            );
            pen_x += scaled_font.h_advance(gid) + block.letter_spacing * scale_factor;
            prev_g = Some(gid);
            glyphs_to_draw.push(glyph);
        }
    }

    // Pass 1: Drop Shadow
    if let Some(sh_col) = block.shadow_color {
        let sx = block.shadow_offset[0] * scale_factor;
        let sy = block.shadow_offset[1] * scale_factor;
        for g in &glyphs_to_draw {
            let mut sg = g.clone();
            sg.position.x += sx;
            sg.position.y += sy;
            if let Some(outlined) = font.outline_glyph(sg) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    blend_pixel_rgba(rgba, w, h, px, py, sh_col, cov * alpha_mul);
                });
            }
        }
    }

    // Pass 2: Outline Stroke
    if let Some(st_col) = block.stroke_color {
        let sw = (block.stroke_width * scale_factor).round().clamp(1.0, 6.0) as i32;
        for g in &glyphs_to_draw {
            if let Some(outlined) = font.outline_glyph(g.clone()) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    if cov < 0.2 {
                        return;
                    }
                    let bx = bounds.min.x as i32 + gx as i32;
                    let by = bounds.min.y as i32 + gy as i32;
                    for dy in -sw..=sw {
                        for dx in -sw..=sw {
                            if dx * dx + dy * dy <= sw * sw {
                                blend_pixel_rgba(rgba, w, h, bx + dx, by + dy, st_col, cov * alpha_mul);
                            }
                        }
                    }
                });
            }
        }
    }

    // Pass 3: Main Fill (solid or gradient)
    for g in glyphs_to_draw {
        if let Some(outlined) = font.outline_glyph(g) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                let fill = if let Some((c0, c1)) = block.gradient {
                    let t = ((py as f32 - start_y) / total_text_h.max(1.0)).clamp(0.0, 1.0);
                    [
                        c0[0] + (c1[0] - c0[0]) * t,
                        c0[1] + (c1[1] - c0[1]) * t,
                        c0[2] + (c1[2] - c0[2]) * t,
                        c0[3] + (c1[3] - c0[3]) * t,
                    ]
                } else {
                    block.color
                };
                blend_pixel_rgba(rgba, w, h, px, py, fill, cov * alpha_mul);
            });
        }
    }
}

#[inline]
pub fn blend_pixel_rgba(rgba: &mut [u8], w: u32, h: u32, x: i32, y: i32, col: [f32; 4], alpha: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let a = (col[3] * alpha).clamp(0.0, 1.0);
    if a <= 0.002 {
        return;
    }
    let idx = (y as usize * w as usize + x as usize) * 4;
    let inv = 1.0 - a;
    let da = rgba[idx + 3] as f32 / 255.0;
    let out_a = a + da * inv;
    if out_a > 0.001 {
        let dr = rgba[idx] as f32 / 255.0;
        let dg = rgba[idx + 1] as f32 / 255.0;
        let db = rgba[idx + 2] as f32 / 255.0;
        rgba[idx] = (((col[0] * a + dr * da * inv) / out_a).clamp(0.0, 1.0) * 255.0) as u8;
        rgba[idx + 1] = (((col[1] * a + dg * da * inv) / out_a).clamp(0.0, 1.0) * 255.0) as u8;
        rgba[idx + 2] = (((col[2] * a + db * da * inv) / out_a).clamp(0.0, 1.0) * 255.0) as u8;
        rgba[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0) as u8;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: f32,
    col: [f32; 4],
    alpha_mul: f32,
) {
    let r = radius.max(0.0);
    for y in y0.max(0)..y1.min(h as i32) {
        for x in x0.max(0)..x1.min(w as i32) {
            let mut inside = true;
            if r > 1.0 {
                let cx = if x < x0 + r as i32 {
                    Some((x0 as f32 + r) - x as f32)
                } else if x > x1 - r as i32 {
                    Some(x as f32 - (x1 as f32 - r))
                } else {
                    None
                };
                let cy = if y < y0 + r as i32 {
                    Some((y0 as f32 + r) - y as f32)
                } else if y > y1 - r as i32 {
                    Some(y as f32 - (y1 as f32 - r))
                } else {
                    None
                };
                if let (Some(dx), Some(dy)) = (cx, cy) {
                    if dx * dx + dy * dy > r * r {
                        inside = false;
                    }
                }
            }
            if inside {
                blend_pixel_rgba(rgba, w, h, x, y, col, alpha_mul);
            }
        }
    }
}

pub struct TitlePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub spec: TextSpec,
}

pub fn title_presets() -> Vec<TitlePreset> {
    let mk = |id: &'static str, name: &'static str, blocks: Vec<TextBlock>| TitlePreset {
        id,
        name,
        spec: TextSpec { blocks },
    };
    let b_bold = TextBlock {
        text: "FRAMEFORGE".into(),
        font_id: "BebasNeue".into(),
        size: 96.0,
        animation: TextAnimation::Pop,
        ..Default::default()
    };

    let b_lower_title = TextBlock {
        text: "Alex Rivera".into(),
        size: 54.0,
        align: "left".into(),
        background_color: Some([0.08, 0.09, 0.12, 0.85]),
        background_radius: 8.0,
        background_padding: 16.0,
        animation: TextAnimation::SlideLeft,
        ..Default::default()
    };

    let b_lower_sub = TextBlock {
        text: "Senior Film Editor".into(),
        size: 32.0,
        color: [0.95, 0.63, 0.24, 1.0],
        align: "left".into(),
        animation: TextAnimation::Fade,
        ..Default::default()
    };

    let make_simple = |txt: &str, font: &str, size: f32, col: [f32; 4], anim: TextAnimation, pill: Option<[f32; 4]>, grad: Option<([f32; 4], [f32; 4])>, stroke: Option<[f32; 4]>| {
        let b = TextBlock {
            text: txt.to_string(),
            font_id: font.to_string(),
            size,
            color: col,
            animation: anim,
            background_color: pill,
            background_radius: 10.0,
            background_padding: 14.0,
            gradient: grad,
            stroke_color: stroke,
            stroke_width: if stroke.is_some() { 3.0 } else { 0.0 },
            ..Default::default()
        };
        vec![b]
    };

    vec![
        mk("bold_opener", "Bold Opener", vec![b_bold]),
        mk("lower_third_pro", "Pro Lower Third", vec![b_lower_title, b_lower_sub]),
        mk("minimal_sub", "Minimal Subtitle", make_simple("Subtitle Line", "NotoSans", 42.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Fade, Some([0.0, 0.0, 0.0, 0.7]), None, None)),
        mk("typewriter_ch", "Typewriter Chapter", make_simple("CHAPTER ONE", "Manrope", 64.0, [0.95, 0.63, 0.24, 1.0], TextAnimation::Typewriter, None, None, None)),
        mk("amber_grad", "Amber Gradient Headline", make_simple("HIGHLIGHT", "BebasNeue", 110.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Pop, None, Some(([0.98, 0.72, 0.35, 1.0], [0.90, 0.28, 0.30, 1.0])), Some([0.05, 0.05, 0.05, 1.0]))),
        mk("credits_roll", "End Credits", make_simple("Directed & Edited\nwith FrameForge", "Manrope", 46.0, [0.92, 0.93, 0.95, 1.0], TextAnimation::SlideUp, None, None, None)),
        mk("cyber_glitch", "Cyber Glitch Title", make_simple("SYSTEM ONLINE", "BebasNeue", 88.0, [0.3, 0.95, 0.85, 1.0], TextAnimation::Glitch, None, None, Some([0.85, 0.2, 0.5, 1.0]))),
        mk("bounce_callout", "Bounce Callout", make_simple("WATCH THIS!", "BebasNeue", 76.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Bounce, Some([0.95, 0.63, 0.24, 0.95]), None, None)),
        mk("wavy_vibe", "Wavy Lyric", make_simple("Feel the Rhythm", "Manrope", 58.0, [0.85, 0.65, 1.0, 1.0], TextAnimation::Wavy, None, None, Some([0.1, 0.05, 0.2, 1.0]))),
        mk("doc_card", "Documentary Card", make_simple("SAN FRANCISCO • 2026", "Manrope", 40.0, [0.95, 0.95, 0.95, 1.0], TextAnimation::Fade, Some([0.1, 0.12, 0.15, 0.8]), None, None)),
        mk("sports_slam", "Sports Slam", make_simple("CHAMPIONSHIP", "BebasNeue", 104.0, [1.0, 0.95, 0.2, 1.0], TextAnimation::Pop, None, None, Some([0.0, 0.0, 0.0, 1.0]))),
        mk("vlog_badge", "Vlog Pill Badge", make_simple("DAILY VLOG #12", "Manrope", 44.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::SlideUp, Some([0.54, 0.36, 0.96, 0.92]), None, None)),
        mk("breaking_bar", "News Banner", make_simple("BREAKING UPDATE", "BebasNeue", 64.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::SlideLeft, Some([0.85, 0.22, 0.25, 0.95]), None, None)),
        mk("cinema_serif", "Cinema Opener", make_simple("A NEW HORIZON", "Manrope", 68.0, [0.92, 0.92, 0.94, 1.0], TextAnimation::Fade, None, None, None)),
        mk("review_quote", "Pull Quote", make_simple("\"Unmatched native speed.\"", "Manrope", 48.0, [0.95, 0.63, 0.24, 1.0], TextAnimation::Fade, None, None, None)),
        mk("countdown", "Timer / Stamp", make_simple("00:05", "BebasNeue", 96.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Pop, Some([0.1, 0.11, 0.14, 0.75]), None, None)),
        mk("tutorial_step", "Tutorial Step Pill", make_simple("STEP 1: IMPORT", "Manrope", 42.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::SlideLeft, Some([0.18, 0.44, 0.37, 0.92]), None, None)),
        mk("podcast_name", "Podcast Guest Tag", make_simple("GUEST: DR. CHEN", "Manrope", 38.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::SlideUp, Some([0.24, 0.35, 0.50, 0.90]), None, None)),
        mk("gamer_hud", "Arcade HUD", make_simple("LEVEL UP!", "BebasNeue", 82.0, [0.4, 1.0, 0.5, 1.0], TextAnimation::Bounce, None, None, Some([0.0, 0.2, 0.0, 1.0]))),
        mk("sunset_grad", "Sunset Title", make_simple("GOLDEN HOUR", "BebasNeue", 92.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Fade, None, Some(([1.0, 0.85, 0.3, 1.0], [0.95, 0.35, 0.55, 1.0])), None)),
        mk("ocean_grad", "Ocean Title", make_simple("DEEP BLUE", "BebasNeue", 92.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::SlideUp, None, Some(([0.3, 0.9, 1.0, 1.0], [0.2, 0.4, 0.95, 1.0])), None)),
        mk("outline_clean", "Hollow Outline", make_simple("STUDIO CUT", "BebasNeue", 98.0, [1.0, 1.0, 1.0, 0.2], TextAnimation::Pop, None, None, Some([1.0, 1.0, 1.0, 1.0]))),
        mk("caption_yellow", "Classic Cinema Sub", make_simple("Dialogue caption line", "NotoSans", 44.0, [1.0, 0.92, 0.35, 1.0], TextAnimation::None, None, None, Some([0.0, 0.0, 0.0, 1.0]))),
        mk("caption_bold_box", "Social Caption Box", make_simple("BOLD CAPTION", "BebasNeue", 60.0, [0.05, 0.05, 0.05, 1.0], TextAnimation::Pop, Some([0.95, 0.63, 0.24, 0.98]), None, None)),
        mk("chapter_clean", "Minimal Chapter", make_simple("PART II", "Manrope", 52.0, [0.9, 0.92, 0.95, 1.0], TextAnimation::Fade, None, None, None)),
        mk("tech_spec", "Spec Sheet Tag", make_simple("4K • 60FPS • HDR", "Manrope", 36.0, [0.95, 0.63, 0.24, 1.0], TextAnimation::Typewriter, Some([0.08, 0.09, 0.11, 0.85]), None, None)),
        mk("travel_loc", "Travel Location", make_simple("KYOTO, JAPAN", "BebasNeue", 78.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::SlideUp, None, None, None)),
        mk("outro_thanks", "Thanks For Watching", make_simple("THANKS FOR WATCHING", "BebasNeue", 72.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Fade, None, None, None)),
        mk("subscribe_pill", "Subscribe Callout", make_simple("SUBSCRIBE FOR MORE", "Manrope", 38.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Bounce, Some([0.90, 0.28, 0.30, 0.95]), None, None)),
        mk("product_price", "Product Tag", make_simple("PRO EDITION", "Manrope", 42.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Pop, Some([0.12, 0.14, 0.18, 0.9]), None, None)),
        mk("flash_title", "Flash Intro", make_simple("READY?", "BebasNeue", 112.0, [1.0, 1.0, 1.0, 1.0], TextAnimation::Glitch, None, None, None)),
        mk("minimal_watermark", "Corner Signature", make_simple("@FrameForgeStudio", "Manrope", 28.0, [1.0, 1.0, 1.0, 0.65], TextAnimation::None, None, None, None)),
    ]
}
