//! The Lançar screen (`docs/ui-design.md` › Lançar): a spending or income recorded in a few
//! fields, in today's cycle (for a card, the next one: the open statement) and dated today unless
//! changed. Before sending, it shows what is left of the budget of the cycle it goes in; below,
//! the entries already in that section and cycle.

use oeconomicae_engine::Session;
use oeconomicae_model::{
    Direction, Entry, FiscalYearBook, Flow, Section, SectionDisplay, SectionId, Settlement,
    YearState,
};

use crate::cycle::{EntryDraft, cycle_choice, date_field, money_cell};
use crate::cycle_list::{block_frame, text_row};
use crate::format;
use crate::layout;
use crate::theme::Tokens;
use crate::waiting;

/// The Lançar screen's form.
#[derive(Debug, Clone, Default)]
pub struct QuickEntryState {
    /// The fiscal year the form belongs to (its label).
    pub year: Option<i32>,
    pub draft: Option<EntryDraft>,
    /// This screen sent the change being saved.
    pub sending: bool,
    pub error: Option<String>,
    /// What was recorded last.
    pub notice: Option<String>,
    /// The Data field takes the focus on the next frame (after a save, for the next entry).
    pub focus_date: bool,
}

impl QuickEntryState {
    /// A change was saved: when it was this form's, the form keeps its section, date and
    /// direction for the next one, and the cursor goes back to the date.
    pub fn on_saved(&mut self) {
        if !std::mem::take(&mut self.sending) {
            return;
        }
        self.error = None;
        if let Some(draft) = &mut self.draft {
            self.notice = Some(format!(
                "Lançado: {} (R$ {}).",
                draft.description.trim(),
                draft.planned.trim()
            ));
            draft.description.clear();
            draft.planned.clear();
            self.focus_date = true;
        }
    }

    pub fn on_failed(&mut self, reason: String) {
        if std::mem::take(&mut self.sending) {
            self.error = Some(reason);
        }
    }

    /// Fiscal year `label` was loaded: a different year starts with an empty form.
    pub fn on_year_loaded(&mut self, label: i32) {
        if self.year != Some(label) {
            *self = Self {
                year: Some(label),
                ..Self::default()
            };
        }
    }
}

/// What is left of `section`'s budget in cycle `index`; `None` when the section has no budget.
pub fn budget_hint(
    session: &Session,
    book: &FiscalYearBook,
    section: SectionId,
    index: usize,
) -> Option<String> {
    let config = book.config();
    let section = config.section(section)?;
    let status = session.budget_status(section.id, index).ok().flatten()?;
    let range = book.calendar().cycles().get(index)?;
    let place = if section.settlement == Settlement::OnStatementPayment {
        format!("fatura paga no {}", format::cycle(index, *range))
    } else {
        format::cycle(index, *range)
    };
    let left = if status.remaining.minor() < 0 {
        let over = status.remaining.checked_neg().ok()?;
        format!("passou R$ {} do orçamento", format::amount(over))
    } else {
        format!("restam R$ {}", format::amount(status.remaining))
    };
    Some(format!("{} — {place}: {left}", section.name))
}

pub fn show(ui: &mut egui::Ui, session: &mut Session, state: &mut QuickEntryState, tokens: Tokens) {
    // The day's list grows with every launch: the screen scrolls to keep it within reach.
    let narrow = layout::is_narrow(ui.ctx(), tokens);
    let width = ui.available_width();
    egui::ScrollArea::both().show(ui, |ui| {
        if narrow {
            ui.set_max_width(width);
        }
        screen(ui, session, state, tokens, narrow);
    });
}

