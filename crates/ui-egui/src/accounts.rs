//! The Contas screen: each money account with its balance today, and a money account's
//! movements as the bank lists them (settled entries, transfers, adjustments), each with the
//! balance after it, to compare with the bank statement.

use oeconomicae_engine::{Movement, MovementKind, Period, Session};
use oeconomicae_model::{AccountId, AccountKind, FiscalYearBook};
use oeconomicae_money::Money;
use oeconomicae_time::CivilDate;

use crate::cycle::{default_account, money_cell};
use crate::cycle_list::{block_frame, text_row};
use crate::format;
use crate::layout;
use crate::theme::Tokens;

/// The Contas screen's choices.
#[derive(Debug, Clone, Default)]
pub struct AccountsState {
    /// The fiscal year the choices belong to (its label).
    pub year: Option<i32>,
    /// The account whose movements are shown; `None` until a year is loaded.
    pub account: Option<AccountId>,
    /// The span of movements shown; `None` until a year is loaded (then today's cycle).
    pub period: Option<Period>,
}

impl AccountsState {
    /// Fiscal year `label` was loaded: a different year starts over; the same year (reloaded
    /// after a change) keeps the choices.
    pub fn on_year_loaded(&mut self, label: i32) {
        if self.year != Some(label) {
            *self = Self {
                year: Some(label),
                ..Self::default()
            };
        }
    }
}

/// A movement as the screen lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovementLine {
    pub date: CivilDate,
    pub label: String,
    /// The section of an entry; empty for transfers and adjustments.
    pub origin: String,
    pub amount: Money,
    pub balance: Money,
}

/// The movements of `period`, described with the year's section and account names.
pub fn movement_lines(
    book: &FiscalYearBook,
    movements: &[Movement],
    period: Period,
) -> Vec<MovementLine> {
    let config = book.config();
    let account_name = |id| config.account(id).map_or("?", |a| a.name.as_str());
    movements
        .iter()
        .filter(|m| period == Period::Year || period == Period::Cycle(m.cycle))
        .map(|m| {
            let (label, origin) = match &m.kind {
                MovementKind::Entry {
                    section,
                    description,
                    ..
                } => (
                    description.clone(),
                    config
                        .section(*section)
                        .map_or_else(String::new, |s| s.name.clone()),
                ),
                MovementKind::TransferIn { from } => (
                    format!("Transferência de {}", account_name(*from)),
                    String::new(),
                ),
                MovementKind::TransferOut { to } => (
                    format!("Transferência para {}", account_name(*to)),
                    String::new(),
                ),
                MovementKind::Adjustment { reason } => {
                    (format!("Ajuste de saldo: {reason}"), String::new())
                }
            };
            MovementLine {
                date: m.date,
                label,
                origin,
                amount: m.amount,
                balance: m.balance,
            }
        })
        .collect()
}

/// What the list says about a card: when its statement closes and falls due, and who pays it.
pub fn card_terms(book: &FiscalYearBook, kind: AccountKind) -> Option<String> {
    let AccountKind::Card {
        closing_day,
        due_day,
        paid_from,
    } = kind
    else {
        return None;
    };
    let payer = book
        .config()
        .account(paid_from)
        .map_or("?", |a| a.name.as_str());
    Some(format!(
        "fatura fecha dia {closing_day} e vence dia {due_day}; paga pela {payer}"
    ))
}

pub fn show(ui: &mut egui::Ui, session: &Session, state: &mut AccountsState, tokens: Tokens) {
    let Some(book) = session.fiscal_year().cloned() else {
        ui.colored_label(
            tokens.text_muted,
            "Nenhum exercício carregado. Configure um em Configurações.",
        );
        return;
    };
    let today = session.today();
    let width = ui.available_width();
    let narrow = layout::is_narrow(ui.ctx(), tokens);
    egui::ScrollArea::both().show(ui, |ui| {
        if narrow {
            ui.set_max_width(width);
        }
        if narrow {
            summary_list(ui, session, &book, tokens);
        } else {
            summary(ui, session, &book, tokens);
        }
        ui.colored_label(
            tokens.text_muted,
            "O saldo conta só o que já foi efetivado. Compras no cartão entram na conta que paga a \
             fatura, quando ela é paga.",
        );
        ui.add_space(12.0);
        statement(ui, session, state, &book, today, tokens);
    });
}

