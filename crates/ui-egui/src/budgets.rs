//! The Orçamentos screen: each section with a budget, cycle by cycle, with what was spent and
//! what is left (`docs/sheets/gemini.md` §3.2.2). Budgets are changed in Ciclo, cycle by cycle.
//! At the top, a cycle, the sections to tell about and "Comunicar Situação": it copies their
//! situation as text, for the user to paste wherever they talk with the family. A card section's
//! situation is the next cycle's, the one whose statement today's purchases go to.

use std::collections::BTreeSet;

use oeconomicae_engine::{BudgetStatus, EngineError, Session};
use oeconomicae_model::{FiscalYearBook, SectionId, Settlement};
use oeconomicae_time::Cycle;

use crate::cycle::money_cell;
use crate::cycle_list::{block_frame, text_row};
use crate::format;
use crate::layout;
use crate::theme::Tokens;

/// The Orçamentos screen's choices: the cycle and sections whose situation is communicated.
#[derive(Debug, Clone, Default)]
pub struct BudgetsState {
    /// The fiscal year the choices belong to (its label).
    pub year: Option<i32>,
    /// `None` until a year is loaded (then the cycle holding today).
    pub cycle: Option<usize>,
    /// The sections unchecked for the message (every section with a budget starts checked).
    pub left_out: BTreeSet<SectionId>,
    /// The message was just copied (until the choices change).
    pub copied: bool,
}

impl BudgetsState {
    /// Fiscal year `label` was loaded: a different year starts from today's cycle, every section
    /// checked; the same year (reloaded after a change) keeps the choices.
    pub fn on_year_loaded(&mut self, label: i32) {
        if self.year != Some(label) {
            *self = Self {
                year: Some(label),
                ..Self::default()
            };
        }
    }
}

/// One section's budget in every cycle of the year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetTable {
    pub id: SectionId,
    pub section: String,
    /// A card section: its purchases count in the cycle their statement is paid in.
    pub card: bool,
    /// Each cycle's index and status, in cycle order.
    pub cycles: Vec<(usize, BudgetStatus)>,
}

/// The sections that have a budget in any cycle, in their configured order.
pub fn budget_tables(
    session: &Session,
    book: &FiscalYearBook,
) -> Result<Vec<BudgetTable>, EngineError> {
    let mut sections: Vec<_> = book.config().sections.iter().collect();
    sections.sort_by_key(|s| s.order);
    let mut tables = Vec::new();
    for section in sections {
        let mut cycles = Vec::new();
        for index in 0..book.calendar().cycles().len() {
            if let Some(status) = session.budget_status(section.id, index)? {
                cycles.push((index, status));
            }
        }
        if !cycles.is_empty() {
            tables.push(BudgetTable {
                id: section.id,
                section: section.name.clone(),
                card: section.settlement == Settlement::OnStatementPayment,
                cycles,
            });
        }
    }
    Ok(tables)
}

/// The text telling the situation of `tables` as seen from cycle `cycle`: each section's
/// budget, spent and left, in the tables' order, a card section's in the next cycle (the open
/// statement's) and the others' in `cycle`; a section without a budget in its cycle is left out.
/// `None` when nothing is left to tell.
pub fn situation_text(
    tables: &[&BudgetTable],
    book: &FiscalYearBook,
    cycle: usize,
) -> Option<String> {
    let cycles = book.calendar().cycles();
    let mut text = String::from("Situação dos orçamentos:\n");
    let mut any = false;
    for table in tables {
        let Some(section) = book.config().section(table.id) else {
            continue;
        };
        let index = section.settlement.spending_cycle(cycle);
        let Some(range) = cycles.get(index) else {
            continue;
        };
        let Some((_, status)) = table.cycles.iter().find(|(i, _)| *i == index) else {
            continue;
        };
        any = true;
        text.push_str(&format!(
            "\n{} ({})\n  Orçamento: R$ {}\n  Gasto: R$ {}\n  Resta: R$ {}\n",
            table.section,
            format::cycle(index, *range),
            format::amount(status.budget),
            format::amount(status.spent),
            format::amount(status.remaining)
        ));
        if status.remaining.minor() < 0 {
            text.push_str("  Acima do orçamento.\n");
        }
    }
    any.then_some(text)
}

