use std::fs::{self, File};
use std::io::Write;

fn main() {
    println!("Generating FrameForge built-in assets...");
    fs::create_dir_all("assets/icons").unwrap();
    fs::create_dir_all("assets/luts").unwrap();
    fs::create_dir_all("assets/stickers").unwrap();

    generate_app_icon();
    generate_luts();
    generate_svg_stickers();
    println!("Assets generated successfully!");
}

fn generate_app_icon() {
    let size = 128u32;
    let mut img = image::RgbaImage::new(size, size);

    for y in 0..size {
        for x in 0..size {
            let cx = x as f32 - (size as f32 / 2.0);
            let cy = y as f32 - (size as f32 / 2.0);
            let dist = (cx * cx + cy * cy).sqrt();

            let corner_radius = size as f32 * 0.46;
            if dist <= corner_radius {
                let t = dist / corner_radius;
                let bg_r = (28.0 * (1.0 - t * 0.4)) as u8;
                let bg_g = (31.0 * (1.0 - t * 0.4)) as u8;
                let bg_b = (38.0 * (1.0 - t * 0.4)) as u8;

                let is_frame_border = ((28..=100).contains(&x)
                    && ((28..=34).contains(&y) || (94..=100).contains(&y)))
                    || ((28..=100).contains(&y)
                        && ((28..=34).contains(&x) || (94..=100).contains(&x)));

                let is_f_crossbar = ((44..=50).contains(&y) && (34..=86).contains(&x))
                    || ((64..=70).contains(&y) && (34..=72).contains(&x));

                if is_frame_border || is_f_crossbar {
                    let grad = (y as f32) / (size as f32);
                    let r = 242;
                    let g = (140.0 + 40.0 * grad) as u8;
                    let b = 55;
                    img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
                } else {
                    img.put_pixel(x, y, image::Rgba([bg_r, bg_g, bg_b, 255]));
                }
            } else {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
            }
        }
    }

    img.save("assets/icons/app_icon.png").unwrap();

    let png_bytes = fs::read("assets/icons/app_icon.png").unwrap();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0]);
    ico.extend_from_slice(&[1, 0]);
    ico.extend_from_slice(&[1, 0]);

    ico.push(0);
    ico.push(128);
    ico.push(0);
    ico.push(0);
    ico.extend_from_slice(&[1, 0]);
    ico.extend_from_slice(&[32, 0]);
    let size_bytes = (png_bytes.len() as u32).to_le_bytes();
    ico.extend_from_slice(&size_bytes);
    let offset_bytes = 22u32.to_le_bytes();
    ico.extend_from_slice(&offset_bytes);

    ico.extend_from_slice(&png_bytes);
    fs::write("assets/icons/app_icon.ico", ico).unwrap();
}

fn generate_luts() {
    let presets = [
        ("Cinematic_Warm", 1.15, 1.05, 0.90, 1.2, 0.05),
        ("Teal_Orange", 1.25, 0.95, 0.85, 1.3, -0.05),
        ("Vintage_Kodak", 1.10, 1.02, 0.88, 1.15, 0.08),
        ("Cool_Nordic", 0.90, 1.00, 1.20, 1.1, -0.02),
        ("Black_And_White_Contrast", 1.0, 1.0, 1.0, 1.5, 0.0),
        ("Golden_Hour", 1.30, 1.10, 0.80, 1.2, 0.10),
        ("Moody_Cyberpunk", 0.95, 0.80, 1.30, 1.4, -0.10),
        ("Bleach_Bypass", 1.05, 1.05, 1.05, 1.6, -0.15),
        ("Pastel_Dream", 1.05, 1.10, 1.15, 0.85, 0.12),
        ("Emerald_Forest", 0.85, 1.20, 0.95, 1.2, 0.02),
        ("Sunset_Vivid", 1.35, 0.90, 1.10, 1.25, 0.05),
        ("Noir_Film", 0.95, 0.95, 0.95, 1.8, -0.2),
        ("Sepia_Classic", 1.20, 1.00, 0.70, 1.1, 0.05),
        ("Solar_Flare", 1.40, 1.15, 0.75, 1.3, 0.15),
        ("Cross_Process", 1.20, 1.10, 0.80, 1.4, -0.05),
        ("Deep_Ocean", 0.75, 1.05, 1.35, 1.2, -0.08),
        ("Urban_Matte", 1.05, 1.00, 0.95, 0.9, 0.18),
        ("Vivid_Pop", 1.20, 1.20, 1.20, 1.3, 0.0),
        ("Monochrome_Soft", 1.0, 1.0, 1.0, 0.85, 0.08),
        ("Infrared_Look", 1.45, 0.70, 0.75, 1.3, -0.1),
    ];

    let lut_size = 17usize;

    for (name, r_mul, g_mul, b_mul, contrast, lift) in presets {
        let path = format!("assets/luts/{}.cube", name);
        let mut f = File::create(&path).unwrap();
        writeln!(f, "# FrameForge 3D LUT: {}", name).unwrap();
        writeln!(f, "TITLE \"{}\"", name).unwrap();
        writeln!(f, "LUT_3D_SIZE {}", lut_size).unwrap();
        writeln!(f, "DOMAIN_MIN 0.0 0.0 0.0").unwrap();
        writeln!(f, "DOMAIN_MAX 1.0 1.0 1.0").unwrap();

        let is_bw = name.contains("Black_And_White") || name.contains("Noir") || name.contains("Monochrome");

        for b in 0..lut_size {
            let blue_in = b as f32 / (lut_size - 1) as f32;
            for g in 0..lut_size {
                let green_in = g as f32 / (lut_size - 1) as f32;
                for r in 0..lut_size {
                    let red_in = r as f32 / (lut_size - 1) as f32;

                    let mut ro = red_in * r_mul;
                    let mut go = green_in * g_mul;
                    let mut bo = blue_in * b_mul;

                    if is_bw {
                        let lum = 0.299 * ro + 0.587 * go + 0.114 * bo;
                        ro = lum;
                        go = lum;
                        bo = lum;
                    }

                    ro = ((ro - 0.5) * contrast + 0.5 + lift).clamp(0.0, 1.0);
                    go = ((go - 0.5) * contrast + 0.5 + lift).clamp(0.0, 1.0);
                    bo = ((bo - 0.5) * contrast + 0.5 + lift).clamp(0.0, 1.0);

                    writeln!(f, "{:.6} {:.6} {:.6}", ro, go, bo).unwrap();
                }
            }
        }
    }
}

