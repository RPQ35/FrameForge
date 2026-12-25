pub fn us_to_timecode(us: i64, fps: f64) -> String {
    let safe_fps = if fps <= 0.0 { 30.0 } else { fps };
    let total_seconds = (us.max(0) as f64) / 1_000_000.0;
    
    let hours = (total_seconds / 3600.0).floor() as u32;
    let rem = total_seconds - (hours as f64 * 3600.0);
    let minutes = (rem / 60.0).floor() as u32;
    let seconds = (rem - (minutes as f64 * 60.0)).floor() as u32;
    let sec_fraction = rem - (minutes as f64 * 60.0) - (seconds as f64);
    let frames = (sec_fraction * safe_fps).floor() as u32;
    
    format!("{:02}:{:02}:{:02}:{:02}", hours, minutes, seconds, frames)
}

pub fn timecode_to_us(tc: &str, fps: f64) -> Option<i64> {
    let parts: Vec<&str> = tc.trim().split(':').collect();
    if parts.len() != 4 {
        return None;
    }
    let h: u32 = parts[0].parse().ok()?;
    let m: u32 = parts[1].parse().ok()?;
    let s: u32 = parts[2].parse().ok()?;
    let f: u32 = parts[3].parse().ok()?;
    
    let safe_fps = if fps <= 0.0 { 30.0 } else { fps };
    let total_sec = (h as f64 * 3600.0) + (m as f64 * 60.0) + (s as f64) + ((f as f64) / safe_fps);
    Some((total_sec * 1_000_000.0) as i64)
}

pub fn us_to_frames(us: i64, fps: f64) -> i64 {
    let safe_fps = if fps <= 0.0 { 30.0 } else { fps };
    ((us as f64 / 1_000_000.0) * safe_fps).round() as i64
}

pub fn frames_to_us(frames: i64, fps: f64) -> i64 {
    let safe_fps = if fps <= 0.0 { 30.0 } else { fps };
    ((frames as f64 / safe_fps) * 1_000_000.0).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timecode_roundtrip() {
        let fps = 30.0;
        let us = 3_661_500_000; // 1 hour, 1 min, 1 sec, 15 frames
        let tc = us_to_timecode(us, fps);
        assert_eq!(tc, "01:01:01:15");
        let parsed = timecode_to_us(&tc, fps).unwrap();
        // Allow a frame quantization difference
        assert!((parsed - us).abs() <= 33_334);
    }
}
