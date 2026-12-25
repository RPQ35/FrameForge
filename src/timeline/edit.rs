use crate::project::model::{
    Clip, Marker, Project, SpeedMode, Track, TrackKind,
};

pub fn split_clip_at_time(track: &mut Track, clip_id: &str, split_time_us: i64) -> bool {
    if track.locked {
        return false;
    }
    if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
        let clip = &track.clips[pos];
        let clip_start = clip.timeline_start_us;
        let clip_end = clip_start + clip.duration_us;

        if split_time_us > clip_start + 10_000 && split_time_us < clip_end - 10_000 {
            let offset_us = split_time_us - clip_start;
            let rate = match clip.speed.mode {
                SpeedMode::Constant { rate } => rate as f64,
                _ => 1.0,
            };
            let src_offset_us = (offset_us as f64 * rate) as i64;

            let mut left = clip.clone();
            let mut right = clip.clone();

            right.id = uuid::Uuid::new_v4().to_string();

            left.duration_us = offset_us;
            left.source_out_us = (left.source_in_us + src_offset_us).min(clip.source_out_us);

            right.timeline_start_us = split_time_us;
            right.duration_us = clip.duration_us - offset_us;
            right.source_in_us = left.source_out_us;

            track.clips.remove(pos);
            track.clips.insert(pos, right);
            track.clips.insert(pos, left);
            return true;
        }
    }
    false
}

pub fn split_at_playhead(
    project: &mut Project,
    playhead_us: i64,
    selected_clip_id: Option<&str>,
) -> usize {
    let mut split_count = 0usize;
    if let Some(sel_id) = selected_clip_id {
        for track in &mut project.tracks {
            if split_clip_at_time(track, sel_id, playhead_us) {
                return 1;
            }
        }
    }

    for track in &mut project.tracks {
        if track.locked {
            continue;
        }
        let ids: Vec<String> = track
            .clips
            .iter()
            .filter(|c| {
                playhead_us > c.timeline_start_us + 10_000
                    && playhead_us < c.timeline_start_us + c.duration_us - 10_000
            })
            .map(|c| c.id.clone())
            .collect();
        for id in ids {
            if split_clip_at_time(track, &id, playhead_us) {
                split_count += 1;
            }
        }
    }
    split_count
}

pub fn ripple_delete_clip(track: &mut Track, clip_id: &str) -> bool {
    if track.locked {
        return false;
    }
    if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
        let removed = track.clips.remove(pos);
        let removed_end = removed.timeline_start_us + removed.duration_us;
        let gap = removed.duration_us;
        for c in &mut track.clips {
            if c.timeline_start_us >= removed_end - 1_000 {
                c.timeline_start_us = (c.timeline_start_us - gap).max(0);
            }
        }
        return true;
    }
    false
}

pub fn lift_delete_clip(track: &mut Track, clip_id: &str) -> bool {
    if track.locked {
        return false;
    }
    if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
        track.clips.remove(pos);
        return true;
    }
    false
}

pub fn delete_clip_from_project(project: &mut Project, clip_id: &str, ripple: bool) -> bool {
    for track in &mut project.tracks {
        let ok = if ripple {
            ripple_delete_clip(track, clip_id)
        } else {
            lift_delete_clip(track, clip_id)
        };
        if ok {
            return true;
        }
    }
    false
}

pub fn duplicate_clip(project: &mut Project, clip_id: &str) -> Option<String> {
    for track in &mut project.tracks {
        if track.locked {
            continue;
        }
        if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
            let mut dup = track.clips[pos].clone();
            let new_id = uuid::Uuid::new_v4().to_string();
            dup.id = new_id.clone();
            let end_us = track
                .clips
                .iter()
                .map(|c| c.timeline_start_us + c.duration_us)
                .max()
                .unwrap_or(dup.timeline_start_us + dup.duration_us);
            // Place right after original if space exists, else at track end
            let desired = track.clips[pos].timeline_start_us + track.clips[pos].duration_us;
            let overlaps = track.clips.iter().any(|c| {
                desired < c.timeline_start_us + c.duration_us
                    && desired + dup.duration_us > c.timeline_start_us
            });
            dup.timeline_start_us = if overlaps { end_us } else { desired };
            track.clips.push(dup);
            return Some(new_id);
        }
    }
    None
}

