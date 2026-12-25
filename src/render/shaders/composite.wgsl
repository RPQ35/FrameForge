struct Uniforms {
    // dst_w, dst_h, src_w, src_h
    dims: vec4<f32>,
    // x_pct, y_pct, scale_x, scale_y
    translate_scale: vec4<f32>,
    // rotation_rad, anchor_x, anchor_y, opacity
    rot_anchor_opacity: vec4<f32>,
    // flip_h, flip_v, blend_mode (0..9), unused
    flags: vec4<f32>,
    // key_r, key_g, key_b, enabled (1.0/0.0)
    chroma_color: vec4<f32>,
    // tolerance, softness, spill_suppression, matte_view (1.0/0.0)
    chroma_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

@group(0) @binding(1)
var src_tex: texture_2d<f32>;

@group(0) @binding(2)
var dst_tex: texture_2d<f32>;

@group(0) @binding(3)
var tex_sampler: sampler;

struct VertexOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOut {
    // Fullscreen triangle covering [-1..1] NDC
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 3.0,  1.0),
    );
    let p = positions[idx];
    var out: VertexOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    // Map NDC [-1..1] to pixel-space [0..1] top-left origin
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

fn blend_rgb(mode: i32, d: vec3<f32>, s: vec3<f32>) -> vec3<f32> {
    if mode == 1 {
        // Multiply
        return d * s;
    } else if mode == 2 {
        // Screen
        return vec3<f32>(1.0) - (vec3<f32>(1.0) - d) * (vec3<f32>(1.0) - s);
    } else if mode == 3 {
        // Overlay
        let lo = 2.0 * d * s;
        let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - d) * (vec3<f32>(1.0) - s);
        return select(hi, lo, d < vec3<f32>(0.5));
    } else if mode == 4 {
        // SoftLight
        return (vec3<f32>(1.0) - 2.0 * s) * d * d + 2.0 * s * d;
    } else if mode == 5 {
        // HardLight
        let lo = 2.0 * d * s;
        let hi = vec3<f32>(1.0) - 2.0 * (vec3<f32>(1.0) - d) * (vec3<f32>(1.0) - s);
        return select(hi, lo, s < vec3<f32>(0.5));
    } else if mode == 6 {
        // Lighten
        return max(d, s);
    } else if mode == 7 {
        // Darken
        return min(d, s);
    } else if mode == 8 {
        // Add
        return min(d + s, vec3<f32>(1.0));
    } else if mode == 9 {
        // Difference
        return abs(d - s);
    }
    return s;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let dw = u.dims.x;
    let dh = u.dims.y;
    let sw = u.dims.z;
    let sh = u.dims.w;

    let dst_px = in.uv * vec2<f32>(dw, dh);
    let dst_sample = textureSample(dst_tex, tex_sampler, in.uv);

    let fit_scale = min(dw / sw, dh / sh);
    let sx = u.translate_scale.z * fit_scale;
    let sy = u.translate_scale.w * fit_scale;

    if abs(sx) < 0.0001 || abs(sy) < 0.0001 {
        return dst_sample;
    }

    let cx = dw * 0.5 + (u.translate_scale.x * 0.01) * dw;
    let cy = dh * 0.5 + (u.translate_scale.y * 0.01) * dh;
    let rel = dst_px - vec2<f32>(cx, cy);

    let r = u.rot_anchor_opacity.x;
    let cos_r = cos(r);
    let sin_r = sin(r);
    let rx = rel.x * cos_r - rel.y * sin_r;
    let ry = rel.x * sin_r + rel.y * cos_r;

    var su = (rx / sx) + u.rot_anchor_opacity.y * sw;
    var sv = (ry / sy) + u.rot_anchor_opacity.z * sh;

    if u.flags.x > 0.5 {
        su = sw - su;
    }
    if u.flags.y > 0.5 {
        sv = sh - sv;
    }

    let src_uv = vec2<f32>(su / sw, sv / sh);
    if src_uv.x < 0.0 || src_uv.x > 1.0 || src_uv.y < 0.0 || src_uv.y > 1.0 {
        return dst_sample;
    }

    var src_sample = textureSample(src_tex, tex_sampler, src_uv);
    if u.chroma_color.w > 0.5 {
        let r = src_sample.r;
        let g = src_sample.g;
        let b = src_sample.b;
        let kr = u.chroma_color.r;
        let kg = u.chroma_color.g;
        let kb = u.chroma_color.b;

        let y_px = 0.299 * r + 0.587 * g + 0.114 * b;
        let cb_px = 0.564 * (b - y_px);
        let cr_px = 0.713 * (r - y_px);

        let y_k = 0.299 * kr + 0.587 * kg + 0.114 * kb;
        let cb_k = 0.564 * (kb - y_k);
        let cr_k = 0.713 * (kr - y_k);

        let chroma_dist = length(vec2<f32>(cb_px - cb_k, cr_px - cr_k)) * 1.4;
        let luma_dist = abs(y_px - y_k) * 0.25;
        let dist = chroma_dist + luma_dist;

        let tol = clamp(u.chroma_params.x, 0.02, 0.9);
        let soft = max(u.chroma_params.y, 0.01);
        var ck_alpha = 1.0;
        if dist < tol {
            ck_alpha = 0.0;
        } else if dist < tol + soft {
            ck_alpha = clamp((dist - tol) / soft, 0.0, 1.0);
        }

        if u.chroma_params.w > 0.5 {
            src_sample = vec4<f32>(ck_alpha, ck_alpha, ck_alpha, 1.0);
        } else {
            let spill = clamp(u.chroma_params.z, 0.0, 1.0);
            if spill > 0.001 && ck_alpha > 0.0 {
                if kg >= kr && kg >= kb {
                    let max_rb = max(r, b);
                    if g > max_rb {
                        src_sample.g = clamp(g - (g - max_rb) * spill, 0.0, 1.0);
                    }
                } else if kb >= kr && kb >= kg {
                    let max_rg = max(r, g);
                    if b > max_rg {
                        src_sample.b = clamp(b - (b - max_rg) * spill, 0.0, 1.0);
                    }
                }
            }
            src_sample.a = clamp(src_sample.a * ck_alpha, 0.0, 1.0);
        }
    }

    let sa = clamp(src_sample.a * u.rot_anchor_opacity.w, 0.0, 1.0);
    if sa <= 0.001 {
        return dst_sample;
    }

    let mode = i32(round(u.flags.z));
    let blended = blend_rgb(mode, dst_sample.rgb, src_sample.rgb);
    let out_rgb = mix(dst_sample.rgb, blended, sa);
    return vec4<f32>(clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