fn generate_svg_stickers() {
    let stickers = [
        ("arrow_curved", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><path d="M20 70 Q 50 10 75 40 L 65 40 L 85 60 L 95 30 L 85 35 Q 50 0 15 65 Z" fill="#F2A03D"/></svg>"##),
        ("arrow_straight", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><polygon points="10,40 60,40 60,20 90,50 60,80 60,60 10,60" fill="#FFB45C"/></svg>"##),
        ("star_burst", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><polygon points="50,5 64,35 96,39 72,61 78,92 50,77 22,92 28,61 4,39 36,35" fill="#F2A03D" stroke="#FFE082" stroke-width="3"/></svg>"##),
        ("speech_bubble", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><path d="M10 20 C10 10, 90 10, 90 20 L90 60 C90 70, 50 70, 40 70 L20 88 L25 70 C10 70, 10 70, 10 60 Z" fill="#FFFFFF" stroke="#2A2E37" stroke-width="4"/><circle cx="35" cy="45" r="4" fill="#2A2E37"/><circle cx="50" cy="45" r="4" fill="#2A2E37"/><circle cx="65" cy="45" r="4" fill="#2A2E37"/></svg>"##),
        ("fire_flame", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><path d="M50 5 C60 25 80 40 80 65 C80 85 65 95 50 95 C35 95 20 85 20 65 C20 45 40 30 45 15 Z" fill="#E5484D"/><path d="M50 35 C55 45 65 55 65 70 C65 80 58 87 50 87 C42 87 35 80 35 70 C35 58 45 50 50 35 Z" fill="#F2A03D"/></svg>"##),
        ("heart_badge", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><path d="M50 85 C20 60 5 40 15 20 C25 5 45 10 50 25 C55 10 75 5 85 20 C95 40 80 60 50 85 Z" fill="#E5484D" stroke="#FF8587" stroke-width="3"/></svg>"##),
        ("verified_check", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><circle cx="50" cy="50" r="44" fill="#3D5A80"/><path d="M30 50 L45 65 L70 35" stroke="#FFFFFF" stroke-width="8" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"##),
        ("danger_warning", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><polygon points="50,10 92,85 8,85" fill="#F2A03D" stroke="#2A2E37" stroke-width="4"/><rect x="47" y="38" width="6" height="26" rx="3" fill="#14161A"/><circle cx="50" cy="74" r="4" fill="#14161A"/></svg>"##),
        ("glow_bulb", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><path d="M35 50 C25 40 25 25 40 15 C55 5 70 15 70 30 C70 42 60 48 55 55 L45 55 Z" fill="#FFE082"/><rect x="44" y="58" width="12" height="10" rx="2" fill="#9AA0AA"/><rect x="46" y="70" width="8" height="4" rx="2" fill="#6A707A"/></svg>"##),
        ("lightning_bolt", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><polygon points="55,5 20,55 48,55 42,95 80,45 52,45" fill="#F2A03D" stroke="#FFE082" stroke-width="2"/></svg>"##),
        ("sparkle_star", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><path d="M50 10 Q50 50 90 50 Q50 50 50 90 Q50 50 10 50 Q50 50 50 10 Z" fill="#FFB45C"/></svg>"##),
        ("camera_shutter", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><circle cx="50" cy="50" r="42" fill="#1C1F26" stroke="#F2A03D" stroke-width="5"/><circle cx="50" cy="50" r="16" fill="#F2A03D"/></svg>"##),
        ("record_dot", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><circle cx="50" cy="50" r="35" fill="#E5484D"/><circle cx="50" cy="50" r="44" fill="none" stroke="#E5484D" stroke-width="4"/></svg>"##),
        ("sound_wave", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><line x1="20" y1="35" x2="20" y2="65" stroke="#2F6F5E" stroke-width="6" stroke-linecap="round"/><line x1="35" y1="20" x2="35" y2="80" stroke="#2F6F5E" stroke-width="6" stroke-linecap="round"/><line x1="50" y1="10" x2="50" y2="90" stroke="#F2A03D" stroke-width="6" stroke-linecap="round"/><line x1="65" y1="25" x2="65" y2="75" stroke="#2F6F5E" stroke-width="6" stroke-linecap="round"/><line x1="80" y1="40" x2="80" y2="60" stroke="#2F6F5E" stroke-width="6" stroke-linecap="round"/></svg>"##),
        ("video_reel", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><rect x="15" y="20" width="70" height="60" rx="8" fill="#1C1F26" stroke="#3D5A80" stroke-width="4"/><polygon points="42,35 65,50 42,65" fill="#F2A03D"/></svg>"##),
        ("badge_pro", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><rect x="10" y="30" width="80" height="40" rx="10" fill="#F2A03D"/><text x="50" y="58" font-family="sans-serif" font-weight="900" font-size="24" fill="#14161A" text-anchor="middle">PRO</text></svg>"##),
        ("badge_4k", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><rect x="10" y="30" width="80" height="40" rx="10" fill="#3D5A80"/><text x="50" y="58" font-family="sans-serif" font-weight="900" font-size="24" fill="#FFFFFF" text-anchor="middle">4K</text></svg>"##),
        ("badge_new", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><polygon points="50,15 85,35 85,75 50,90 15,75 15,35" fill="#8A5CF5"/><text x="50" y="58" font-family="sans-serif" font-weight="bold" font-size="20" fill="#FFFFFF" text-anchor="middle">NEW</text></svg>"##),
        ("thumbs_up", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><path d="M20 45 L20 80 L35 80 L35 45 Z M35 80 L65 80 C75 80 80 72 78 65 L82 50 C84 42 75 40 68 40 L58 40 L62 20 C64 12 55 12 50 18 L35 45 Z" fill="#3D5A80"/></svg>"##),
        ("target_focus", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><circle cx="50" cy="50" r="38" fill="none" stroke="#F2A03D" stroke-width="4" stroke-dasharray="15,6"/><circle cx="50" cy="50" r="8" fill="#F2A03D"/><line x1="50" y1="5" x2="50" y2="25" stroke="#F2A03D" stroke-width="4"/><line x1="50" y1="75" x2="50" y2="95" stroke="#F2A03D" stroke-width="4"/><line x1="5" y1="50" x2="25" y2="50" stroke="#F2A03D" stroke-width="4"/><line x1="75" y1="50" x2="95" y2="50" stroke="#F2A03D" stroke-width="4"/></svg>"##),
        ("smiley_cool", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><circle cx="50" cy="50" r="42" fill="#F2A03D"/><path d="M22 40 L45 40 L40 50 L25 50 Z M55 40 L78 40 L75 50 L60 50 Z" fill="#14161A"/><path d="M30 65 Q50 82 70 65" stroke="#14161A" stroke-width="6" fill="none" stroke-linecap="round"/></svg>"##),
        ("cut_scissors", r##"<svg viewBox="0 0 100 100" xmlns="http://www.w3.org/2000/svg"><circle cx="28" cy="30" r="14" fill="none" stroke="#E8EAED" stroke-width="5"/><circle cx="28" cy="70" r="14" fill="none" stroke="#E8EAED" stroke-width="5"/><line x1="38" y1="36" x2="80" y2="75" stroke="#E8EAED" stroke-width="5" stroke-linecap="round"/><line x1="38" y1="64" x2="80" y2="25" stroke="#E8EAED" stroke-width="5" stroke-linecap="round"/><circle cx="52" cy="50" r="4" fill="#F2A03D"/></svg>"##),
    ];

    for (name, svg) in stickers {
        let path = format!("assets/stickers/{}.svg", name);
        fs::write(path, svg).unwrap();
    }
}
