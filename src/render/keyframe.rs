use crate::project::model::{Clip, Easing, Keyframe, PropertyId, PropertyValue, Transform};

pub fn evaluate_keyframes(
    keyframes: &[Keyframe],
    property: PropertyId,
    time_us: i64,
) -> Option<PropertyValue> {
    let mut matching: Vec<&Keyframe> = keyframes
        .iter()
        .filter(|k| k.property == property)
        .collect();
    if matching.is_empty() {
        return None;
    }
    matching.sort_by_key(|k| k.time_us);

    if time_us <= matching[0].time_us {
        return Some(matching[0].value.clone());
    }
    if time_us >= matching.last().unwrap().time_us {
        return Some(matching.last().unwrap().value.clone());
    }

    for i in 0..matching.len() - 1 {
        let k0 = matching[i];
        let k1 = matching[i + 1];

        if time_us >= k0.time_us && time_us <= k1.time_us {
            let total_dur = (k1.time_us - k0.time_us) as f32;
            let elapsed = (time_us - k0.time_us) as f32;
            let t = if total_dur > 0.0 {
                elapsed / total_dur
            } else {
                0.0
            };

            let eased_t = apply_easing(t, k0.easing);

            return match (&k0.value, &k1.value) {
                (PropertyValue::Float(v0), PropertyValue::Float(v1)) => {
                    Some(PropertyValue::Float(v0 + (v1 - v0) * eased_t))
                }
                (PropertyValue::Color(c0), PropertyValue::Color(c1)) => {
                    let mut c = [0.0; 4];
                    for idx in 0..4 {
                        c[idx] = c0[idx] + (c1[idx] - c0[idx]) * eased_t;
                    }
                    Some(PropertyValue::Color(c))
                }
                _ => Some(k0.value.clone()),
            };
        }
    }

    Some(matching[0].value.clone())
}

pub fn eval_float_keyframe(
    keyframes: &[Keyframe],
    property: PropertyId,
    rel_time_us: i64,
    default_val: f32,
) -> f32 {
    if let Some(PropertyValue::Float(v)) = evaluate_keyframes(keyframes, property, rel_time_us) {
        v
    } else {
        default_val
    }
}

pub fn evaluate_clip_transform_and_opacity(clip: &Clip, rel_time_us: i64) -> (Transform, f32) {
    let mut tf = clip.transform;
    tf.x = eval_float_keyframe(&clip.keyframes, PropertyId::PositionX, rel_time_us, tf.x);
    tf.y = eval_float_keyframe(&clip.keyframes, PropertyId::PositionY, rel_time_us, tf.y);
    tf.scale_x = eval_float_keyframe(&clip.keyframes, PropertyId::ScaleX, rel_time_us, tf.scale_x);
    tf.scale_y = eval_float_keyframe(&clip.keyframes, PropertyId::ScaleY, rel_time_us, tf.scale_y);
    tf.rotation_deg =
        eval_float_keyframe(&clip.keyframes, PropertyId::Rotation, rel_time_us, tf.rotation_deg);
    let opacity =
        eval_float_keyframe(&clip.keyframes, PropertyId::Opacity, rel_time_us, clip.opacity)
            .clamp(0.0, 1.0);
    (tf, opacity)
}

pub fn upsert_float_keyframe(
    clip: &mut Clip,
    property: PropertyId,
    rel_time_us: i64,
    value: f32,
    easing: Easing,
) {
    let t = rel_time_us.max(0);
    if let Some(kf) = clip
        .keyframes
        .iter_mut()
        .find(|k| k.property == property && (k.time_us - t).abs() < 20_000)
    {
        kf.value = PropertyValue::Float(value);
        kf.easing = easing;
    } else {
        clip.keyframes.push(Keyframe {
            property,
            time_us: t,
            value: PropertyValue::Float(value),
            easing,
        });
        clip.keyframes.sort_by_key(|k| k.time_us);
    }
}

pub fn remove_keyframe_near(clip: &mut Clip, property: PropertyId, rel_time_us: i64) -> bool {
    let before = clip.keyframes.len();
    clip.keyframes
        .retain(|k| !(k.property == property && (k.time_us - rel_time_us).abs() < 20_000));
    clip.keyframes.len() != before
}

