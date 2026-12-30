//! The Relatórios screen (`docs/sheets/gemini.md` §3.4): the sections and their items as
//! inflows and outflows, for a cycle or the whole fiscal year, and the balance of each money
//! account at the end of every cycle so far.

use oeconomicae_engine::{Column, Period, Report, Session};
use oeconomicae_model::{AccountId, FiscalYearBook, Flow};
use oeconomicae_money::Money;
use oeconomicae_time::CivilDate;

use crate::cycle::money_cell;
use crate::cycle_list::{block_frame, text_row};
use crate::format;
use crate::layout;
use crate::theme::Tokens;

/// The Relatórios screen's choices.
#[derive(Debug, Clone, Default)]
pub struct ReportsState {
    /// The fiscal year the choice belongs to (its label).
    pub year: Option<i32>,
    /// The period shown; `None` until a year is loaded (then the cycle holding today).
    pub period: Option<Period>,
}

impl ReportsState {
    /// Fiscal year `label` was loaded: a different year starts from today's cycle; the same year
    /// (reloaded after a change) keeps the choice.
    pub fn on_year_loaded(&mut self, label: i32) {
        if self.year != Some(label) {
            *self = Self {
                year: Some(label),
                period: None,
            };
        }
    }
}

/// A line of the inflows or outflows table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub kind: LineKind,
    pub label: String,
    pub planned: Money,
    pub actual: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Section,
    Item,
    Total,
}

/// The inflows (`Flow::In`) or outflows (`Flow::Out`) of `report`: each section that has any,
/// followed by its items that have any, and the total. Sections and items with nothing in that
/// direction are left out.
pub fn lines(book: &FiscalYearBook, report: &Report, flow: Flow) -> Vec<Line> {
    let side = |column: Column| match flow {
        Flow::In => column.inflow,
        Flow::Out => column.outflow,
    };
    let mut lines = Vec::new();
    for section in &report.sections {
        let (planned, actual) = (side(section.totals.planned), side(section.totals.actual));
        if planned.is_zero() && actual.is_zero() {
            continue;
        }
        let name = book
            .config()
            .section(section.section)
            .map_or_else(|| "?".to_string(), |s| s.name.clone());
        lines.push(Line {
            kind: LineKind::Section,
            label: name,
            planned,
            actual,
        });
        for item in &section.items {
            let (planned, actual) = (side(item.totals.planned), side(item.totals.actual));
            if planned.is_zero() && actual.is_zero() {
                continue;
            }
            lines.push(Line {
                kind: LineKind::Item,
                label: item.description.clone(),
                planned,
                actual,
            });
        }
    }
    lines.push(Line {
        kind: LineKind::Total,
        label: match flow {
            Flow::In => "Total de entradas".to_string(),
            Flow::Out => "Total de saídas".to_string(),
        },
        planned: side(report.totals.planned),
        actual: side(report.totals.actual),
    });
    lines
}

/// The cycles whose balances are shown: those that have started by `today`.
pub fn started_cycles(book: &FiscalYearBook, today: CivilDate) -> usize {
    book.calendar()
        .cycles()
        .iter()
        .take_while(|cycle| cycle.start() <= today)
        .count()
}

pub fn show(ui: &mut egui::Ui, session: &Session, state: &mut ReportsState, tokens: Tokens) {
    let Some(book) = session.fiscal_year().cloned() else {
        ui.colored_label(
            tokens.text_muted,
            "Nenhum exercício carregado. Configure um em Configurações.",
        );
        return;
    };
    let today = session.today();
    let period = *state
        .period
        .get_or_insert_with(|| Period::Cycle(book.calendar().default_cycle_index(today)));
    let period_label = |period: Period| match period {
        Period::Year => format!("Exercício {} inteiro", book.calendar().label()),
        Period::Cycle(index) => book
            .calendar()
            .cycles()
            .get(index)
            .map_or_else(String::new, |cycle| format::cycle(index, *cycle)),
    };
    let width = ui.available_width();
    let narrow = layout::is_narrow(ui.ctx(), tokens);
    layout::pickers(ui, narrow, |ui| {
        egui::ComboBox::from_id_salt("report_period")
            .selected_text(period_label(period))
            .show_ui(ui, |ui| {
                let choices = std::iter::once(Period::Year)
                    .chain((0..book.calendar().cycles().len()).map(Period::Cycle));
                for choice in choices {
                    if ui
                        .selectable_label(choice == period, period_label(choice))
                        .clicked()
                    {
                        state.period = Some(choice);
                    }
                }
            });
    });
    ui.add_space(8.0);

    let report = match session.report(period) {
        Ok(report) => report,
        Err(err) => {
            // The year changed under the choice; the next frame starts from today's cycle.
            state.period = None;
            ui.colored_label(tokens.status_offline, session.explain(&err));
            return;
        }
    };
    egui::ScrollArea::both().show(ui, |ui| {
        if narrow {
            ui.set_max_width(width);
        }
        tables(ui, session, &book, &report, today, tokens, narrow);
    });
}

fn tables(
    ui: &mut egui::Ui,
    session: &Session,
    book: &FiscalYearBook,
    report: &Report,
    today: CivilDate,
    tokens: Tokens,
    narrow: bool,
) {
    if narrow {
        flow_lists(ui, book, report, tokens);
    } else {
        flow_table(ui, book, report, tokens);
    }
    ui.colored_label(
        tokens.text_muted,
        "Transferências entre contas e ajustes de saldo não são entradas nem saídas; \
         aparecem nos saldos abaixo.",
    );
    ui.add_space(12.0);
    balances(ui, session, book, today, tokens, narrow);
}