fn screen(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut QuickEntryState,
    tokens: Tokens,
    narrow: bool,
) {
    let Some(book) = session.fiscal_year().cloned() else {
        ui.colored_label(
            tokens.text_muted,
            "Nenhum exercício carregado. Configure um em Configurações.",
        );
        return;
    };
    if book.state() != YearState::Operating {
        let reason = if book.state() == YearState::Reopened {
            "O exercício está reaberto para ajustes; lance depois de retomar a operação em \
             Configurações."
        } else {
            "Só é possível lançar num exercício em operação."
        };
        ui.colored_label(tokens.text_muted, reason);
        return;
    }
    let today = session.today();
    let mut sections: Vec<_> = book.config().sections.iter().collect();
    sections.sort_by_key(|s| s.order);
    let mut draft = state.draft.take().unwrap_or_else(|| {
        // Day-to-day spending goes to the sub-sheets; the first one is the usual choice.
        let first = sections
            .iter()
            .find(|s| s.display == SectionDisplay::Subsheet)
            .or(sections.first())
            .map(|s| s.id.to_string());
        let cycle = first
            .as_deref()
            .and_then(|id| sections.iter().find(|s| s.id.to_string() == id))
            .and_then(|s| session.suggested_cycle(s.id))
            .unwrap_or(0);
        EntryDraft::new_in(first, cycle, today, Flow::Out)
    });
    let section = sections
        .iter()
        .find(|s| draft.section.as_deref() == Some(s.id.to_string().as_str()))
        .copied();

    let grid = egui::Grid::new("quick_entry")
        .num_columns(2)
        .spacing([12.0, 8.0]);
    let tight = layout::is_tight(ui, narrow);
    layout::grid(ui, grid, tight, |ui| {
        ui.label("Seção");
        egui::ComboBox::from_id_salt("quick_entry_section")
            .selected_text(section.map_or("escolha", |s| s.name.as_str()))
            .show_ui(ui, |ui| {
                for choice in &sections {
                    let id = choice.id.to_string();
                    let picked = ui
                        .selectable_value(&mut draft.section, Some(id), &choice.name)
                        .clicked();
                    // Another section goes in its own usual cycle.
                    if picked && let Some(cycle) = session.suggested_cycle(choice.id) {
                        draft.cycle = cycle;
                    }
                }
            });
        ui.end_row();
        ui.label("Ciclo");
        cycle_choice(ui, session, &book, &mut draft.cycle, "quick_entry_cycle");
        ui.end_row();

        // A section that only takes one direction fixes it.
        match section.map(|s| s.direction) {
            Some(Direction::In) => draft.flow = Flow::In,
            Some(Direction::Out) => draft.flow = Flow::Out,
            Some(Direction::Both) | None => {
                ui.label("Tipo");
                layout::row(ui, narrow, |ui| {
                    ui.radio_value(&mut draft.flow, Flow::Out, "Saída");
                    ui.radio_value(&mut draft.flow, Flow::In, "Entrada");
                });
                ui.end_row();
            }
        }

        ui.label("Data");
        // While the screen is locked the field cannot keep the focus: it waits.
        let focus = !waiting::locked(ui) && std::mem::take(&mut state.focus_date);
        date_field(ui, &mut draft.date, 110.0, focus);
        ui.end_row();
        ui.label("Descrição");
        ui.add(egui::TextEdit::singleline(&mut draft.description).desired_width(260.0));
        ui.end_row();
        ui.label("Valor (R$)");
        ui.add(
            egui::TextEdit::singleline(&mut draft.planned)
                .hint_text("0,00")
                .desired_width(110.0),
        );
        ui.end_row();
    });

    if let Some(section) = section {
        if let Some(hint) = budget_hint(session, &book, section.id, draft.cycle) {
            ui.colored_label(tokens.text_muted, hint);
        }
        if section.settlement == Settlement::OnExecute {
            ui.colored_label(
                tokens.text_muted,
                "Fica previsto; marque Executado em Ciclo quando for pago ou recebido.",
            );
        }
    }

    ui.add_space(6.0);
    let busy = session.overview().saving;
    if ui.add_enabled(!busy, egui::Button::new("Lançar")).clicked() {
        state.notice = None;
        let result = draft.command().and_then(|(id, params)| {
            session
                .dispatch(id, &params)
                .map_err(|err| session.explain(&err))
        });
        match result {
            Ok(_) => {
                state.error = None;
                state.sending = true;
            }
            Err(err) => state.error = Some(err),
        }
    }
    if let Some(error) = &state.error {
        ui.colored_label(tokens.status_offline, error);
    }
    if let Some(notice) = &state.notice {
        ui.colored_label(tokens.status_online, notice);
    }
    let cycle = draft.cycle;
    state.draft = Some(draft);

    ui.add_space(14.0);
    if let Some(section) = section {
        launched(ui, session, &book, section, cycle, tokens, narrow);
    }
}

/// `section`'s entries in cycle `cycle`, whatever their dates, the latest date first.
pub fn launched_in(session: &Session, section: SectionId, cycle: usize) -> Vec<Entry> {
    let mut entries = session.entries_in(section, cycle);
    entries.reverse();
    entries
}

/// The entries of the section and cycle the form is on, so a launch shows up where it landed.
fn launched(
    ui: &mut egui::Ui,
    session: &Session,
    book: &FiscalYearBook,
    section: &Section,
    cycle: usize,
    tokens: Tokens,
    narrow: bool,
) {
    let place = book
        .calendar()
        .cycles()
        .get(cycle)
        .map_or_else(String::new, |range| format::cycle(cycle, *range));
    ui.heading(format!("Lançamentos de {} — {place}", section.name));
    let entries = launched_in(session, section.id, cycle);
    if entries.is_empty() {
        ui.colored_label(tokens.text_muted, "Nenhum lançamento nesta seção e ciclo.");
        return;
    }
    let signed = |entry: &Entry| match entry.flow {
        Flow::In => Some(entry.planned),
        Flow::Out => entry.planned.checked_neg().ok(),
    };
    let state = |entry: &Entry| {
        if entry.is_settled() {
            "efetivado"
        } else {
            "previsto"
        }
    };
    if narrow {
        block_frame(ui, tokens, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                if index > 0 {
                    ui.separator();
                }
                let note = format!("{} · {}", format::date(entry.date), state(entry));
                text_row(
                    ui,
                    tokens,
                    (&entry.description).into(),
                    signed(entry),
                    &note,
                );
            }
        });
        return;
    }
    egui::Grid::new("launched")
        .striped(true)
        .min_col_width(90.0)
        .show(ui, |ui| {
            for entry in entries {
                ui.colored_label(tokens.text_muted, format::date(entry.date));
                ui.label(&entry.description);
                money_cell(ui, signed(&entry), tokens);
                ui.label(state(&entry));
                ui.end_row();
            }
        });
}