pub fn trim_clip_head(
    track: &mut Track,
    clip_id: &str,
    new_start_us: i64,
    ripple: bool,
) -> bool {
    if track.locked {
        return false;
    }
    let min_dur = 50_000;
    if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
        let old_start = track.clips[pos].timeline_start_us;
        let old_end = old_start + track.clips[pos].duration_us;
        let clamped_start = new_start_us.max(0).min(old_end - min_dur);
        let delta = clamped_start - old_start;
        if delta == 0 {
            return false;
        }

        let clip = &mut track.clips[pos];
        let rate = match clip.speed.mode {
            SpeedMode::Constant { rate } => rate as f64,
            _ => 1.0,
        };
        let new_src_in = (clip.source_in_us + (delta as f64 * rate) as i64).max(0);
        let actual_delta = ((new_src_in - clip.source_in_us) as f64 / rate) as i64;
        clip.source_in_us = new_src_in;
        clip.timeline_start_us = old_start + actual_delta;
        clip.duration_us = (old_end - clip.timeline_start_us).max(min_dur);

        if ripple && actual_delta != 0 {
            // In ripple head trim, shift this clip and all following clips so old_start stays anchored
            let shift = -actual_delta;
            for c in &mut track.clips {
                if c.timeline_start_us >= old_start {
                    c.timeline_start_us = (c.timeline_start_us + shift).max(0);
                }
            }
        }
        return true;
    }
    false
}

pub fn trim_clip_tail(
    track: &mut Track,
    clip_id: &str,
    new_end_us: i64,
    ripple: bool,
    max_source_us: Option<i64>,
) -> bool {
    if track.locked {
        return false;
    }
    let min_dur = 50_000;
    if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
        let start = track.clips[pos].timeline_start_us;
        let old_dur = track.clips[pos].duration_us;
        let old_end = start + old_dur;
        let mut new_dur = (new_end_us - start).max(min_dur);

        let rate = match track.clips[pos].speed.mode {
            SpeedMode::Constant { rate } => rate as f64,
            _ => 1.0,
        };
        let mut new_src_out = track.clips[pos].source_in_us + (new_dur as f64 * rate) as i64;
        if let Some(max_src) = max_source_us {
            if max_src > track.clips[pos].source_in_us + min_dur {
                new_src_out = new_src_out.min(max_src);
                new_dur = (((new_src_out - track.clips[pos].source_in_us) as f64) / rate) as i64;
                new_dur = new_dur.max(min_dur);
            }
        }

        let delta = new_dur - old_dur;
        if delta == 0 {
            return false;
        }
        track.clips[pos].duration_us = new_dur;
        track.clips[pos].source_out_us = new_src_out;

        if ripple {
            for c in &mut track.clips {
                if c.id != clip_id && c.timeline_start_us >= old_end - 1_000 {
                    c.timeline_start_us = (c.timeline_start_us + delta).max(0);
                }
            }
        }
        return true;
    }
    false
}

pub fn retime_clip_tail(track: &mut Track, clip_id: &str, new_end_us: i64) -> bool {
    if track.locked {
        return false;
    }
    let min_dur = 100_000;
    if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
        let src_span = (clip.source_out_us - clip.source_in_us).max(min_dur);
        let new_dur = (new_end_us - clip.timeline_start_us).max(min_dur);
        let new_rate = (src_span as f64 / new_dur as f64).clamp(0.1, 10.0) as f32;
        clip.duration_us = (src_span as f64 / new_rate as f64) as i64;
        clip.speed.mode = SpeedMode::Constant { rate: new_rate };
        return true;
    }
    false
}

pub fn slip_clip(
    track: &mut Track,
    clip_id: &str,
    delta_us: i64,
    asset_duration_us: Option<i64>,
) -> bool {
    if track.locked || delta_us == 0 {
        return false;
    }
    if let Some(clip) = track.clips.iter_mut().find(|c| c.id == clip_id) {
        let span = clip.source_out_us - clip.source_in_us;
        let max_dur = asset_duration_us.unwrap_or(i64::MAX / 2);
        let max_in = (max_dur - span).max(0);
        let new_in = (clip.source_in_us + delta_us).clamp(0, max_in);
        clip.source_in_us = new_in;
        clip.source_out_us = new_in + span;
        return true;
    }
    false
}