/// Inflows minus outflows.
fn net(column: Column) -> Option<Money> {
    column.inflow.checked_sub(column.outflow).ok()
}

fn flow_table(ui: &mut egui::Ui, book: &FiscalYearBook, report: &Report, tokens: Tokens) {
    // One grid, so the inflow and outflow amounts line up.
    egui::Grid::new("report")
        .striped(true)
        .min_col_width(120.0)
        .show(ui, |ui| {
            for (title, flow) in [("Entradas", Flow::In), ("Saídas", Flow::Out)] {
                ui.label(egui::RichText::new(title).heading());
                ui.strong("Previsto");
                ui.strong("Realizado");
                ui.end_row();
                for line in lines(book, report, flow) {
                    match line.kind {
                        LineKind::Section | LineKind::Total => {
                            ui.strong(&line.label);
                        }
                        LineKind::Item => {
                            ui.horizontal(|ui| {
                                ui.add_space(16.0);
                                ui.colored_label(tokens.text_muted, &line.label);
                            });
                        }
                    }
                    money_cell(ui, Some(line.planned), tokens);
                    money_cell(ui, Some(line.actual), tokens);
                    ui.end_row();
                }
                ui.end_row();
            }
            ui.strong("Entradas − saídas");
            money_cell(ui, net(report.totals.planned), tokens);
            money_cell(ui, net(report.totals.actual), tokens);
            ui.end_row();
        });
}

/// [`flow_table`] on a phone: a block for the inflows and one for the outflows, the actual
/// amount at the right and the planned one below the name.
fn flow_lists(ui: &mut egui::Ui, book: &FiscalYearBook, report: &Report, tokens: Tokens) {
    let planned = |amount: Money| format!("previsto {}", format::amount(amount));
    for (title, flow) in [("Entradas", Flow::In), ("Saídas", Flow::Out)] {
        block_frame(ui, tokens, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).heading());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.strong("Realizado");
                });
            });
            for line in lines(book, report, flow) {
                let (name, note) = (egui::RichText::new(&line.label), planned(line.planned));
                match line.kind {
                    LineKind::Section | LineKind::Total => {
                        ui.separator();
                        text_row(ui, tokens, name.strong(), Some(line.actual), &note);
                    }
                    LineKind::Item => {
                        ui.horizontal_top(|ui| {
                            ui.add_space(16.0);
                            text_row(ui, tokens, name, Some(line.actual), &note);
                        });
                    }
                }
            }
        });
    }
    block_frame(ui, tokens, |ui| {
        let name = egui::RichText::new("Entradas − saídas").strong();
        let note = net(report.totals.planned).map_or_else(String::new, planned);
        text_row(ui, tokens, name, net(report.totals.actual), &note);
    });
}

fn balances(
    ui: &mut egui::Ui,
    session: &Session,
    book: &FiscalYearBook,
    today: CivilDate,
    tokens: Tokens,
    narrow: bool,
) {
    ui.heading("Saldos por conta");
    let history = match session.balance_history() {
        Ok(history) => history,
        Err(err) => {
            ui.colored_label(tokens.status_offline, session.explain(&err));
            return;
        }
    };
    let started = started_cycles(book, today);
    let name_of = |id| book.config().account(id).map_or("?", |a| a.name.as_str());
    if narrow {
        // One block per cycle: with an account per column, two already pass a phone's edge.
        let opening = history.iter().map(|a| (a.account, Some(a.opening)));
        balance_block(ui, tokens, "Saldo inicial", opening, name_of);
        for (index, cycle) in book.calendar().cycles().iter().enumerate().take(started) {
            let closing = history
                .iter()
                .map(|a| (a.account, a.closing.get(index).copied()));
            balance_block(ui, tokens, &format::cycle(index, *cycle), closing, name_of);
        }
    } else {
        egui::Grid::new("report_balances")
            .striped(true)
            .min_col_width(120.0)
            .show(ui, |ui| {
                ui.strong("Fim do ciclo");
                for account in &history {
                    ui.strong(name_of(account.account));
                }
                ui.end_row();
                ui.label("Saldo inicial");
                for account in &history {
                    money_cell(ui, Some(account.opening), tokens);
                }
                ui.end_row();
                for (index, cycle) in book.calendar().cycles().iter().enumerate().take(started) {
                    ui.label(format::cycle(index, *cycle));
                    for account in &history {
                        money_cell(ui, account.closing.get(index).copied(), tokens);
                    }
                    ui.end_row();
                }
            });
    }
    if started < book.calendar().cycles().len() {
        ui.colored_label(
            tokens.text_muted,
            "Os ciclos que ainda não começaram não têm saldo.",
        );
    }
}

/// The balances of every account at one point of the year, on a phone.
fn balance_block<'a>(
    ui: &mut egui::Ui,
    tokens: Tokens,
    title: &str,
    balances: impl Iterator<Item = (AccountId, Option<Money>)>,
    name_of: impl Fn(AccountId) -> &'a str,
) {
    block_frame(ui, tokens, |ui| {
        ui.strong(title);
        for (account, balance) in balances {
            text_row(ui, tokens, name_of(account).into(), balance, "");
        }
    });
}
