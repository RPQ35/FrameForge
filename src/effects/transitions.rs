pub struct TransitionRegistry;

impl TransitionRegistry {
    pub fn all() -> &'static [(&'static str, &'static str)] {
        &[
            ("dissolve", "Cross Dissolve"),
            ("fade_black", "Fade to Black"),
            ("fade_white", "Fade to White"),
            ("dip_color", "Dip to Amber"),
            ("wipe_left", "Wipe Left"),
            ("wipe_right", "Wipe Right"),
            ("wipe_up", "Wipe Up"),
            ("wipe_down", "Wipe Down"),
            ("slide_left", "Push Left"),
            ("slide_right", "Push Right"),
            ("slide_up", "Push Up"),
            ("slide_down", "Push Down"),
            ("split_h", "Horizontal Split"),
            ("split_v", "Vertical Split"),
            ("circle_open", "Circle Open"),
            ("box_open", "Box Open"),
            ("zoom_in", "Zoom In"),
            ("zoom_out", "Zoom Out"),
            ("iris", "Iris Reveal"),
            ("morph", "Smooth Morph"),
            ("blur", "Cross Blur"),
            ("glitch_cut", "Glitch Cut"),
            ("light_leak", "Warm Light Leak"),
            ("film_burn", "Vintage Film Burn"),
            ("wipe_rotate", "Clock Wipe Rotate"),
            ("spin", "Spin Cut"),
            ("stretch", "Elastic Stretch"),
            ("glass", "Frosted Glass Cut"),
            ("rgb_split", "RGB Split Cut"),
            ("ink", "Ink Spread"),
        ]
    }
}