pub fn apply_easing(t: f32, easing: Easing) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match easing {
        Easing::Linear => t,
        Easing::EaseIn => t * t,
        Easing::EaseOut => t * (2.0 - t),
        Easing::EaseInOut => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                -1.0 + (4.0 - 2.0 * t) * t
            }
        }
        Easing::Hold => 0.0,
        Easing::CubicBezier {
            cp1x: _,
            cp1y,
            cp2x: _,
            cp2y,
        } => {
            let inv = 1.0 - t;
            3.0 * inv * inv * t * cp1y + 3.0 * inv * t * t * cp2y + t * t * t
        }
    }
}

pub fn entrance_animation_presets() -> &'static [(&'static str, &'static str)] {
    &[
        ("fade_in", "Fade In"),
        ("zoom_in", "Zoom In"),
        ("zoom_out_in", "Zoom Down In"),
        ("slide_left_in", "Slide Left"),
        ("slide_right_in", "Slide Right"),
        ("slide_up_in", "Slide Up"),
        ("slide_down_in", "Slide Down"),
        ("rotate_in", "Spin In"),
        ("swing_in", "Swing In"),
        ("drop_in", "Drop Bounce"),
        ("pop_in", "Pop Elastic"),
        ("tilt_in", "Tilt Reveal"),
        ("squish_in", "Horizontal Stretch"),
        ("rise_fade", "Rise & Fade"),
    ]
}

pub fn exit_animation_presets() -> &'static [(&'static str, &'static str)] {
    &[
        ("fade_out", "Fade Out"),
        ("zoom_out", "Zoom Out"),
        ("zoom_in_out", "Zoom Away"),
        ("slide_left_out", "Slide Out Left"),
        ("slide_right_out", "Slide Out Right"),
        ("slide_up_out", "Slide Out Up"),
        ("slide_down_out", "Slide Out Down"),
        ("rotate_out", "Spin Out"),
        ("swing_out", "Swing Out"),
        ("drop_out", "Drop Out"),
        ("pop_out", "Pop Shrink"),
        ("tilt_out", "Tilt Away"),
        ("squish_out", "Horizontal Collapse"),
        ("sink_fade", "Sink & Fade"),
    ]
}

