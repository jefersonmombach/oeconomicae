//! The wait for Supabase: while an answer is on its way, a spinner over a dimmed backdrop locks
//! the whole app, so nothing is clicked or typed over data that is about to change. It covers
//! every action at once, because it follows [`Session::waiting`] and not each button.
//!
//! [`Session::waiting`]: oeconomicae_engine::Session::waiting

use oeconomicae_engine::Waiting;

const SPINNER_SIZE: f32 = 28.0;

pub const fn label(what: Waiting) -> &'static str {
    match what {
        Waiting::SigningIn => "Conectando...",
        Waiting::Saving => "Salvando...",
        Waiting::Loading => "Carregando...",
        Waiting::BackingUp => "Exportando...",
    }
}

/// Draws the wait over everything. As a modal it takes the pointer and the keyboard focus from
/// all that is below it; it has nothing to click, and Esc does not close it.
pub fn show(ctx: &egui::Context, what: Waiting) {
    egui::Modal::new(egui::Id::new("waiting")).show(ctx, |ui| {
        // As wide for every label: saving goes on to loading without a jump.
        ui.set_width(140.0);
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            ui.add(egui::Spinner::new().size(SPINNER_SIZE));
            ui.add_space(6.0);
            ui.label(label(what));
            ui.add_space(8.0);
        });
    });
}

/// Drops the actions a screen reader asked for in this frame: egui gives them to a widget even
/// when a modal covers it.
pub fn ignore_actions(ctx: &egui::Context) {
    ctx.input_mut(|input| {
        input
            .events
            .retain(|event| !matches!(event, egui::Event::AccessKitActionRequest(_)));
    });
}

/// True while a modal covers the layer `ui` is in: a field there cannot take the focus.
pub fn locked(ui: &egui::Ui) -> bool {
    let layer = ui.layer_id();
    !ui.memory(|memory| memory.allows_interaction(layer))
}
