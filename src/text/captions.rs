use crate::playback::frame_source::FrameBuffer;
use crate::project::model::{CaptionSegment, CaptionTrack, TextBlock, TextSpec};
use crate::render::CompositeLayer;
use crate::text::{render_text_spec_to_rgba, FontCache};
use serde_json::Value;
use std::path::Path;

pub fn export_srt(segments: &[CaptionSegment], out_path: &Path) -> Result<(), std::io::Error> {
    let mut out = String::new();
    for (i, seg) in segments.iter().enumerate() {
        out.push_str(&format!("{}\n", i + 1));
        out.push_str(&format!(
            "{} --> {}\n",
            format_srt_time(seg.start_us),
            format_srt_time(seg.end_us)
        ));
        out.push_str(&format!("{}\n\n", seg.text));
    }
    std::fs::write(out_path, out)
}

pub fn import_srt(path: &Path) -> Result<Vec<CaptionSegment>, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("Failed reading SRT: {}", e))?;
    let mut segments = Vec::new();
    let normalized = content.replace("\r\n", "\n");
    for block in normalized.split("\n\n") {
        let lines: Vec<&str> = block.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
        if lines.len() < 2 {
            continue;
        }
        let time_line_idx = if lines[0].contains("-->") { 0 } else { 1 };
        if time_line_idx >= lines.len() || !lines[time_line_idx].contains("-->") {
            continue;
        }
        let parts: Vec<&str> = lines[time_line_idx].split("-->").collect();
        if parts.len() != 2 {
            continue;
        }
        if let (Some(s), Some(e)) = (parse_srt_time(parts[0].trim()), parse_srt_time(parts[1].trim())) {
            let text = lines[time_line_idx + 1..].join("\n");
            let style = TextBlock {
                font_id: "NotoSans".to_string(),
                size: 42.0,
                background_color: Some([0.05, 0.06, 0.08, 0.78]),
                background_radius: 8.0,
                background_padding: 12.0,
                ..Default::default()
            };
            segments.push(CaptionSegment {
                start_us: s,
                end_us: e,
                text,
                style,
            });
        }
    }
    Ok(segments)
}

pub fn export_ass(segments: &[CaptionSegment], width: u32, height: u32, out_path: &Path) -> Result<(), std::io::Error> {
    let mut out = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
         Style: Default,Noto Sans,42,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,1,2,20,20,40,1\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
        width, height
    );
    for seg in segments {
        let text_esc = seg.text.replace('\n', "\\N");
        out.push_str(&format!(
            "Dialogue: 0,{},{},Default,,0,0,0,,{}\n",
            format_ass_time(seg.start_us),
            format_ass_time(seg.end_us),
            text_esc
        ));
    }
    std::fs::write(out_path, out)
}

pub fn import_ass(path: &Path) -> Result<Vec<CaptionSegment>, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("Failed reading ASS: {}", e))?;
    let mut segments = Vec::new();
    for line in content.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Dialogue:") {
            let parts: Vec<&str> = rest.splitn(10, ',').collect();
            if parts.len() == 10 {
                if let (Some(s), Some(e)) = (parse_ass_time(parts[1].trim()), parse_ass_time(parts[2].trim())) {
                    let style = TextBlock {
                        font_id: "NotoSans".to_string(),
                        size: 42.0,
                        ..Default::default()
                    };
                    segments.push(CaptionSegment {
                        start_us: s,
                        end_us: e,
                        text: parts[9].replace("\\N", "\n"),
                        style,
                    });
                }
            }
        }
    }
    Ok(segments)
}

pub fn parse_whisper_json(json_str: &str) -> Result<Vec<CaptionSegment>, String> {
    let v: Value = serde_json::from_str(json_str).map_err(|e| format!("Whisper JSON error: {}", e))?;
    let mut segments = Vec::new();
    let arr = v
        .get("transcription")
        .or_else(|| v.get("segments"))
        .and_then(|s| s.as_array())
        .ok_or_else(|| "Missing transcription/segments array in whisper JSON".to_string())?;

    for item in arr {
        let text = item.get("text").and_then(|t| t.as_str()).unwrap_or("").trim().to_string();
        if text.is_empty() {
            continue;
        }
        let (start_us, end_us) = if let Some(offsets) = item.get("offsets") {
            let from_ms = offsets.get("from").and_then(|x| x.as_i64()).unwrap_or(0);
            let to_ms = offsets.get("to").and_then(|x| x.as_i64()).unwrap_or(from_ms + 1500);
            (from_ms * 1000, to_ms * 1000)
        } else {
            let start_s = item.get("start").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let end_s = item.get("end").and_then(|x| x.as_f64()).unwrap_or(start_s + 1.5);
            ((start_s * 1_000_000.0) as i64, (end_s * 1_000_000.0) as i64)
        };
        let style = TextBlock {
            font_id: "NotoSans".to_string(),
            size: 42.0,
            background_color: Some([0.05, 0.06, 0.08, 0.78]),
            background_radius: 8.0,
            background_padding: 10.0,
            ..Default::default()
        };
        segments.push(CaptionSegment {
            start_us,
            end_us: end_us.max(start_us + 200_000),
            text,
            style,
        });
    }
    Ok(segments)
}

