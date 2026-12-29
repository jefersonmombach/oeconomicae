//! Preferências: the signed-in user's own settings, kept in their profile so they follow them
//! to every device. Today the display: theme and font size.

use oeconomicae_engine::{FontSize, Session, json};

use crate::state::UiState;
use crate::theme::Tokens;

/// How much larger than the normal size `size` draws everything: text, fields, buttons and the
/// gaps between them, so the layout keeps its proportions. The larger sizes step up to three
/// times the normal one (decided by the owner on 2026-12-05: 1,15 and 1,3 read too small), with
/// one halfway to twice (2026-12-29: the step from normal to twice was too wide).
pub const fn scale(size: FontSize) -> f32 {
    match size {
        FontSize::Small => 0.9,
        FontSize::Normal => 1.0,
        FontSize::Medium => 1.5,
        FontSize::Large => 2.0,
        FontSize::ExtraLarge => 3.0,
    }
}

pub const fn label(size: FontSize) -> &'static str {
    match size {
        FontSize::Small => "Pequena",
        FontSize::Normal => "Normal",
        FontSize::Medium => "Média",
        FontSize::Large => "Grande",
        FontSize::ExtraLarge => "Muito grande",
    }
}

pub fn show(ui: &mut egui::Ui, session: &mut Session, state: &mut UiState, tokens: Tokens) {
    // Lines wrap and the screen scrolls, so every size stays within reach even when the
    // largest leaves little room.
    egui::ScrollArea::vertical().show(ui, |ui| {
        let signed_in = session.overview().supabase_connected;
        ui.colored_label(
            tokens.text_muted,
            if signed_in {
                "Suas preferências ficam no seu perfil e valem em qualquer aparelho em que você \
                 entrar."
            } else {
                "Sem login, estas preferências valem só até fechar o app."
            },
        );
        ui.add_space(10.0);
        egui::Frame::group(ui.style())
            .fill(tokens.bg_card)
            .corner_radius(tokens.radius_md)
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.strong("Tela");
                ui.add_space(8.0);
                ui.label("Tema");
                ui.horizontal_wrapped(|ui| {
                    let dark = state
                        .dark_mode
                        .unwrap_or_else(|| ui.ctx().system_theme() == Some(egui::Theme::Dark));
                    for (value, text) in [(false, "Claro"), (true, "Escuro")] {
                        if ui.radio(dark == value, text).clicked() && dark != value {
                            state.dark_mode = Some(value);
                            save(session, state, "profile.setTheme", json!({ "dark": value }));
                        }
                    }
                });
                ui.add_space(10.0);
                ui.label("Tamanho da fonte");
                // One per line, so the smaller sizes stay in view at the largest.
                ui.vertical(|ui| {
                    let current = state.font_size.unwrap_or(FontSize::Normal);
                    for size in FontSize::ALL {
                        if ui.radio(current == size, label(size)).clicked() && current != size {
                            state.font_size = Some(size);
                            save(
                                session,
                                state,
                                "profile.setFontSize",
                                json!({ "size": size.key() }),
                            );
                        }
                    }
                });
                ui.add_space(6.0);
                ui.colored_label(
                    tokens.text_muted,
                    "O tamanho da fonte muda também campos, botões e espaços da tela inteira.",
                );
            });
    });
}

/// Keeps a preference in the signed-in user's profile; without a sign-in it applies only here.
fn save(
    session: &mut Session,
    state: &mut UiState,
    command: &str,
    params: oeconomicae_engine::Value,
) {
    if !session.overview().supabase_connected {
        return;
    }
    if let Err(err) = session.dispatch(command, &params) {
        state.last_error = Some(format!(
            "A preferência não ficará salva: {}",
            session.explain(&err)
        ));
    }
}