pub fn apply_animation_preset(clip: &mut Clip, preset_id: &str, duration_us: i64) {
    let dur = duration_us.clamp(100_000, clip.duration_us.max(200_000));
    let clip_end = clip.duration_us.max(200_000);
    let out_start = (clip_end - dur).max(0);

    match preset_id {
        "fade_in" => {
            upsert_float_keyframe(clip, PropertyId::Opacity, 0, 0.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::Opacity, dur, 1.0, Easing::Linear);
        }
        "zoom_in" => {
            upsert_float_keyframe(clip, PropertyId::ScaleX, 0, 0.2, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleY, 0, 0.2, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleX, dur, 1.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, dur, 1.0, Easing::Linear);
        }
        "zoom_out_in" => {
            upsert_float_keyframe(clip, PropertyId::ScaleX, 0, 1.8, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleY, 0, 1.8, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleX, dur, 1.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, dur, 1.0, Easing::Linear);
        }
        "slide_left_in" => {
            upsert_float_keyframe(clip, PropertyId::PositionX, 0, 100.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::PositionX, dur, 0.0, Easing::Linear);
        }
        "slide_right_in" => {
            upsert_float_keyframe(clip, PropertyId::PositionX, 0, -100.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::PositionX, dur, 0.0, Easing::Linear);
        }
        "slide_up_in" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, 0, 100.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::PositionY, dur, 0.0, Easing::Linear);
        }
        "slide_down_in" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, 0, -100.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::PositionY, dur, 0.0, Easing::Linear);
        }
        "rotate_in" => {
            upsert_float_keyframe(clip, PropertyId::Rotation, 0, -180.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleX, 0, 0.4, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleY, 0, 0.4, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::Rotation, dur, 0.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleX, dur, 1.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, dur, 1.0, Easing::Linear);
        }
        "swing_in" => {
            upsert_float_keyframe(clip, PropertyId::Rotation, 0, -25.0, Easing::EaseInOut);
            upsert_float_keyframe(clip, PropertyId::Rotation, dur / 2, 10.0, Easing::EaseInOut);
            upsert_float_keyframe(clip, PropertyId::Rotation, dur, 0.0, Easing::Linear);
        }
        "drop_in" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, 0, -90.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::PositionY, (dur * 7) / 10, 6.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::PositionY, dur, 0.0, Easing::Linear);
        }
        "pop_in" => {
            let bez = Easing::CubicBezier { cp1x: 0.2, cp1y: 1.4, cp2x: 0.6, cp2y: 1.05 };
            upsert_float_keyframe(clip, PropertyId::ScaleX, 0, 0.1, bez);
            upsert_float_keyframe(clip, PropertyId::ScaleY, 0, 0.1, bez);
            upsert_float_keyframe(clip, PropertyId::ScaleX, dur, 1.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, dur, 1.0, Easing::Linear);
        }
        "tilt_in" => {
            upsert_float_keyframe(clip, PropertyId::Rotation, 0, 18.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::Opacity, 0, 0.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::Rotation, dur, 0.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::Opacity, dur, 1.0, Easing::Linear);
        }
        "squish_in" => {
            upsert_float_keyframe(clip, PropertyId::ScaleX, 0, 2.2, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleY, 0, 0.1, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::ScaleX, dur, 1.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, dur, 1.0, Easing::Linear);
        }
        "rise_fade" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, 0, 35.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::Opacity, 0, 0.0, Easing::EaseOut);
            upsert_float_keyframe(clip, PropertyId::PositionY, dur, 0.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::Opacity, dur, 1.0, Easing::Linear);
        }
        // Exit animations
        "fade_out" => {
            upsert_float_keyframe(clip, PropertyId::Opacity, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::Opacity, clip_end, 0.0, Easing::Linear);
        }
        "zoom_out" => {
            upsert_float_keyframe(clip, PropertyId::ScaleX, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleY, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleX, clip_end, 0.05, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, clip_end, 0.05, Easing::Linear);
        }
        "zoom_in_out" => {
            upsert_float_keyframe(clip, PropertyId::ScaleX, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleY, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::Opacity, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleX, clip_end, 2.2, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, clip_end, 2.2, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::Opacity, clip_end, 0.0, Easing::Linear);
        }
        "slide_left_out" => {
            upsert_float_keyframe(clip, PropertyId::PositionX, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::PositionX, clip_end, -100.0, Easing::Linear);
        }
        "slide_right_out" => {
            upsert_float_keyframe(clip, PropertyId::PositionX, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::PositionX, clip_end, 100.0, Easing::Linear);
        }
        "slide_up_out" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::PositionY, clip_end, -100.0, Easing::Linear);
        }
        "slide_down_out" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::PositionY, clip_end, 100.0, Easing::Linear);
        }
        "rotate_out" => {
            upsert_float_keyframe(clip, PropertyId::Rotation, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleX, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleY, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::Rotation, clip_end, 180.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleX, clip_end, 0.05, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, clip_end, 0.05, Easing::Linear);
        }
        "swing_out" => {
            upsert_float_keyframe(clip, PropertyId::Rotation, out_start, 0.0, Easing::EaseInOut);
            upsert_float_keyframe(clip, PropertyId::Rotation, clip_end, 30.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::Opacity, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::Opacity, clip_end, 0.0, Easing::Linear);
        }
        "drop_out" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::PositionY, clip_end, 110.0, Easing::Linear);
        }
        "pop_out" => {
            upsert_float_keyframe(clip, PropertyId::ScaleX, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleY, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleX, clip_end, 0.01, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, clip_end, 0.01, Easing::Linear);
        }
        "tilt_out" => {
            upsert_float_keyframe(clip, PropertyId::Rotation, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::Opacity, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::Rotation, clip_end, -18.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::Opacity, clip_end, 0.0, Easing::Linear);
        }
        "squish_out" => {
            upsert_float_keyframe(clip, PropertyId::ScaleX, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleY, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::ScaleX, clip_end, 2.2, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::ScaleY, clip_end, 0.02, Easing::Linear);
        }
        "sink_fade" => {
            upsert_float_keyframe(clip, PropertyId::PositionY, out_start, 0.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::Opacity, out_start, 1.0, Easing::EaseIn);
            upsert_float_keyframe(clip, PropertyId::PositionY, clip_end, 35.0, Easing::Linear);
            upsert_float_keyframe(clip, PropertyId::Opacity, clip_end, 0.0, Easing::Linear);
        }
        _ => {}
    }
}