pub fn split_caption_segment(track: &mut CaptionTrack, idx: usize) {
    if idx >= track.segments.len() {
        return;
    }
    let seg = track.segments[idx].clone();
    let mid_us = (seg.start_us + seg.end_us) / 2;
    let words: Vec<&str> = seg.text.split_whitespace().collect();
    let split_w = (words.len() / 2).max(1);
    let left_txt = if words.len() > 1 {
        words[..split_w].join(" ")
    } else {
        seg.text.clone()
    };
    let right_txt = if words.len() > 1 {
        words[split_w..].join(" ")
    } else {
        seg.text.clone()
    };
    track.segments[idx].end_us = mid_us;
    track.segments[idx].text = left_txt;
    let mut right = seg;
    right.start_us = mid_us;
    right.text = right_txt;
    track.segments.insert(idx + 1, right);
}

pub fn merge_caption_with_next(track: &mut CaptionTrack, idx: usize) {
    if idx + 1 >= track.segments.len() {
        return;
    }
    let next = track.segments.remove(idx + 1);
    track.segments[idx].end_us = track.segments[idx].end_us.max(next.end_us);
    track.segments[idx].text = format!("{} {}", track.segments[idx].text, next.text);
}

pub fn batch_apply_caption_style(track: &mut CaptionTrack, template: &TextBlock) {
    for seg in &mut track.segments {
        let orig_text = seg.text.clone();
        seg.style = template.clone();
        seg.style.text = orig_text;
    }
}

pub fn render_active_caption_layer(
    captions: &CaptionTrack,
    time_us: i64,
    w: u32,
    h: u32,
    fonts: &mut FontCache,
) -> Option<CompositeLayer> {
    let seg = captions
        .segments
        .iter()
        .find(|s| time_us >= s.start_us && time_us < s.end_us)?;
    let mut block = seg.style.clone();
    block.text = seg.text.clone();
    let spec = TextSpec { blocks: vec![block] };
    let fb: FrameBuffer = render_text_spec_to_rgba(
        &spec,
        w,
        h,
        time_us - seg.start_us,
        (seg.end_us - seg.start_us).max(100_000),
        fonts,
    );
    let tf = crate::project::model::Transform {
        y: 32.0,
        ..Default::default()
    };
    Some(CompositeLayer {
        frame: fb,
        transform: tf,
        opacity: 1.0,
        blend_mode: crate::project::model::BlendMode::Normal,
        chroma_key: Default::default(),
    })
}

fn format_srt_time(us: i64) -> String {
    let total_ms = (us / 1000).max(0);
    let ms = total_ms % 1000;
    let s = (total_ms / 1000) % 60;
    let m = (total_ms / 60_000) % 60;
    let h = total_ms / 3_600_000;
    format!("{:02}:{:02}:{:02},{:03}", h, m, s, ms)
}

fn parse_srt_time(s: &str) -> Option<i64> {
    let s = s.replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec: f64 = parts[2].parse().ok()?;
    Some(((h * 3600.0 + m * 60.0 + sec) * 1_000_000.0) as i64)
}

fn format_ass_time(us: i64) -> String {
    let total_cs = (us / 10_000).max(0);
    let cs = total_cs % 100;
    let s = (total_cs / 100) % 60;
    let m = (total_cs / 6000) % 60;
    let h = total_cs / 360_000;
    format!("{}:{:02}:{:02}.{:02}", h, m, s, cs)
}

fn parse_ass_time(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec: f64 = parts[2].parse().ok()?;
    Some(((h * 3600.0 + m * 60.0 + sec) * 1_000_000.0) as i64)
}
