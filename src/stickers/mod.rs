use crate::playback::frame_source::FrameBuffer;
use crate::project::model::StickerSpec;
use crate::text::{blend_pixel_rgba, FontCache};
use image::codecs::gif::GifDecoder;
use image::AnimationDecoder;
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

pub struct StickerItem {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
}

pub struct StickerLibrary;

impl StickerLibrary {
    pub fn load_bundled_stickers() -> Vec<StickerItem> {
        let mut items = Vec::new();
        let dir = Path::new("assets/stickers");
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if matches!(ext.to_lowercase().as_str(), "svg" | "png" | "gif" | "webp") {
                        let stem = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("sticker")
                            .to_string();
                        let name = stem.replace('_', " ");
                        items.push(StickerItem {
                            id: stem,
                            name,
                            path,
                        });
                    }
                }
            }
        }
        items.sort_by(|a, b| a.name.cmp(&b.name));
        items
    }
}

pub struct StickerCache {
    static_frames: HashMap<(PathBuf, u32), FrameBuffer>,
    gif_frames: HashMap<PathBuf, Vec<(FrameBuffer, i64)>>, // (frame, delay_us)
}

impl Default for StickerCache {
    fn default() -> Self {
        Self::new()
    }
}

impl StickerCache {
    pub fn new() -> Self {
        Self {
            static_frames: HashMap::new(),
            gif_frames: HashMap::new(),
        }
    }

    pub fn render_sticker_frame(
        &mut self,
        spec: &StickerSpec,
        target_size: u32,
        rel_us: i64,
        fonts: &mut FontCache,
    ) -> FrameBuffer {
        let size = target_size.clamp(64, 512);
        let ext = spec
            .path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        if ext == "gif" {
            if !self.gif_frames.contains_key(&spec.path) {
                if let Ok(frames) = decode_gif_frames(&spec.path) {
                    self.gif_frames.insert(spec.path.clone(), frames);
                }
            }
            if let Some(frames) = self.gif_frames.get(&spec.path) {
                if !frames.is_empty() {
                    let total_us: i64 = frames.iter().map(|(_, d)| *d).sum::<i64>().max(100_000);
                    let mut t = rel_us.rem_euclid(total_us);
                    for (fb, delay) in frames {
                        if t < *delay {
                            return fb.clone();
                        }
                        t -= *delay;
                    }
                    return frames[0].0.clone();
                }
            }
        }

        let key = (spec.path.clone(), size);
        if let Some(cached) = self.static_frames.get(&key) {
            return cached.clone();
        }

        let fb = if ext == "svg" {
            rasterize_svg_file(&spec.path, size, fonts).unwrap_or_else(|| fallback_badge(size))
        } else if let Ok(img) = image::open(&spec.path) {
            let resized = img
                .resize(size, size, image::imageops::FilterType::Triangle)
                .to_rgba8();
            FrameBuffer {
                width: resized.width(),
                height: resized.height(),
                data: resized.into_raw(),
            }
        } else {
            fallback_badge(size)
        };

        self.static_frames.insert(key, fb.clone());
        fb
    }
}

fn decode_gif_frames(path: &Path) -> Result<Vec<(FrameBuffer, i64)>, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let dec = GifDecoder::new(BufReader::new(f)).map_err(|e| e.to_string())?;
    let frames = dec.into_frames().collect_frames().map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(frames.len());
    for fr in frames {
        let (num, den) = fr.delay().numer_denom_ms();
        let delay_ms = if den > 0 { num as f64 / den as f64 } else { 100.0 };
        let delay_us = (delay_ms.max(20.0) * 1000.0) as i64;
        let rgba = fr.into_buffer();
        out.push((
            FrameBuffer {
                width: rgba.width(),
                height: rgba.height(),
                data: rgba.into_raw(),
            },
            delay_us,
        ));
    }
    Ok(out)
}

fn fallback_badge(size: u32) -> FrameBuffer {
    let mut data = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 * 0.5;
    let r2 = (size as f32 * 0.42).powi(2);
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            if dx * dx + dy * dy <= r2 {
                let i = (y as usize * size as usize + x as usize) * 4;
                data[i] = 242;
                data[i + 1] = 160;
                data[i + 2] = 61;
                data[i + 3] = 255;
            }
        }
    }
    FrameBuffer {
        width: size,
        height: size,
        data,
    }
}