pub fn show(ui: &mut egui::Ui, session: &Session, state: &mut BudgetsState, tokens: Tokens) {
    let Some(book) = session.fiscal_year().cloned() else {
        ui.colored_label(
            tokens.text_muted,
            "Nenhum exercício carregado. Configure um em Configurações.",
        );
        return;
    };
    let tables = match budget_tables(session, &book) {
        Ok(tables) => tables,
        Err(err) => {
            ui.colored_label(tokens.status_offline, session.explain(&err));
            return;
        }
    };
    if tables.is_empty() {
        ui.colored_label(
            tokens.text_muted,
            "Nenhuma seção deste exercício tem orçamento.",
        );
        return;
    }
    let narrow = layout::is_narrow(ui.ctx(), tokens);
    let width = ui.available_width();
    let mut top = |ui: &mut egui::Ui| {
        communicate(ui, session, state, &book, &tables, narrow);
        ui.add_space(6.0);
        ui.colored_label(
            tokens.text_muted,
            "O gasto conta o valor efetivado ou, antes disso, o previsto. Para mudar o orçamento \
             de um ciclo, use a sub-planilha da seção em Ciclo.",
        );
    };
    if !narrow {
        top(ui);
    }
    let today = session.current_cycle().map(|(index, _)| index);
    egui::ScrollArea::both().show(ui, |ui| {
        if narrow {
            ui.set_max_width(width);
            // It would take most of a phone's height if it did not scroll away.
            top(ui);
        }
        for table in &tables {
            ui.add_space(10.0);
            ui.strong(&table.section);
            if table.card {
                ui.colored_label(
                    tokens.text_muted,
                    "Compras no cartão contam no ciclo em que a fatura é paga; as feitas hoje, \
                     no ciclo seguinte (fatura aberta).",
                );
            }
            if narrow {
                budget_list(ui, table, &book, today, tokens);
                continue;
            }
            egui::Grid::new(format!("budget_{}", table.section))
                .striped(true)
                .min_col_width(110.0)
                .show(ui, |ui| {
                    ui.strong("Ciclo");
                    ui.strong("Orçamento");
                    ui.strong("Gasto");
                    ui.strong("Resta");
                    ui.end_row();
                    for (index, status) in &table.cycles {
                        let Some(cycle) = book.calendar().cycles().get(*index) else {
                            continue;
                        };
                        ui.label(cycle_label(*index, *cycle, today));
                        money_cell(ui, Some(status.budget), tokens);
                        money_cell(ui, Some(status.spent), tokens);
                        money_cell(ui, Some(status.remaining), tokens);
                        if status.remaining.minor() < 0 {
                            ui.colored_label(tokens.over_budget, "acima do orçamento");
                        }
                        ui.end_row();
                    }
                });
        }
    });
}

fn cycle_label(index: usize, cycle: Cycle, today: Option<usize>) -> String {
    let mut label = format::cycle(index, cycle);
    if today == Some(index) {
        label.push_str(" (atual)");
    }
    label
}

/// A section's cycles on a phone: what is left at the right, the budget and the spent below.
fn budget_list(
    ui: &mut egui::Ui,
    table: &BudgetTable,
    book: &FiscalYearBook,
    today: Option<usize>,
    tokens: Tokens,
) {
    block_frame(ui, tokens, |ui| {
        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
            ui.strong("Resta");
        });
        for (index, status) in &table.cycles {
            let Some(cycle) = book.calendar().cycles().get(*index) else {
                continue;
            };
            ui.separator();
            let mut label = egui::RichText::new(cycle_label(*index, *cycle, today));
            if today == Some(*index) {
                label = label.strong();
            }
            let mut note = format!(
                "orçamento {} · gasto {}",
                format::amount(status.budget),
                format::amount(status.spent)
            );
            if status.remaining.minor() < 0 {
                note.push_str("\nacima do orçamento");
            }
            text_row(ui, tokens, label, Some(status.remaining), &note);
        }
    });
}

/// The cycle and sections to communicate and "Comunicar Situação", which copies their
/// situation as text (disabled when there is nothing to tell).
fn communicate(
    ui: &mut egui::Ui,
    session: &Session,
    state: &mut BudgetsState,
    book: &FiscalYearBook,
    tables: &[BudgetTable],
    narrow: bool,
) {
    let cycles = book.calendar().cycles();
    let chosen = *state
        .cycle
        .get_or_insert_with(|| book.calendar().default_cycle_index(session.today()));
    let mut picked = chosen;
    let choices = |ui: &mut egui::Ui| {
        let shown = cycles
            .get(chosen)
            .map_or_else(String::new, |range| format::cycle(chosen, *range));
        egui::ComboBox::from_id_salt("budgets_cycle")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (index, range) in cycles.iter().enumerate() {
                    ui.selectable_value(&mut picked, index, format::cycle(index, *range));
                }
            });
        for table in tables {
            let mut checked = !state.left_out.contains(&table.id);
            let label = if table.card {
                format!("{} (próximo ciclo)", table.section)
            } else {
                table.section.clone()
            };
            if ui.checkbox(&mut checked, label).changed() {
                state.copied = false;
                if checked {
                    state.left_out.remove(&table.id);
                } else {
                    state.left_out.insert(table.id);
                }
            }
        }
    };
    if narrow {
        layout::pickers(ui, narrow, choices);
    } else {
        ui.horizontal_wrapped(choices);
    }
    if picked != chosen {
        state.copied = false;
    }
    state.cycle = Some(picked);
    let included: Vec<&BudgetTable> = tables
        .iter()
        .filter(|t| !state.left_out.contains(&t.id))
        .collect();
    let text = situation_text(&included, book, picked);
    layout::row(ui, narrow, |ui| {
        let button = ui
            .add_enabled(text.is_some(), egui::Button::new("Comunicar Situação"))
            .on_hover_text(
                "Copia o orçamento, o gasto e o restante das seções marcadas: as de cartão no \
                 ciclo seguinte (fatura aberta), as outras neste ciclo. Cole onde quiser.",
            )
            .on_disabled_hover_text("Nenhuma seção marcada tem orçamento nesse ciclo.");
        if button.clicked()
            && let Some(text) = text
        {
            ui.ctx().copy_text(text);
            state.copied = true;
        }
        if state.copied {
            ui.label("Texto copiado. Cole onde quiser.");
        }
    });
}
