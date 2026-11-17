use egui::{Color32, Visuals};

/// Design tokens for dark and light themes (`docs/ui-design.md`).
#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub status_offline: Color32,
    pub status_online: Color32,
    pub sidebar_width: f32,
    pub radius_md: f32,
}

impl Tokens {
    pub const fn dark() -> Self {
        Self {
            bg_panel: Color32::from_rgb(24, 26, 31),
            bg_card: Color32::from_rgb(33, 36, 44),
            text_primary: Color32::from_rgb(235, 238, 244),
            text_muted: Color32::from_rgb(154, 162, 178),
            accent: Color32::from_rgb(76, 154, 255),
            status_offline: Color32::from_rgb(224, 168, 72),
            status_online: Color32::from_rgb(72, 199, 142),
            sidebar_width: 210.0,
            radius_md: 8.0,
        }
    }

    pub const fn light() -> Self {
        Self {
            bg_panel: Color32::from_rgb(244, 246, 249),
            bg_card: Color32::from_rgb(255, 255, 255),
            text_primary: Color32::from_rgb(24, 28, 36),
            text_muted: Color32::from_rgb(100, 110, 128),
            accent: Color32::from_rgb(37, 99, 235),
            status_offline: Color32::from_rgb(196, 128, 24),
            status_online: Color32::from_rgb(22, 163, 74),
            sidebar_width: 210.0,
            radius_md: 8.0,
        }
    }

    pub fn apply_visuals(&self, ctx: &egui::Context, dark: bool) {
        let mut visuals = if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.bg_panel;
        ctx.set_visuals(visuals);
    }
}
