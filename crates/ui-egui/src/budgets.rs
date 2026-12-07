//! The Orçamentos screen: each section with a budget, cycle by cycle, with what was spent and
//! what is left (`docs/sheets/gemini.md` §3.2.2). Budgets are changed in Ciclo, cycle by cycle.
//! At the top, a cycle and "Comunicar Situação": it opens the user's e-mail program with that
//! cycle's situation addressed to the rest of the family; the user sends it from there (the app
//! sends no e-mail itself).

use oeconomicae_engine::{BudgetStatus, EngineError, Session};
use oeconomicae_model::{FiscalYearBook, Settlement};

use crate::cycle::{default_cycle, money_cell};
use crate::format;
use crate::theme::Tokens;

/// The Orçamentos screen's choice: the cycle whose situation is communicated.
#[derive(Debug, Clone, Default)]
pub struct BudgetsState {
    /// The fiscal year the choice belongs to (its label).
    pub year: Option<i32>,
    /// `None` until a year is loaded (then the cycle holding today).
    pub cycle: Option<usize>,
}

impl BudgetsState {
    /// Fiscal year `label` was loaded: a different year starts from today's cycle; the same year
    /// (reloaded after a change) keeps the choice.
    pub fn on_year_loaded(&mut self, label: i32) {
        if self.year != Some(label) {
            *self = Self {
                year: Some(label),
                cycle: None,
            };
        }
    }
}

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

/// The e-mail telling cycle `cycle`'s situation (subject, body): each section's budget, spent
/// and left, in the tables' order; `None` when no section has a budget in that cycle.
pub fn situation_mail(
    tables: &[BudgetTable],
    book: &FiscalYearBook,
    cycle: usize,
) -> Option<(String, String)> {
    let range = book.calendar().cycles().get(cycle)?;
    let name = format::cycle(cycle, *range);
    let mut body = format!("Situação dos orçamentos no {name}:\n");
    let mut any = false;
    for table in tables {
        let Some((_, status)) = table.cycles.iter().find(|(index, _)| *index == cycle) else {
            continue;
        };
        any = true;
        body.push_str(&format!(
            "\n{}\n  Orçamento: R$ {}\n  Gasto: R$ {}\n  Resta: R$ {}\n",
            table.section,
            format::amount(status.budget),
            format::amount(status.spent),
            format::amount(status.remaining)
        ));
        if status.remaining.minor() < 0 {
            body.push_str("  Acima do orçamento.\n");
        }
    }
    any.then(|| (format!("Situação dos orçamentos — {name}"), body))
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
    communicate(ui, session, state, &book, &tables);
    ui.add_space(6.0);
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

/// The cycle to communicate and "Comunicar Situação", which opens the user's e-mail program
/// with that cycle's situation for the other members (disabled when there are none).
fn communicate(
    ui: &mut egui::Ui,
    session: &Session,
    state: &mut BudgetsState,
    book: &FiscalYearBook,
    tables: &[BudgetTable],
) {
    let cycles = book.calendar().cycles();
    let chosen = *state
        .cycle
        .get_or_insert_with(|| default_cycle(book, session.today()));
    let recipients = session.other_members_emails();
    ui.horizontal(|ui| {
        let shown = cycles
            .get(chosen)
            .map_or_else(String::new, |range| format::cycle(chosen, *range));
        let mut picked = chosen;
        egui::ComboBox::from_id_salt("budgets_cycle")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (index, range) in cycles.iter().enumerate() {
                    ui.selectable_value(&mut picked, index, format::cycle(index, *range));
                }
            });
        state.cycle = Some(picked);
        let button = ui
            .add_enabled(
                !recipients.is_empty(),
                egui::Button::new("Comunicar Situação"),
            )
            .on_hover_text(
                "Abre o seu programa de e-mail com o orçamento, o gasto e o restante de cada \
                 seção neste ciclo, para os demais integrantes da família.",
            )
            .on_disabled_hover_text("Não há outros integrantes na família.");
        if button.clicked()
            && let Some((subject, body)) = situation_mail(tables, book, picked)
        {
            let url = format::mailto(&recipients, &subject, &body);
            ui.ctx().open_url(egui::OpenUrl::same_tab(url));
        }
    });
}