/// Every account: its kind, opening balance and current balance (cards: their statement terms).
fn summary(ui: &mut egui::Ui, session: &Session, book: &FiscalYearBook, tokens: Tokens) {
    egui::Grid::new("accounts")
        .striped(true)
        .min_col_width(120.0)
        .show(ui, |ui| {
            ui.strong("Conta");
            ui.strong("Saldo inicial");
            ui.strong("Saldo atual");
            ui.end_row();
            for account in &book.config().accounts {
                ui.label(&account.name);
                match card_terms(book, account.kind) {
                    Some(terms) => {
                        ui.colored_label(tokens.text_muted, "cartão");
                        ui.colored_label(tokens.text_muted, terms);
                    }
                    None => {
                        money_cell(ui, Some(account.opening_balance), tokens);
                        money_cell(ui, session.balance(account.id, usize::MAX).ok(), tokens);
                    }
                }
                ui.end_row();
            }
        });
}

/// [`summary`] on a phone: one row per account, its current balance at the right.
fn summary_list(ui: &mut egui::Ui, session: &Session, book: &FiscalYearBook, tokens: Tokens) {
    block_frame(ui, tokens, |ui| {
        ui.strong("Saldo atual");
        for account in &book.config().accounts {
            ui.separator();
            let (amount, note) = match card_terms(book, account.kind) {
                Some(terms) => (None, terms),
                None => (
                    session.balance(account.id, usize::MAX).ok(),
                    format!("saldo inicial {}", format::amount(account.opening_balance)),
                ),
            };
            text_row(ui, tokens, (&account.name).into(), amount, &note);
        }
    });
}

/// The movements on a phone: one row each, with the balance after it below.
fn movement_list(ui: &mut egui::Ui, lines: &[MovementLine], tokens: Tokens) {
    block_frame(ui, tokens, |ui| {
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            let mut note = format::date(line.date);
            if !line.origin.is_empty() {
                note.push_str(&format!(" · {}", line.origin));
            }
            note.push_str(&format!("\nsaldo {}", format::amount(line.balance)));
            text_row(ui, tokens, (&line.label).into(), Some(line.amount), &note);
        }
    });
}

/// The movements of the chosen account in the chosen cycle or the whole year.
fn statement(
    ui: &mut egui::Ui,
    session: &Session,
    state: &mut AccountsState,
    book: &FiscalYearBook,
    today: CivilDate,
    tokens: Tokens,
) {
    let Some(account) = state.account.or_else(|| default_account(book)) else {
        return;
    };
    let period = *state
        .period
        .get_or_insert_with(|| Period::Cycle(book.calendar().default_cycle_index(today)));
    let account_name = |id| book.config().account(id).map_or("?", |a| a.name.as_str());
    let period_label = |period: Period| match period {
        Period::Year => format!("Exercício {} inteiro", book.calendar().label()),
        Period::Cycle(index) => book
            .calendar()
            .cycles()
            .get(index)
            .map_or_else(String::new, |cycle| format::cycle(index, *cycle)),
    };
    ui.heading("Movimentos");
    let narrow = layout::is_narrow(ui.ctx(), tokens);
    layout::pickers(ui, narrow, |ui| {
        egui::ComboBox::from_id_salt("movements_account")
            .selected_text(account_name(account))
            .show_ui(ui, |ui| {
                for choice in &book.config().accounts {
                    if matches!(choice.kind, AccountKind::Card { .. }) {
                        continue;
                    }
                    ui.selectable_value(&mut state.account, Some(choice.id), &choice.name);
                }
            });
        egui::ComboBox::from_id_salt("movements_period")
            .selected_text(period_label(period))
            .show_ui(ui, |ui| {
                let choices = std::iter::once(Period::Year)
                    .chain((0..book.calendar().cycles().len()).map(Period::Cycle));
                for choice in choices {
                    ui.selectable_value(&mut state.period, Some(choice), period_label(choice));
                }
            });
    });
    let account = *state.account.get_or_insert(account);
    let period = state.period.unwrap_or(period);
    let movements = match session.movements(account) {
        Ok(movements) => movements,
        Err(err) => {
            ui.colored_label(tokens.status_offline, session.explain(&err));
            return;
        }
    };
    let lines = movement_lines(book, &movements, period);
    if lines.is_empty() {
        ui.colored_label(tokens.text_muted, "Nenhum movimento neste período.");
        return;
    }
    if narrow {
        movement_list(ui, &lines, tokens);
        return;
    }
    egui::Grid::new("movements")
        .striped(true)
        .min_col_width(90.0)
        .show(ui, |ui| {
            ui.strong("Data");
            ui.strong("Descrição");
            ui.strong("Seção");
            ui.strong("Valor");
            ui.strong("Saldo");
            ui.end_row();
            for line in &lines {
                ui.label(format::date(line.date));
                ui.label(&line.label);
                ui.colored_label(tokens.text_muted, &line.origin);
                money_cell(ui, Some(line.amount), tokens);
                money_cell(ui, Some(line.balance), tokens);
                ui.end_row();
            }
        });
}