/// Lightweight SVG rasterizer supporting 100x100 viewBox `<rect>`, `<circle>`, `<ellipse>`,
/// `<polygon>`, `<path>`, `<line>`, and `<text>` for bundled FrameForge stickers.
pub fn rasterize_svg_file(path: &Path, size: u32, fonts: &mut FontCache) -> Option<FrameBuffer> {
    let svg = std::fs::read_to_string(path).ok()?;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let scale = size as f32 / 100.0;

    let mut pos = 0usize;
    while let Some(lt) = svg[pos..].find('<') {
        let start = pos + lt;
        let Some(gt) = svg[start..].find('>') else { break };
        let tag = &svg[start + 1..start + gt];
        pos = start + gt + 1;

        if tag.starts_with('/') || tag.starts_with("svg") || tag.starts_with('?') {
            continue;
        }
        let fill_col = parse_attr(tag, "fill")
            .and_then(parse_hex_color)
            .unwrap_or([0.95, 0.63, 0.24, 1.0]);
        let stroke_col = parse_attr(tag, "stroke").and_then(parse_hex_color);
        let fill_none = parse_attr(tag, "fill") == Some("none");

        if tag.starts_with("rect") {
            let x = parse_f32_attr(tag, "x", 0.0) * scale;
            let y = parse_f32_attr(tag, "y", 0.0) * scale;
            let rw = parse_f32_attr(tag, "width", 50.0) * scale;
            let rh = parse_f32_attr(tag, "height", 50.0) * scale;
            if !fill_none {
                for py in (y as i32).max(0)..((y + rh) as i32).min(size as i32) {
                    for px in (x as i32).max(0)..((x + rw) as i32).min(size as i32) {
                        blend_pixel_rgba(&mut rgba, size, size, px, py, fill_col, 1.0);
                    }
                }
            }
        } else if tag.starts_with("circle") {
            let cx = parse_f32_attr(tag, "cx", 50.0) * scale;
            let cy = parse_f32_attr(tag, "cy", 50.0) * scale;
            let r = parse_f32_attr(tag, "r", 30.0) * scale;
            let sw = parse_f32_attr(tag, "stroke-width", 4.0) * scale;
            for py in 0..size as i32 {
                for px in 0..size as i32 {
                    let d = ((px as f32 - cx).powi(2) + (py as f32 - cy).powi(2)).sqrt();
                    if !fill_none && d <= r {
                        blend_pixel_rgba(&mut rgba, size, size, px, py, fill_col, 1.0);
                    }
                    if let Some(sc) = stroke_col {
                        if (d - r).abs() <= sw * 0.5 {
                            blend_pixel_rgba(&mut rgba, size, size, px, py, sc, 1.0);
                        }
                    }
                }
            }
        } else if tag.starts_with("ellipse") {
            let cx = parse_f32_attr(tag, "cx", 50.0) * scale;
            let cy = parse_f32_attr(tag, "cy", 50.0) * scale;
            let rx = parse_f32_attr(tag, "rx", 30.0) * scale;
            let ry = parse_f32_attr(tag, "ry", 20.0) * scale;
            for py in 0..size as i32 {
                for px in 0..size as i32 {
                    let nx = (px as f32 - cx) / rx.max(1.0);
                    let ny = (py as f32 - cy) / ry.max(1.0);
                    if !fill_none && nx * nx + ny * ny <= 1.0 {
                        blend_pixel_rgba(&mut rgba, size, size, px, py, fill_col, 1.0);
                    }
                }
            }
        } else if tag.starts_with("polygon") {
            if let Some(pts_str) = parse_attr(tag, "points") {
                let pts = parse_points_list(pts_str, scale);
                if !fill_none && pts.len() >= 3 {
                    fill_polygon(&mut rgba, size, &pts, fill_col);
                }
                if let Some(sc) = stroke_col {
                    stroke_polyline(&mut rgba, size, &pts, sc, 3.0 * scale, true);
                }
            }
        } else if tag.starts_with("path") {
            if let Some(d_str) = parse_attr(tag, "d") {
                let pts = flatten_svg_path(d_str, scale);
                if !fill_none && pts.len() >= 3 {
                    fill_polygon(&mut rgba, size, &pts, fill_col);
                }
                if let Some(sc) = stroke_col {
                    let sw = parse_f32_attr(tag, "stroke-width", 4.0) * scale;
                    stroke_polyline(&mut rgba, size, &pts, sc, sw, false);
                }
            }
        } else if tag.starts_with("line") {
            if let Some(sc) = stroke_col {
                let x1 = parse_f32_attr(tag, "x1", 0.0) * scale;
                let y1 = parse_f32_attr(tag, "y1", 0.0) * scale;
                let x2 = parse_f32_attr(tag, "x2", 100.0) * scale;
                let y2 = parse_f32_attr(tag, "y2", 100.0) * scale;
                let sw = parse_f32_attr(tag, "stroke-width", 4.0) * scale;
                stroke_polyline(&mut rgba, size, &[(x1, y1), (x2, y2)], sc, sw, false);
            }
        } else if tag.starts_with("text") {
            if let Some(end_tag) = svg[pos..].find("</text>") {
                let content = svg[pos..pos + end_tag].trim().to_string();
                let block = crate::project::model::TextBlock {
                    text: content,
                    font_id: "BebasNeue".to_string(),
                    size: parse_f32_attr(tag, "font-size", 22.0) * 8.0,
                    color: fill_col,
                    shadow_color: None,
                    ..Default::default()
                };
                let fb = crate::text::render_text_spec_to_rgba(
                    &crate::project::model::TextSpec { blocks: vec![block] },
                    size,
                    size,
                    0,
                    1_000_000,
                    fonts,
                );
                for i in (0..rgba.len()).step_by(4) {
                    if fb.data[i + 3] > 0 {
                        let c = [
                            fb.data[i] as f32 / 255.0,
                            fb.data[i + 1] as f32 / 255.0,
                            fb.data[i + 2] as f32 / 255.0,
                            1.0,
                        ];
                        let idx = i / 4;
                        blend_pixel_rgba(
                            &mut rgba,
                            size,
                            size,
                            (idx % size as usize) as i32,
                            (idx / size as usize) as i32,
                            c,
                            fb.data[i + 3] as f32 / 255.0,
                        );
                    }
                }
            }
        }
    }

    Some(FrameBuffer {
        width: size,
        height: size,
        data: rgba,
    })
}

