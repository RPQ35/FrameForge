use std::time::{Duration, Instant};
use egui::{Color32, Stroke, Rounding};

#[derive(Clone, Debug, PartialEq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub message: String,
    pub kind: ToastKind,
    pub created_at: Instant,
    pub duration: Duration,
}

pub struct ToastManager {
    toasts: Vec<Toast>,
}

impl Default for ToastManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ToastManager {
    pub fn new() -> Self {
        Self { toasts: Vec::new() }
    }

    pub fn info(&mut self, message: impl Into<String>) {
        self.add(message, ToastKind::Info, Duration::from_secs(4));
    }

    pub fn success(&mut self, message: impl Into<String>) {
        self.add(message, ToastKind::Success, Duration::from_secs(5));
    }

    pub fn warning(&mut self, message: impl Into<String>) {
        self.add(message, ToastKind::Warning, Duration::from_secs(6));
    }

    pub fn error(&mut self, message: impl Into<String>) {
        self.add(message, ToastKind::Error, Duration::from_secs(8));
    }

    pub fn add(&mut self, message: impl Into<String>, kind: ToastKind, duration: Duration) {
        self.toasts.push(Toast {
            message: message.into(),
            kind,
            created_at: Instant::now(),
            duration,
        });
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        self.toasts.retain(|t| now.duration_since(t.created_at) < t.duration);

        if self.toasts.is_empty() {
            return;
        }

        let screen_rect = ctx.screen_rect();
        let mut y_offset = screen_rect.max.y - 72.0;

        for toast in self.toasts.iter().rev() {
            let (bg_color, stroke_color, icon) = match toast.kind {
                ToastKind::Info => (Color32::from_rgb(0x1C, 0x22, 0x2E), Color32::from_rgb(0x3D, 0x5A, 0x80), "[i]"),
                ToastKind::Success => (Color32::from_rgb(0x1A, 0x2B, 0x24), Color32::from_rgb(0x2F, 0x6F, 0x5E), "[ok]"),
                ToastKind::Warning => (Color32::from_rgb(0x2E, 0x28, 0x1A), Color32::from_rgb(0xF2, 0xA0, 0x3D), "[!]"),
                ToastKind::Error => (Color32::from_rgb(0x32, 0x1A, 0x1C), Color32::from_rgb(0xE5, 0x48, 0x4D), "[x]"),
            };

            egui::Area::new(egui::Id::new("toast_area").with(&toast.message).with(toast.created_at))
                .fixed_pos(egui::pos2(screen_rect.max.x - 340.0, y_offset - 48.0))
                .order(egui::Order::Tooltip)
                .show(ctx, |ui| {
                    egui::Frame::none()
                        .fill(bg_color)
                        .stroke(Stroke::new(1.0_f32, stroke_color))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_max_width(300.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(icon).color(stroke_color).strong());
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new(&toast.message).color(Color32::from_rgb(0xE8, 0xEA, 0xED)).size(13.0));
                            });
                        });
                });

            y_offset -= 54.0;
        }
    }
}
