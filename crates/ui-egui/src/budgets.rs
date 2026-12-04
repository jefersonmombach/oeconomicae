//! The Orçamentos screen: each section with a budget, cycle by cycle, with what was spent and
//! what is left (`docs/sheets/gemini.md` §3.2.2). Budgets are changed in Ciclo, cycle by cycle.

use oeconomicae_engine::{BudgetStatus, EngineError, Session};
use oeconomicae_model::{FiscalYearBook, Settlement};

use crate::cycle::money_cell;
use crate::format;
use crate::theme::Tokens;

/// One section's budget in every cycle of the year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetTable {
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
                section: section.name.clone(),
                card: section.settlement == Settlement::OnStatementPayment,
                cycles,
            });
        }
    }
    Ok(tables)
}

pub fn show(ui: &mut egui::Ui, session: &Session, tokens: Tokens) {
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
    ui.colored_label(
        tokens.text_muted,
        "O gasto conta o valor efetivado ou, antes disso, o previsto. Para mudar o orçamento de \
         um ciclo, use a sub-planilha da seção em Ciclo.",
    );
    let today = session.current_cycle().map(|(index, _)| index);
    egui::ScrollArea::both().show(ui, |ui| {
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
                        let mut label = format::cycle(*index, *cycle);
                        if today == Some(*index) {
                            label.push_str(" (atual)");
                        }
                        ui.label(label);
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
