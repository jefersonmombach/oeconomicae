//! The Lançar screen (`docs/ui-design.md` › Lançar): a spending or income recorded in a few
//! fields, in today's cycle (for a card, the next one: the open statement) and dated today unless
//! changed. Before sending, it shows what is left of the budget of the cycle it goes in.

use oeconomicae_engine::Session;
use oeconomicae_model::{
    Direction, FiscalYearBook, Flow, SectionDisplay, SectionId, Settlement, YearState,
};
use oeconomicae_time::CivilDate;

use crate::cycle::{EntryDraft, cycle_choice, date_field, money_cell};
use crate::format;
use crate::theme::Tokens;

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
    egui::ScrollArea::both().show(ui, |ui| screen(ui, session, state, tokens));
}

fn screen(ui: &mut egui::Ui, session: &mut Session, state: &mut QuickEntryState, tokens: Tokens) {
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

    egui::Grid::new("quick_entry")
        .num_columns(2)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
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
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut draft.flow, Flow::Out, "Saída");
                        ui.radio_value(&mut draft.flow, Flow::In, "Entrada");
                    });
                    ui.end_row();
                }
            }

            ui.label("Data");
            date_field(
                ui,
                &mut draft.date,
                110.0,
                std::mem::take(&mut state.focus_date),
            );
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
    state.draft = Some(draft);

    ui.add_space(14.0);
    dated_today(ui, session, &book, today, tokens);
}

/// The entries dated today, so a launch shows up where it landed.
fn dated_today(
    ui: &mut egui::Ui,
    session: &Session,
    book: &FiscalYearBook,
    today: CivilDate,
    tokens: Tokens,
) {
    ui.heading(format!("Lançamentos de {}", format::date(today)));
    let entries: Vec<_> = session
        .year_data()
        .map(|data| data.entries.iter().filter(|e| e.date == today).collect())
        .unwrap_or_default();
    if entries.is_empty() {
        ui.colored_label(tokens.text_muted, "Nenhum lançamento com a data de hoje.");
        return;
    }
    egui::Grid::new("dated_today")
        .striped(true)
        .min_col_width(90.0)
        .show(ui, |ui| {
            for entry in entries {
                let section = book
                    .config()
                    .section(entry.section)
                    .map_or("?", |s| s.name.as_str());
                ui.colored_label(tokens.text_muted, section);
                ui.label(&entry.description);
                let amount = match entry.flow {
                    Flow::In => Some(entry.planned),
                    Flow::Out => entry.planned.checked_neg().ok(),
                };
                money_cell(ui, amount, tokens);
                ui.label(if entry.is_settled() {
                    "efetivado"
                } else {
                    "previsto"
                });
                ui.end_row();
            }
        });
}