fn parse_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{}=\"", name);
    let idx = tag.find(&needle)?;
    let rest = &tag[idx + needle.len()..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn parse_f32_attr(tag: &str, name: &str, default: f32) -> f32 {
    parse_attr(tag, name)
        .and_then(|s| s.trim_end_matches("px").parse::<f32>().ok())
        .unwrap_or(default)
}

fn parse_hex_color(s: &str) -> Option<[f32; 4]> {
    let hex = s.strip_prefix('#')?;
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.0;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.0;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.0;
        Some([r, g, b, 1.0])
    } else {
        None
    }
}

fn parse_points_list(s: &str, scale: f32) -> Vec<(f32, f32)> {
    let nums: Vec<f32> = s
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse::<f32>().ok())
        .collect();
    nums.as_chunks::<2>().0.iter()
        .map(|c| (c[0] * scale, c[1] * scale))
        .collect()
}

fn flatten_svg_path(d: &str, scale: f32) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    let spaced = d
        .replace(',', " ")
        .replace('M', " M ")
        .replace('L', " L ")
        .replace('Q', " Q ")
        .replace('C', " C ")
        .replace(['Z', 'z'], " Z ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut i = 0;
    let mut cmd = "L";
    let mut cur = (0.0f32, 0.0f32);
    while i < tokens.len() {
        let tok = tokens[i];
        if matches!(tok, "M" | "L" | "Q" | "C" | "Z") {
            cmd = tok;
            i += 1;
            continue;
        }
        match cmd {
            "M" | "L" if i + 1 < tokens.len() => {
                if let (Ok(x), Ok(y)) = (tokens[i].parse::<f32>(), tokens[i + 1].parse::<f32>()) {
                    cur = (x * scale, y * scale);
                    pts.push(cur);
                }
                i += 2;
                cmd = "L";
            }
            "Q" if i + 3 < tokens.len() => {
                if let (Ok(cx), Ok(cy), Ok(ex), Ok(ey)) = (
                    tokens[i].parse::<f32>(),
                    tokens[i + 1].parse::<f32>(),
                    tokens[i + 2].parse::<f32>(),
                    tokens[i + 3].parse::<f32>(),
                ) {
                    let p0 = cur;
                    let p1 = (cx * scale, cy * scale);
                    let p2 = (ex * scale, ey * scale);
                    for s in 1..=8 {
                        let t = s as f32 / 8.0;
                        let inv = 1.0 - t;
                        let x = inv * inv * p0.0 + 2.0 * inv * t * p1.0 + t * t * p2.0;
                        let y = inv * inv * p0.1 + 2.0 * inv * t * p1.1 + t * t * p2.1;
                        pts.push((x, y));
                    }
                    cur = p2;
                }
                i += 4;
            }
            _ => {
                i += 1;
            }
        }
    }
    pts
}

fn fill_polygon(rgba: &mut [u8], size: u32, pts: &[(f32, f32)], col: [f32; 4]) {
    let n = pts.len();
    for py in 0..size {
        let fy = py as f32 + 0.5;
        let mut xs = Vec::new();
        for i in 0..n {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % n];
            if (y0 <= fy && y1 > fy) || (y1 <= fy && y0 > fy) {
                let x = x0 + (fy - y0) / (y1 - y0) * (x1 - x0);
                xs.push(x);
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.as_chunks::<2>().0 {
            let x_start = (pair[0].floor() as i32).max(0);
            let x_end = (pair[1].ceil() as i32).min(size as i32 - 1);
            for px in x_start..=x_end {
                blend_pixel_rgba(rgba, size, size, px, py as i32, col, 1.0);
            }
        }
    }
}

fn stroke_polyline(rgba: &mut [u8], size: u32, pts: &[(f32, f32)], col: [f32; 4], width: f32, closed: bool) {
    if pts.len() < 2 {
        return;
    }
    let rad = (width * 0.5).max(1.0);
    let segs = if closed { pts.len() } else { pts.len() - 1 };
    for i in 0..segs {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % pts.len()];
        let steps = ((x1 - x0).hypot(y1 - y0).ceil() as i32).max(1);
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let cx = x0 + (x1 - x0) * t;
            let cy = y0 + (y1 - y0) * t;
            let r_i = rad.ceil() as i32;
            for dy in -r_i..=r_i {
                for dx in -r_i..=r_i {
                    if (dx * dx + dy * dy) as f32 <= rad * rad {
                        blend_pixel_rgba(rgba, size, size, cx as i32 + dx, cy as i32 + dy, col, 1.0);
                    }
                }
            }
        }
    }
}
