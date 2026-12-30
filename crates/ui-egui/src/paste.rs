//! The menu a long touch (or a right click) opens on a text field, to paste into it. The fields
//! are drawn by egui, so the browser does not know them and never offers its own menu there.
//! It covers every field at once, because it follows what was pressed and not each field.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use egui::text_edit::TextEditState;

use crate::layout;
use crate::theme::Tokens;

/// The menu's only item.
pub const PASTE: &str = "Colar";

/// Receives the clipboard's text, or why it could not be read, in words for the user.
pub type OnRead = Box<dyn FnOnce(Result<String, String>) + Send>;

/// Reads the text in the device's clipboard. The answer may come later: a browser may ask the
/// user first.
pub trait ClipboardReader: fmt::Debug + Send + Sync {
    fn read(&self, on_read: OnRead);
}

/// An answer on its way from the clipboard, with the field it is for.
type Answer = (egui::Id, Result<String, String>);

pub struct PasteMenu {
    clipboard: Arc<dyn ClipboardReader>,
    /// The field last pressed, which the menu belongs to.
    field: Option<egui::Id>,
    answer: Arc<Mutex<Option<Answer>>>,
}

impl PasteMenu {
    pub fn new(clipboard: Arc<dyn ClipboardReader>) -> Self {
        Self {
            clipboard,
            field: None,
            answer: Arc::default(),
        }
    }

    /// Gives a text that arrived to its field, as if typed at the cursor; call it before the
    /// fields are drawn. `Err` says why there is nothing to paste.
    pub fn deliver(&self, ctx: &egui::Context) -> Result<(), String> {
        let answer = self
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some((field, text)) = answer else {
            return Ok(());
        };
        let text = text?;
        if text.is_empty() {
            return Err("Não há texto copiado para colar.".to_string());
        }
        // Tapping the menu took the focus from the field, and only the focused one is pasted into.
        ctx.memory_mut(|memory| memory.request_focus(field));
        ctx.input_mut(|input| input.events.push(egui::Event::Paste(text)));
        Ok(())
    }

    /// Draws the menu while it is open; call it after the fields are drawn.
    pub fn show(&mut self, ctx: &egui::Context, tokens: Tokens) {
        let pressed = ctx
            .viewport(|viewport| viewport.interact_widgets.clicked)
            .filter(|id| {
                ctx.read_response(*id)
                    .is_some_and(|response| response.secondary_clicked())
                    && TextEditState::load(ctx, *id).is_some()
            });
        if pressed.is_some() {
            self.field = pressed;
        }
        let Some(field) = self.field else { return };
        let Some(response) = ctx.read_response(field) else {
            self.field = None;
            return;
        };
        egui::Popup::context_menu(&response).show(|ui| {
            let height = layout::touch_height(ui, tokens);
            let size = egui::vec2(2.0 * height, height);
            if ui.add(egui::Button::new(PASTE).min_size(size)).clicked() {
                // At once: a browser lets a page read the clipboard only in answer to a tap.
                self.read_for(ctx, field);
            }
        });
    }

    fn read_for(&self, ctx: &egui::Context, field: egui::Id) {
        let ctx = ctx.clone();
        let answer = Arc::clone(&self.answer);
        self.clipboard.read(Box::new(move |text| {
            *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some((field, text));
            ctx.request_repaint();
        }));
    }
}
