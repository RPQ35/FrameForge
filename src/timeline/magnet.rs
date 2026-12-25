use crate::project::model::Project;

pub struct SnapEngine {
    pub threshold_us: i64,
    pub snap_to_beats: bool,
}

impl Default for SnapEngine {
    fn default() -> Self {
        Self {
            threshold_us: 100_000, // 100ms snap window
            snap_to_beats: true,
        }
    }
}

impl SnapEngine {
    pub fn threshold_for_zoom(px_threshold: f32, pps: f32) -> i64 {
        let safe_pps = pps.max(5.0);
        ((px_threshold / safe_pps) * 1_000_000.0) as i64
    }

    pub fn collect_snap_points(
        &self,
        project: &Project,
        playhead_us: i64,
        exclude_clip_id: Option<&str>,
    ) -> Vec<i64> {
        let mut pts = Vec::with_capacity(64);
        pts.push(0);
        pts.push(playhead_us);

        for track in &project.tracks {
            for clip in &track.clips {
                if exclude_clip_id == Some(clip.id.as_str()) {
                    continue;
                }
                pts.push(clip.timeline_start_us);
                pts.push(clip.timeline_start_us + clip.duration_us);
            }
        }

        for marker in &project.markers {
            pts.push(marker.time_us);
        }

        if self.snap_to_beats {
            pts.extend_from_slice(&project.beat_markers_us);
        }

        pts
    }

    pub fn find_snap_point(&self, target_us: i64, snap_points: &[i64]) -> Option<i64> {
        self.find_snap_point_with_threshold(target_us, snap_points, self.threshold_us)
    }

    pub fn find_snap_point_with_threshold(
        &self,
        target_us: i64,
        snap_points: &[i64],
        threshold_us: i64,
    ) -> Option<i64> {
        let mut closest: Option<i64> = None;
        let mut min_diff = i64::MAX;

        for &pt in snap_points {
            let diff = (pt - target_us).abs();
            if diff <= threshold_us && diff < min_diff {
                min_diff = diff;
                closest = Some(pt);
            }
        }

        closest
    }
}
