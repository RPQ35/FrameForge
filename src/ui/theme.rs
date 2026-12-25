use egui::{Color32, Stroke, Style, Visuals, Rounding, Vec2, Margin};

pub struct Theme {
    pub bg_dark: Color32,
    pub panel_bg: Color32,
    pub panel_border: Color32,
    pub text: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub spacing_unit: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            bg_dark: Color32::from_rgb(0x14, 0x16, 0x1A),
            panel_bg: Color32::from_rgb(0x1C, 0x1F, 0x26),
            panel_border: Color32::from_rgb(0x2A, 0x2E, 0x37),
            text: Color32::from_rgb(0xE8, 0xEA, 0xED),
            accent: Color32::from_rgb(0xF2, 0xA0, 0x3D),
            accent_hover: Color32::from_rgb(0xFF, 0xB4, 0x5C),
            spacing_unit: 8.0,
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, theme: &Theme) {
    let mut visuals = Visuals::dark();
    visuals.override_text_color = Some(theme.text);
    visuals.panel_fill = theme.panel_bg;
    visuals.window_fill = theme.panel_bg;
    visuals.extreme_bg_color = theme.bg_dark;
    visuals.faint_bg_color = theme.bg_dark;
    
    // Non-interactive widgets
    visuals.widgets.noninteractive.bg_fill = theme.panel_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, theme.panel_border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, theme.text);
    visuals.widgets.noninteractive.rounding = Rounding::same(4.0);

    // Inactive widgets (buttons at rest)
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x24, 0x28, 0x32);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, theme.panel_border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, theme.text);
    visuals.widgets.inactive.rounding = Rounding::same(4.0);

    // Hovered widgets (20% opacity accent highlight)
    visuals.widgets.hovered.bg_fill = Color32::from_rgba_unmultiplied(0xF2, 0xA0, 0x3D, 51);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, theme.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(4.0);

    // Active (pressed) widgets (accent background, dark text)
    visuals.widgets.active.bg_fill = theme.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, theme.accent_hover);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, theme.bg_dark);
    visuals.widgets.active.rounding = Rounding::same(4.0);

    // Selection (selected buttons / toggles: accent background, dark text)
    visuals.selection.bg_fill = theme.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, theme.bg_dark);

    // Separators
    visuals.window_stroke = Stroke::new(1.0_f32, theme.panel_border);

    let mut style = Style {
        visuals,
        ..Default::default()
    };
    style.spacing.item_spacing = Vec2::new(6.0, 6.0);
    style.spacing.window_margin = Margin::same(theme.spacing_unit);
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    
    ctx.set_style(style);
}