/// Blends `from_rgba` -> `to_rgba` at normalized progress `t` (0.0 .. 1.0) in-place into `to_rgba`.
pub fn apply_transition_inplace(
    from_rgba: &[u8],
    to_rgba: &mut [u8],
    w: u32,
    h: u32,
    transition_id: &str,
    t: f32,
) {
    let t = t.clamp(0.0, 1.0);
    let len = (w as usize) * (h as usize) * 4;
    if from_rgba.len() < len || to_rgba.len() < len {
        return;
    }
    let orig_to = to_rgba.to_vec();

    for y in 0..h {
        let ny = y as f32 / h.max(1) as f32;
        for x in 0..w {
            let nx = x as f32 / w.max(1) as f32;
            let i = (y as usize * w as usize + x as usize) * 4;

            let (fr, fg, fb) = (from_rgba[i] as f32, from_rgba[i + 1] as f32, from_rgba[i + 2] as f32);
            let (tr, tg, tb) = (orig_to[i] as f32, orig_to[i + 1] as f32, orig_to[i + 2] as f32);

            let (out_r, out_g, out_b) = match transition_id {
                "fade_black" => {
                    if t < 0.5 {
                        let k = 1.0 - t * 2.0;
                        (fr * k, fg * k, fb * k)
                    } else {
                        let k = (t - 0.5) * 2.0;
                        (tr * k, tg * k, tb * k)
                    }
                }
                "fade_white" => {
                    if t < 0.5 {
                        let k = t * 2.0;
                        (fr + (255.0 - fr) * k, fg + (255.0 - fg) * k, fb + (255.0 - fb) * k)
                    } else {
                        let k = (t - 0.5) * 2.0;
                        (255.0 + (tr - 255.0) * k, 255.0 + (tg - 255.0) * k, 255.0 + (tb - 255.0) * k)
                    }
                }
                "dip_color" => {
                    let (cr, cg, cb) = (242.0, 160.0, 61.0);
                    if t < 0.5 {
                        let k = t * 2.0;
                        (fr + (cr - fr) * k, fg + (cg - fg) * k, fb + (cb - fb) * k)
                    } else {
                        let k = (t - 0.5) * 2.0;
                        (cr + (tr - cr) * k, cg + (tg - cg) * k, cb + (tb - cb) * k)
                    }
                }
                "wipe_left" => if nx >= (1.0 - t) { (tr, tg, tb) } else { (fr, fg, fb) },
                "wipe_right" => if nx <= t { (tr, tg, tb) } else { (fr, fg, fb) },
                "wipe_up" => if ny >= (1.0 - t) { (tr, tg, tb) } else { (fr, fg, fb) },
                "wipe_down" => if ny <= t { (tr, tg, tb) } else { (fr, fg, fb) },
                "slide_left" => {
                    let split = 1.0 - t;
                    if nx >= split {
                        let sx = (((nx - split) * w as f32) as u32).min(w - 1);
                        let si = (y as usize * w as usize + sx as usize) * 4;
                        (orig_to[si] as f32, orig_to[si + 1] as f32, orig_to[si + 2] as f32)
                    } else {
                        let sx = (((nx + t) * w as f32) as u32).min(w - 1);
                        let si = (y as usize * w as usize + sx as usize) * 4;
                        (from_rgba[si] as f32, from_rgba[si + 1] as f32, from_rgba[si + 2] as f32)
                    }
                }
                "slide_right" => {
                    if nx <= t {
                        let sx = (((nx + (1.0 - t)) * w as f32) as u32).min(w - 1);
                        let si = (y as usize * w as usize + sx as usize) * 4;
                        (orig_to[si] as f32, orig_to[si + 1] as f32, orig_to[si + 2] as f32)
                    } else {
                        let sx = (((nx - t) * w as f32) as u32).min(w - 1);
                        let si = (y as usize * w as usize + sx as usize) * 4;
                        (from_rgba[si] as f32, from_rgba[si + 1] as f32, from_rgba[si + 2] as f32)
                    }
                }
                "slide_up" => {
                    if ny >= (1.0 - t) { (tr, tg, tb) } else { (fr, fg, fb) }
                }
                "slide_down" => {
                    if ny <= t { (tr, tg, tb) } else { (fr, fg, fb) }
                }
                "split_h" => if (ny - 0.5).abs() * 2.0 <= t { (tr, tg, tb) } else { (fr, fg, fb) },
                "split_v" => if (nx - 0.5).abs() * 2.0 <= t { (tr, tg, tb) } else { (fr, fg, fb) },
                "circle_open" | "iris" => {
                    let dx = nx - 0.5;
                    let dy = ny - 0.5;
                    let r = (dx * dx + dy * dy).sqrt() / 0.72;
                    if r <= t { (tr, tg, tb) } else { (fr, fg, fb) }
                }
                "box_open" => {
                    let d = (nx - 0.5).abs().max((ny - 0.5).abs()) * 2.0;
                    if d <= t { (tr, tg, tb) } else { (fr, fg, fb) }
                }
                "wipe_rotate" => {
                    let ang = (ny - 0.5).atan2(nx - 0.5).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
                    if ang <= t { (tr, tg, tb) } else { (fr, fg, fb) }
                }
                "light_leak" => {
                    let bell = (t * std::f32::consts::PI).sin();
                    let glow = bell * (1.0 - (nx - t).abs()).clamp(0.0, 1.0);
                    let mr = fr * (1.0 - t) + tr * t + glow * 210.0;
                    let mg = fg * (1.0 - t) + tg * t + glow * 130.0;
                    let mb = fb * (1.0 - t) + tb * t + glow * 40.0;
                    (mr, mg, mb)
                }
                "film_burn" => {
                    let bell = (t * std::f32::consts::PI).sin();
                    let burn = bell * (1.0 - ((ny - 0.5).abs() * 1.5)).clamp(0.0, 1.0);
                    let mr = fr * (1.0 - t) + tr * t + burn * 255.0;
                    let mg = fg * (1.0 - t) + tg * t + burn * 90.0;
                    let mb = fb * (1.0 - t) + tb * t + burn * 20.0;
                    (mr, mg, mb)
                }
                "glitch_cut" | "rgb_split" => {
                    let bell = (t * std::f32::consts::PI).sin();
                    let shift = (bell * 24.0) as usize;
                    let base = if t < 0.5 { from_rgba } else { &orig_to };
                    let row = y as usize * w as usize;
                    let rx = (x as usize + shift).min(w as usize - 1);
                    let bx = x.saturating_sub(shift as u32) as usize;
                    (base[(row + rx) * 4] as f32, base[i + 1] as f32, base[(row + bx) * 4 + 2] as f32)
                }
                _ => {
                    (fr * (1.0 - t) + tr * t, fg * (1.0 - t) + tg * t, fb * (1.0 - t) + tb * t)
                }
            };

            to_rgba[i] = out_r.clamp(0.0, 255.0) as u8;
            to_rgba[i + 1] = out_g.clamp(0.0, 255.0) as u8;
            to_rgba[i + 2] = out_b.clamp(0.0, 255.0) as u8;
            to_rgba[i + 3] = 255;
        }
    }
}