pub fn slide_clip(track: &mut Track, clip_id: &str, delta_us: i64) -> bool {
    if track.locked || delta_us == 0 {
        return false;
    }
    track.clips.sort_by_key(|c| c.timeline_start_us);
    let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) else {
        return false;
    };

    let min_dur = 50_000;
    let cur_start = track.clips[pos].timeline_start_us;
    let cur_end = cur_start + track.clips[pos].duration_us;

    let min_allowed = if pos > 0 {
        track.clips[pos - 1].timeline_start_us + min_dur
    } else {
        0
    };
    let max_allowed = if pos + 1 < track.clips.len() {
        track.clips[pos + 1].timeline_start_us + track.clips[pos + 1].duration_us
            - min_dur
            - track.clips[pos].duration_us
    } else {
        i64::MAX / 2
    };

    let new_start = (cur_start + delta_us).clamp(min_allowed, max_allowed.max(min_allowed));
    let actual_delta = new_start - cur_start;
    if actual_delta == 0 {
        return false;
    }

    // Adjust previous neighbor if touching
    if pos > 0 {
        let prev_end = track.clips[pos - 1].timeline_start_us + track.clips[pos - 1].duration_us;
        if (prev_end - cur_start).abs() < 20_000 || new_start < prev_end {
            let p_dur = (new_start - track.clips[pos - 1].timeline_start_us).max(min_dur);
            track.clips[pos - 1].duration_us = p_dur;
            track.clips[pos - 1].source_out_us = track.clips[pos - 1].source_in_us + p_dur;
        }
    }

    // Adjust next neighbor if touching
    if pos + 1 < track.clips.len() {
        let next_start = track.clips[pos + 1].timeline_start_us;
        let new_end = new_start + track.clips[pos].duration_us;
        if (next_start - cur_end).abs() < 20_000 || new_end > next_start {
            let next_end = next_start + track.clips[pos + 1].duration_us;
            let shift = new_end - next_start;
            track.clips[pos + 1].timeline_start_us = new_end;
            track.clips[pos + 1].duration_us = (next_end - new_end).max(min_dur);
            track.clips[pos + 1].source_in_us = (track.clips[pos + 1].source_in_us + shift).max(0);
        }
    }

    track.clips[pos].timeline_start_us = new_start;
    true
}

pub fn move_clip_to(
    project: &mut Project,
    clip_id: &str,
    target_track_idx: usize,
    new_start_us: i64,
    overwrite: bool,
) -> bool {
    if target_track_idx >= project.tracks.len() || project.tracks[target_track_idx].locked {
        return false;
    }

    let mut found: Option<(usize, usize)> = None;
    for (ti, track) in project.tracks.iter().enumerate() {
        if track.locked {
            continue;
        }
        if let Some(ci) = track.clips.iter().position(|c| c.id == clip_id) {
            found = Some((ti, ci));
            break;
        }
    }

    let Some((src_ti, src_ci)) = found else {
        return false;
    };

    let mut clip: Clip = project.tracks[src_ti].clips.remove(src_ci);
    clip.timeline_start_us = new_start_us.max(0);

    if overwrite {
        let c_start = clip.timeline_start_us;
        let c_end = c_start + clip.duration_us;
        let target_clips = &mut project.tracks[target_track_idx].clips;
        target_clips.retain(|other| {
            let o_end = other.timeline_start_us + other.duration_us;
            !(other.timeline_start_us >= c_start && o_end <= c_end)
        });
    }

    project.tracks[target_track_idx].clips.push(clip);
    project.tracks[target_track_idx]
        .clips
        .sort_by_key(|c| c.timeline_start_us);
    true
}

pub fn add_marker(project: &mut Project, time_us: i64, name: impl Into<String>) {
    project.markers.push(Marker {
        id: uuid::Uuid::new_v4().to_string(),
        time_us: time_us.max(0),
        name: name.into(),
        color: [0.95, 0.63, 0.24, 1.0],
    });
    project.markers.sort_by_key(|m| m.time_us);
}

pub fn next_marker_time(project: &Project, from_us: i64) -> Option<i64> {
    project
        .markers
        .iter()
        .map(|m| m.time_us)
        .filter(|&t| t > from_us + 1_000)
        .min()
}

pub fn prev_marker_time(project: &Project, from_us: i64) -> Option<i64> {
    project
        .markers
        .iter()
        .map(|m| m.time_us)
        .filter(|&t| t < from_us - 1_000)
        .max()
}

pub fn add_track(project: &mut Project, kind: TrackKind) {
    add_track_at(project, kind, project.tracks.len());
}

pub fn add_track_at(project: &mut Project, kind: TrackKind, index: usize) {
    let count = project.tracks.iter().filter(|t| t.kind == kind).count() + 1;
    let prefix = match kind {
        TrackKind::Video => "Video",
        TrackKind::Audio => "Audio",
        TrackKind::Text => "Text",
        TrackKind::Sticker => "Sticker",
        TrackKind::Adjustment => "Adjustment",
    };
    let idx = index.min(project.tracks.len());
    project
        .tracks
        .insert(idx, Track::new(kind, format!("{} {}", prefix, count)));
}

pub fn delete_track(project: &mut Project, track_idx: usize) -> bool {
    if project.tracks.len() > 1 && track_idx < project.tracks.len() {
        project.tracks.remove(track_idx);
        return true;
    }
    false
}

pub fn move_track(project: &mut Project, from_idx: usize, to_idx: usize) -> bool {
    if from_idx < project.tracks.len() && to_idx < project.tracks.len() && from_idx != to_idx {
        let track = project.tracks.remove(from_idx);
        project.tracks.insert(to_idx, track);
        return true;
    }
    false
}
