use egui::{Color32, Stroke, Visuals};

/// Design tokens for dark and light themes (`docs/ui-design.md`).
#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub bg_panel: Color32,
    pub bg_card: Color32,
    pub input_bg: Color32,
    pub input_border: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub status_offline: Color32,
    pub status_online: Color32,
    /// Negative amounts and overspent budgets; always paired with a minus sign or text.
    pub over_budget: Color32,
    pub sidebar_width: f32,
    pub radius_md: f32,
    /// Windows narrower than this, in dp, get the phone's layout (`crate::layout`).
    pub narrow_below: f32,
    /// The least height of what is touched on a phone, in dp.
    pub touch_target: f32,
}

impl Tokens {
    pub const fn dark() -> Self {
        Self {
            bg_panel: Color32::from_rgb(24, 26, 31),
            bg_card: Color32::from_rgb(33, 36, 44),
            input_bg: Color32::from_rgb(20, 22, 27),
            input_border: Color32::from_rgb(92, 100, 118),
            text_primary: Color32::from_rgb(235, 238, 244),
            text_muted: Color32::from_rgb(154, 162, 178),
            accent: Color32::from_rgb(76, 154, 255),
            status_offline: Color32::from_rgb(224, 168, 72),
            status_online: Color32::from_rgb(72, 199, 142),
            over_budget: Color32::from_rgb(248, 113, 113),
            sidebar_width: 210.0,
            radius_md: 8.0,
            narrow_below: 600.0,
            touch_target: 48.0,
        }
    }

    pub const fn light() -> Self {
        Self {
            bg_panel: Color32::from_rgb(244, 246, 249),
            bg_card: Color32::from_rgb(255, 255, 255),
            input_bg: Color32::from_rgb(250, 251, 253),
            input_border: Color32::from_rgb(90, 98, 114),
            text_primary: Color32::from_rgb(24, 28, 36),
            text_muted: Color32::from_rgb(100, 110, 128),
            accent: Color32::from_rgb(37, 99, 235),
            status_offline: Color32::from_rgb(196, 128, 24),
            status_online: Color32::from_rgb(22, 163, 74),
            over_budget: Color32::from_rgb(185, 28, 28),
            sidebar_width: 210.0,
            radius_md: 8.0,
            narrow_below: 600.0,
            touch_target: 48.0,
        }
    }

    pub const fn for_theme(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    /// Makes `ctx` use this theme's colours. The theme is set too, so egui does not switch to
    /// its own colours when the system's theme changes.
    pub fn apply_visuals(&self, ctx: &egui::Context, dark: bool) {
        let mut visuals = if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.panel_fill = self.bg_panel;
        visuals.extreme_bg_color = self.input_bg;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.2, self.input_border);
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.4, self.text_primary);
        visuals.widgets.active.bg_stroke = Stroke::new(1.6, self.accent);
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.set_visuals(visuals);
    }
}
