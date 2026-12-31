//! Ciclo: the spreadsheet view of one cycle for one checking account (`docs/sheets/gemini.md`
//! §3.2, `docs/architecture.md` › Cycle view). Saldo transferido, the Principal items with
//! "Executado", transfers, the sub-sheets' totals and budget reserves, the cycle's balance, the
//! sub-sheets with their spendings, and closing the cycle against the bank balance. Every change
//! goes through `Session::dispatch`; the numbers come from the engine.

use std::collections::{BTreeMap, BTreeSet};

use oeconomicae_engine::{BudgetStatus, EngineError, Session, Value, json};
use oeconomicae_model::{
    AccountId, Entry, EntryId, FiscalYearBook, Flow, SectionDisplay, Settlement, YearState,
};
use oeconomicae_money::Money;
use oeconomicae_time::{CivilDate, Cycle};

use crate::cycle_list;
use crate::format;
use crate::health::FileSaver;
use crate::layout;
use crate::print;
use crate::theme::Tokens;
use crate::waiting;

/// What a row of the cycle table is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKind {
    Carried,
    /// A Principal item; `executable` when it has an "Executado" box.
    Entry {
        id: String,
        executable: bool,
        executed: bool,
    },
    Transfer {
        id: String,
    },
    /// A sub-sheet's total spent.
    Subsheet,
    /// What a budget still reserves (`max(0, budget − spent)`).
    Reserve,
    Adjustments,
    /// The sums of the rows above, the carried balance included.
    Total,
    Balance,
}

/// One row of the cycle table: the planned and actual inflow and outflow (empty cells are
/// `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub label: String,
    pub planned_in: Option<Money>,
    pub planned_out: Option<Money>,
    pub actual_in: Option<Money>,
    pub actual_out: Option<Money>,
}

impl Row {
    fn new(kind: RowKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            label: label.into(),
            planned_in: None,
            planned_out: None,
            actual_in: None,
            actual_out: None,
        }
    }
}

/// Shows who created and last changed entry `id` while `response` is hovered.
pub(crate) fn hover_authorship(response: egui::Response, session: &Session, id: EntryId) {
    response.on_hover_ui(|ui| match session.entry_authorship(id) {
        Some(authorship) => {
            ui.label(format::authorship(&authorship));
        }
        None => {
            ui.label("Autoria não registrada");
        }
    });
}

/// The checking account the Principal block moves, else the first checking account.
pub fn default_account(book: &FiscalYearBook) -> Option<AccountId> {
    let config = book.config();
    config
        .sections
        .iter()
        .filter(|s| s.display == SectionDisplay::PrincipalRows)
        .find_map(|s| config.settles_into(s.id).ok())
        .or_else(|| config.accounts.iter().find(|a| !a.is_card()).map(|a| a.id))
}

/// The date an item of the cycle being viewed is given unless the user types another (and the
/// date "Executado" records): today, kept inside the cycle. Only informative: an item counts in
/// its cycle whatever its date.
pub fn execute_date(cycle: Cycle, today: CivilDate) -> CivilDate {
    today.clamp(cycle.start(), cycle.end())
}

/// The rows of cycle `cycle` for `account`, in the spreadsheet's order; a section's entries
/// in alphabetical order.
pub fn rows(session: &Session, account: AccountId, cycle: usize) -> Result<Vec<Row>, EngineError> {
    let book = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    let config = book.config();
    let totals = session.cycle_totals(account, cycle)?;
    let name_of = |id: AccountId| {
        config
            .account(id)
            .map_or_else(|| "?".to_string(), |a| a.name.clone())
    };
    let mut rows = Vec::new();

    let mut carried = Row::new(RowKind::Carried, "Saldo transferido do ciclo anterior");
    carried.planned_in = Some(totals.carried_planned);
    carried.actual_in = Some(totals.carried_actual);
    rows.push(carried);

    let mut sections: Vec<_> = config
        .sections
        .iter()
        .filter(|s| s.display == SectionDisplay::PrincipalRows)
        .filter(|s| config.settles_into(s.id).is_ok_and(|a| a == account))
        .collect();
    sections.sort_by_key(|s| s.order);
    for section in sections {
        let mut entries = session.entries_in(section.id, cycle);
        entries.sort_by_cached_key(|e| (sort_key(&e.description), e.date, e.id));
        for entry in entries {
            rows.push(entry_row(
                &entry,
                section.settlement == Settlement::OnExecute,
            ));
        }
    }

    if let Some(data) = session.year_data() {
        for transfer in data.transfers.iter().filter(|t| t.cycle() == cycle) {
            let kind = RowKind::Transfer {
                id: transfer.id().to_string(),
            };
            if transfer.to() == account {
                let mut row = Row::new(
                    kind.clone(),
                    format!("Transferência de {}", name_of(transfer.from())),
                );
                row.planned_in = Some(transfer.amount());
                row.actual_in = Some(transfer.amount());
                rows.push(row);
            }
            if transfer.from() == account {
                let mut row = Row::new(
                    kind,
                    format!("Transferência para {}", name_of(transfer.to())),
                );
                row.planned_out = Some(transfer.amount());
                row.actual_out = Some(transfer.amount());
                rows.push(row);
            }
        }
    }

    let section_name = |id| config.section(id).map_or("?", |s| s.name.as_str());
    for subsheet in &totals.subsheets {
        let mut row = Row::new(
            RowKind::Subsheet,
            format!("Total gasto — {}", section_name(subsheet.section)),
        );
        row.planned_out = Some(subsheet.planned);
        row.actual_out = Some(subsheet.actual);
        rows.push(row);
    }
    for reserve in &totals.reserves {
        let mut row = Row::new(
            RowKind::Reserve,
            format!(
                "Saldo restante do orçamento — {}",
                section_name(reserve.section)
            ),
        );
        row.planned_out = Some(reserve.amount);
        rows.push(row);
    }
    if !totals.adjustments.is_zero() {
        let mut row = Row::new(RowKind::Adjustments, "Ajustes de fechamento");
        if totals.adjustments.minor() > 0 {
            row.actual_in = Some(totals.adjustments);
        } else {
            row.actual_out = totals.adjustments.checked_neg().ok();
        }
        rows.push(row);
    }

    let mut total = Row::new(RowKind::Total, "Total");
    total.planned_in = Some(totals.total_planned.inflow);
    total.planned_out = Some(totals.total_planned.outflow);
    total.actual_in = Some(totals.total_actual.inflow);
    total.actual_out = Some(totals.total_actual.outflow);
    rows.push(total);

    let mut balance = Row::new(RowKind::Balance, "Saldo do ciclo");
    balance.planned_in = Some(totals.closing_planned);
    balance.actual_in = Some(totals.closing_actual);
    rows.push(balance);
    Ok(rows)
}

/// `text` for alphabetical order: lower case, without accents (`Água` sorts with `agua`).
pub(crate) fn sort_key(text: &str) -> String {
    text.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

fn entry_row(entry: &Entry, executable: bool) -> Row {
    let settled = entry.settled();
    let mut row = Row::new(
        RowKind::Entry {
            id: entry.id.to_string(),
            executable,
            executed: settled.is_some(),
        },
        entry.description.clone(),
    );
    // Once settled the planned column shows the settled amount, as the totals do.
    let planned = settled.map_or(entry.planned, |s| s.amount);
    let actual = settled.map(|s| s.amount);
    match entry.flow {
        Flow::In => {
            row.planned_in = Some(planned);
            row.actual_in = actual;
        }
        Flow::Out => {
            row.planned_out = Some(planned);
            row.actual_out = actual;
        }
    }
    row
}

/// An item being added (`id` is `None`) or changed: in Principal or in a sub-sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryDraft {
    pub id: Option<String>,
    /// Its section (id).
    pub section: Option<String>,
    /// The cycle it belongs to (index).
    pub cycle: usize,
    /// Informative: any day.
    pub date: String,
    pub description: String,
    pub flow: Flow,
    pub planned: String,
}

impl EntryDraft {
    /// A new item in `section` and cycle `cycle`, dated `date`.
    pub fn new_in(section: Option<String>, cycle: usize, date: CivilDate, flow: Flow) -> Self {
        Self {
            id: None,
            section,
            cycle,
            date: format::date(date),
            description: String::new(),
            flow,
            planned: String::new(),
        }
    }

    pub fn from_entry(entry: &Entry) -> Self {
        Self {
            id: Some(entry.id.to_string()),
            section: Some(entry.section.to_string()),
            cycle: entry.cycle,
            date: format::date(entry.date),
            description: entry.description.clone(),
            flow: entry.flow,
            planned: format::amount(entry.planned),
        }
    }

    /// The command (`entry.add` or `entry.update`) and its params.
    pub fn command(&self) -> Result<(&'static str, Value), String> {
        let mut params = json!({
            "cycle": self.cycle,
            "date": format::parse_date(&self.date)?,
            "description": self.description,
            "flow": match self.flow {
                Flow::In => "in",
                Flow::Out => "out",
            },
            "planned": format::parse_amount(&self.planned)?,
        });
        match &self.id {
            Some(id) => {
                params["id"] = json!(id);
                Ok(("entry.update", params))
            }
            None => {
                params["section"] = json!(self.section.as_deref().ok_or("escolha a seção")?);
                Ok(("entry.add", params))
            }
        }
    }
}

/// A transfer being added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TransferDraft {
    /// The cycle it belongs to (index).
    pub cycle: usize,
    pub from: Option<String>,
    pub to: Option<String>,
    pub date: String,
    pub amount: String,
}

impl TransferDraft {
    /// Params of `transfer.add`.
    pub fn params(&self) -> Result<Value, String> {
        Ok(json!({
            "cycle": self.cycle,
            "date": format::parse_date(&self.date)?,
            "from": self.from.as_deref().ok_or("escolha a conta de origem")?,
            "to": self.to.as_deref().ok_or("escolha a conta de destino")?,
            "amount": format::parse_amount(&self.amount)?,
        }))
    }
}

/// Closing the cycle: the bank's balance and, when it differs, why.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloseDraft {
    pub bank_balance: String,
    pub reason: String,
}

impl CloseDraft {
    /// Params of `cycle.close` for cycle `cycle` and `account`.
    pub fn params(&self, cycle: usize, account: AccountId) -> Result<Value, String> {
        let reason = self.reason.trim();
        Ok(json!({
            "cycle": cycle,
            "account": account.to_string(),
            "bankBalance": format::parse_amount(&self.bank_balance)?,
            "reason": if reason.is_empty() { Value::Null } else { json!(reason) },
        }))
    }
}

/// A field of the Ciclo screen that takes the keyboard focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CycleFocus {
    /// Principal's Descrição.
    Description,
    /// The date of a sub-sheet's new line (section id).
    SpendingDate(String),
}

/// What the screen does once the change it sent is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AfterSave {
    /// Principal's form stays open with this next item, the cursor in its Descrição.
    NextEntry(EntryDraft),
    /// The cursor goes back to this sub-sheet's date (section id).
    Spending(String),
}

/// The Ciclo screen's choices, forms and last error.
#[derive(Debug, Clone, Default)]
pub struct CycleState {
    /// The fiscal year the choices belong to (its label).
    pub year: Option<i32>,
    /// The cycle shown; `None` until a year is loaded (then the one holding today).
    pub cycle: Option<usize>,
    pub account: Option<AccountId>,
    /// The Principal item being added or changed.
    pub entry: Option<EntryDraft>,
    /// A spending being added to a sub-sheet, by section id.
    pub spending: BTreeMap<String, EntryDraft>,
    /// A sub-sheet's budget being changed: (section id, amount).
    pub budget: Option<(String, String)>,
    pub transfer: Option<TransferDraft>,
    pub close: Option<CloseDraft>,
    pub error: Option<String>,
    /// The field that takes the focus on the next frame.
    pub focus: Option<CycleFocus>,
    /// What follows when the change being sent is saved.
    pub after_save: Option<AfterSave>,
    /// The row of the phone's list whose details are open (its id or label).
    pub open_row: Option<String>,
    /// The cycles ticked in the dialog of Imprimir, while it is open.
    pub printing: Option<BTreeSet<usize>>,
    /// Where the cycles last printed were saved.
    pub printed: Option<String>,
    /// The Principal item's form scrolls into sight on the next frame it is drawn.
    pub reveal_entry: bool,
}

impl CycleState {
    /// A change was saved: the forms close; the cycle and account stay. A new Principal item
    /// opens the next one with the cursor in its Descrição; a sub-sheet's line puts the cursor
    /// back in its date.
    pub fn on_saved(&mut self) {
        let after = self.after_save.take();
        *self = Self {
            year: self.year,
            cycle: self.cycle,
            account: self.account,
            ..Self::default()
        };
        match after {
            Some(AfterSave::NextEntry(draft)) => {
                self.entry = Some(draft);
                self.focus = Some(CycleFocus::Description);
            }
            Some(AfterSave::Spending(section)) => {
                self.focus = Some(CycleFocus::SpendingDate(section));
            }
            None => {}
        }
    }

    pub fn on_failed(&mut self, reason: String) {
        self.after_save = None;
        self.error = Some(reason);
    }

    /// Whether `field` takes the focus now (it then stops waiting for it). Not in a frame with
    /// a click: the text field would give the focus up at once to the click elsewhere (the
    /// button that opened the form), so it waits for the next frame; nor while the screen is
    /// locked ([`waiting::locked`]), which takes the focus away.
    fn take_focus(&mut self, ui: &egui::Ui, field: &CycleFocus) -> bool {
        if self.focus.as_ref() != Some(field) {
            return false;
        }
        if waiting::locked(ui) || ui.input(|i| i.pointer.any_click()) {
            ui.ctx().request_repaint();
            return false;
        }
        self.focus = None;
        true
    }

    /// Fiscal year `label` was loaded: a different year starts from its own default cycle and
    /// account; the same year (reloaded after a change) keeps them.
    pub fn on_year_loaded(&mut self, label: i32) {
        if self.year != Some(label) {
            *self = Self {
                year: Some(label),
                ..Self::default()
            };
        }
    }
}

pub(crate) fn send(
    session: &mut Session,
    state: &mut CycleState,
    id: &str,
    params: Result<Value, String>,
) {
    let result = params.and_then(|params| {
        session
            .dispatch(id, &params)
            .map_err(|err| session.explain(&err))
    });
    state.error = result.err();
    if state.error.is_some() {
        // Nothing went out: nothing to follow a save.
        state.after_save = None;
    }
}

/// The entry whose id is written `id`.
pub(crate) fn entry_of<'a>(session: &'a Session, id: &str) -> Option<&'a Entry> {
    session
        .year_data()
        .and_then(|d| d.entries.iter().find(|e| e.id.to_string() == *id))
}

/// Opens the form on entry `id`.
pub(crate) fn edit_entry(session: &Session, state: &mut CycleState, id: &str) {
    state.entry = entry_of(session, id).map(EntryDraft::from_entry);
}

/// Marks entry `id` as executed or not ("Executado").
pub(crate) fn set_executed(
    session: &mut Session,
    state: &mut CycleState,
    id: &str,
    executed: bool,
    range: Cycle,
    today: CivilDate,
) {
    if executed {
        let date = execute_date(range, today).to_string();
        send(
            session,
            state,
            "entry.execute",
            Ok(json!({"id": id, "date": date})),
        );
    } else {
        send(session, state, "entry.unexecute", Ok(json!({"id": id})));
    }
}

/// Picks one of the year's open cycles into `cycle` (a record moves only between open cycles).
pub(crate) fn cycle_choice(
    ui: &mut egui::Ui,
    session: &Session,
    book: &FiscalYearBook,
    cycle: &mut usize,
    salt: &str,
) {
    let cycles = book.calendar().cycles();
    let shown = cycles
        .get(*cycle)
        .map_or_else(String::new, |range| format::cycle(*cycle, *range));
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (index, range) in cycles.iter().enumerate() {
                if !session.is_cycle_closed(index) {
                    ui.selectable_value(cycle, index, format::cycle(index, *range));
                }
            }
        });
}

/// An amount right-aligned in a table cell, in the over-budget colour when negative (it also
/// has its minus sign); empty for `None`.
/// A date field masked to `dd/mm/aaaa` as it is typed ([`format::mask_date`]), `width` wide
/// (a grid cell under a short header would squeeze it). With `focus`, it takes the
/// keyboard focus with its text selected, so typing replaces it.
pub(crate) fn date_field(
    ui: &mut egui::Ui,
    text: &mut String,
    width: f32,
    focus: bool,
) -> egui::Response {
    let size = egui::vec2(width, ui.spacing().interact_size.y);
    let layout = egui::Layout::centered_and_justified(ui.layout().main_dir());
    let mut output = ui
        .allocate_ui_with_layout(size, layout, |ui| {
            egui::TextEdit::singleline(text)
                .hint_text("dd/mm/aaaa")
                .show(ui)
        })
        .inner;
    let masked = format::mask_date(text);
    let place = if masked != *text {
        *text = masked;
        let end = egui::text::CCursor::new(text.chars().count());
        Some(egui::text::CCursorRange::one(end))
    } else if focus {
        output.response.response.request_focus();
        Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(text.chars().count()),
        ))
    } else {
        None
    };
    if let Some(range) = place {
        output.state.cursor.set_char_range(Some(range));
        output.state.store(ui.ctx(), output.response.response.id);
    }
    output.response.response
}

pub(crate) fn money_cell(ui: &mut egui::Ui, amount: Option<Money>, tokens: Tokens) {
    ui.with_layout(
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| match amount {
            Some(amount) if amount.minor() < 0 => {
                ui.colored_label(tokens.over_budget, format::amount(amount));
            }
            Some(amount) => {
                ui.label(format::amount(amount));
            }
            None => {
                ui.label("");
            }
        },
    );
}

/// Draws the screen; `files` saves the printed cycles, and without it there is no Imprimir.
pub fn show(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    files: Option<&dyn FileSaver>,
    tokens: Tokens,
) {
    let Some(book) = session.fiscal_year().cloned() else {
        ui.colored_label(
            tokens.text_muted,
            "Nenhum exercício carregado. Configure um em Configurações.",
        );
        return;
    };
    if book.state() == YearState::Configuring {
        ui.colored_label(
            tokens.text_muted,
            "Este exercício ainda está em configuração; inicie-o em Configurações para lançar.",
        );
        return;
    }
    if book.state() == YearState::Reopened {
        ui.colored_label(
            tokens.over_budget,
            "Exercício reaberto para ajustes: os lançamentos voltam quando a operação for \
             retomada em Configurações.",
        );
    }
    let today = session.today();
    let cycle = *state
        .cycle
        .get_or_insert_with(|| book.calendar().default_cycle_index(today));
    let Some(account) = state.account.or_else(|| default_account(&book)) else {
        ui.colored_label(tokens.text_muted, "O exercício não tem conta corrente.");
        return;
    };
    state.account = Some(account);
    let Some(range) = book.calendar().cycles().get(cycle).copied() else {
        state.cycle = None;
        return;
    };
    let closed = session.is_cycle_closed(cycle);
    let editable = !closed && book.state() == YearState::Operating;

    let narrow = layout::is_narrow(ui.ctx(), tokens);

    let width = ui.available_width();
    let top = |ui: &mut egui::Ui| {
        header(ui, session, state, tokens, &book, cycle, range, closed);
        if files.is_some() && ui.button("Imprimir").clicked() {
            state.printed = None;
            state.printing = Some((0..book.calendar().cycles().len()).collect());
        }
    };
    if narrow {
        layout::pickers(ui, narrow, top);
    } else {
        // With a large font they do not fit in one line of a laptop's window.
        ui.horizontal_wrapped(top);
    }
    // Another cycle or account was picked: what follows would still be drawn for the old one,
    // and its forms would keep the old dates. Draw it next frame instead.
    if state.cycle != Some(cycle) || state.account != Some(account) {
        ui.ctx().request_repaint();
        return;
    }
    if let Some(error) = &state.error {
        ui.colored_label(tokens.status_offline, error);
    }
    if let Some(printed) = &state.printed {
        ui.colored_label(tokens.status_online, printed);
    }
    if let Some(files) = files {
        print::dialog(ui, session, state, files, &book, account, tokens);
    }
    ui.add_space(6.0);

    egui::ScrollArea::both().show(ui, |ui| {
        if narrow {
            // The forms' fields leave room for their labels.
            ui.spacing_mut().text_edit_width = layout::NARROW_FIELD_WIDTH;
            ui.set_max_width(width);
        }
        match rows(session, account, cycle) {
            Ok(rows) if narrow => {
                cycle_list::show(ui, session, state, tokens, &rows, range, today, editable);
            }
            Ok(rows) => table(ui, session, state, tokens, &rows, range, today, editable),
            Err(err) => {
                ui.colored_label(tokens.status_offline, session.explain(&err));
            }
        }
        if editable {
            principal_form(ui, session, state, tokens, &book, account, cycle, today);
            transfer_form(ui, session, state, tokens, &book, cycle, range, today);
        }
        ui.add_space(10.0);
        subsheets(
            ui, session, state, tokens, &book, account, cycle, today, editable, narrow,
        );
        ui.add_space(10.0);
        close_form(ui, session, state, tokens, account, cycle, range, closed);
    });
}

#[allow(clippy::too_many_arguments)]
fn header(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    book: &FiscalYearBook,
    cycle: usize,
    range: Cycle,
    closed: bool,
) {
    egui::ComboBox::from_id_salt("cycle_picker")
        .selected_text(format::cycle(cycle, range))
        .show_ui(ui, |ui| {
            for (index, c) in book.calendar().cycles().iter().enumerate() {
                let mut text = format::cycle(index, *c);
                if session.is_cycle_closed(index) {
                    text.push_str(" · fechado");
                }
                if ui.selectable_label(index == cycle, text).clicked() {
                    state.on_saved();
                    state.cycle = Some(index);
                }
            }
        });
    let checking: Vec<_> = book
        .config()
        .accounts
        .iter()
        .filter(|a| !a.is_card())
        .collect();
    if checking.len() > 1 {
        let current = state.account;
        egui::ComboBox::from_id_salt("account_picker")
            .selected_text(
                checking
                    .iter()
                    .find(|a| Some(a.id) == current)
                    .map_or("", |a| a.name.as_str()),
            )
            .show_ui(ui, |ui| {
                for account in &checking {
                    ui.selectable_value(&mut state.account, Some(account.id), &account.name);
                }
            });
    }
    if closed {
        ui.colored_label(
            tokens.status_online,
            "Ciclo fechado (conferido com o banco)",
        );
    } else if ui.button("Gerar lançamentos recorrentes").clicked() {
        send(
            session,
            state,
            "cycle.addRecurring",
            Ok(json!({"cycle": cycle})),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn table(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    rows: &[Row],
    range: Cycle,
    today: CivilDate,
    editable: bool,
) {
    egui::Grid::new("cycle_table")
        .striped(true)
        .min_col_width(90.0)
        .show(ui, |ui| {
            for title in [
                "Executado",
                "Descrição",
                "Entrada prevista",
                "Saída prevista",
                "Entrada realizada",
                "Saída realizada",
                "",
            ] {
                ui.strong(title);
            }
            ui.end_row();
            for row in rows {
                match &row.kind {
                    RowKind::Entry {
                        id,
                        executable: true,
                        executed,
                    } => {
                        let mut checked = *executed;
                        let response =
                            ui.add_enabled(editable, egui::Checkbox::new(&mut checked, ""));
                        if response.changed() {
                            set_executed(session, state, id, checked, range, today);
                        }
                    }
                    _ => {
                        ui.label("");
                    }
                }
                match row.kind {
                    RowKind::Carried | RowKind::Total | RowKind::Balance => {
                        ui.strong(&row.label);
                    }
                    RowKind::Subsheet | RowKind::Reserve | RowKind::Adjustments => {
                        ui.colored_label(tokens.text_muted, &row.label);
                    }
                    RowKind::Entry { ref id, .. } => {
                        let response = ui.label(&row.label);
                        if let Some(entry) = entry_of(session, id).map(|e| e.id) {
                            hover_authorship(response, session, entry);
                        }
                    }
                    _ => {
                        ui.label(&row.label);
                    }
                }
                for amount in [
                    row.planned_in,
                    row.planned_out,
                    row.actual_in,
                    row.actual_out,
                ] {
                    money_cell(ui, amount, tokens);
                }
                match &row.kind {
                    RowKind::Entry { id, .. } if editable => {
                        if ui.small_button("Editar").clicked() {
                            edit_entry(session, state, id);
                        }
                    }
                    RowKind::Transfer { id } if editable => {
                        if ui.small_button("Remover").clicked() {
                            send(session, state, "transfer.remove", Ok(json!({"id": id})));
                        }
                    }
                    _ => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn principal_form(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    book: &FiscalYearBook,
    account: AccountId,
    cycle: usize,
    today: CivilDate,
) {
    let config = book.config();
    let principal: Vec<_> = config
        .sections
        .iter()
        .filter(|s| s.display == SectionDisplay::PrincipalRows)
        .filter(|s| config.settles_into(s.id).is_ok_and(|a| a == account))
        .collect();
    ui.add_space(6.0);
    if state.entry.is_none() && ui.button("Novo item no Principal").clicked() {
        state.entry = Some(EntryDraft::new_in(
            principal.first().map(|s| s.id.to_string()),
            cycle,
            today,
            Flow::Out,
        ));
        state.focus = Some(CycleFocus::Description);
    }
    let Some(mut draft) = state.entry.take() else {
        return;
    };
    let mut keep = true;
    let form = egui::Frame::group(ui.style())
        .fill(tokens.bg_card)
        .show(ui, |ui| {
            let narrow = layout::is_narrow(ui.ctx(), tokens);
            let tight = layout::is_tight(ui, narrow);
            layout::grid(ui, egui::Grid::new("entry_form"), tight, |ui| {
                if draft.id.is_none() && principal.len() > 1 {
                    ui.label("Seção");
                    egui::ComboBox::from_id_salt("entry_section")
                        .selected_text(
                            principal
                                .iter()
                                .find(|s| Some(s.id.to_string()) == draft.section)
                                .map_or("", |s| s.name.as_str()),
                        )
                        .show_ui(ui, |ui| {
                            for section in &principal {
                                ui.selectable_value(
                                    &mut draft.section,
                                    Some(section.id.to_string()),
                                    &section.name,
                                );
                            }
                        });
                    ui.end_row();
                }
                ui.label("Descrição");
                let description = ui.text_edit_singleline(&mut draft.description);
                if state.take_focus(ui, &CycleFocus::Description) {
                    description.request_focus();
                }
                ui.end_row();
                ui.label("Ciclo");
                cycle_choice(ui, session, book, &mut draft.cycle, "entry_cycle");
                ui.end_row();
                ui.label("Data");
                date_field(ui, &mut draft.date, 100.0, false);
                ui.end_row();
                ui.label("Movimento");
                layout::row(ui, narrow, |ui| {
                    ui.radio_value(&mut draft.flow, Flow::In, "entrada");
                    ui.radio_value(&mut draft.flow, Flow::Out, "saída");
                });
                ui.end_row();
                ui.label("Previsto (R$)");
                ui.add(
                    egui::TextEdit::singleline(&mut draft.planned).min_size(egui::vec2(100.0, 0.0)),
                );
                ui.end_row();
            });
            layout::row(ui, narrow, |ui| {
                if ui.button("Salvar item").clicked() {
                    let command = draft.command();
                    match command {
                        Ok((id, params)) => {
                            state.after_save = draft.id.is_none().then(|| {
                                AfterSave::NextEntry(EntryDraft::new_in(
                                    draft.section.clone(),
                                    cycle,
                                    today,
                                    draft.flow,
                                ))
                            });
                            send(session, state, id, Ok(params));
                        }
                        Err(err) => state.error = Some(err),
                    }
                }
                if let Some(id) = draft.id.clone()
                    && ui.button("Remover item").clicked()
                {
                    send(session, state, "entry.remove", Ok(json!({"id": id})));
                }
                if ui.button("Cancelar").clicked() {
                    keep = false;
                }
            });
        });
    if std::mem::take(&mut state.reveal_entry) {
        form.response.scroll_to_me(Some(egui::Align::Center));
    }
    if keep {
        state.entry = Some(draft);
    }
}

#[allow(clippy::too_many_arguments)]
fn transfer_form(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    book: &FiscalYearBook,
    cycle: usize,
    range: Cycle,
    today: CivilDate,
) {
    let accounts: Vec<_> = book
        .config()
        .accounts
        .iter()
        .filter(|a| !a.is_card())
        .collect();
    if accounts.len() < 2 {
        return;
    }
    if state.transfer.is_none() && ui.button("Nova transferência").clicked() {
        state.transfer = Some(TransferDraft {
            cycle,
            date: format::date(execute_date(range, today)),
            ..TransferDraft::default()
        });
    }
    let Some(mut draft) = state.transfer.take() else {
        return;
    };
    let mut keep = true;
    let name = |id: &Option<String>| {
        accounts
            .iter()
            .find(|a| Some(a.id.to_string()) == *id)
            .map_or("(escolha)".to_string(), |a| a.name.clone())
    };
    egui::Frame::group(ui.style())
        .fill(tokens.bg_card)
        .show(ui, |ui| {
            let narrow = layout::is_narrow(ui.ctx(), tokens);
            let tight = layout::is_tight(ui, narrow);
            layout::grid(ui, egui::Grid::new("transfer_form"), tight, |ui| {
                for (label, slot, salt) in [
                    ("De", &mut draft.from, "transfer_from"),
                    ("Para", &mut draft.to, "transfer_to"),
                ] {
                    ui.label(label);
                    let shown = name(slot);
                    egui::ComboBox::from_id_salt(salt)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for account in &accounts {
                                ui.selectable_value(
                                    slot,
                                    Some(account.id.to_string()),
                                    &account.name,
                                );
                            }
                        });
                    ui.end_row();
                }
                ui.label("Data");
                date_field(ui, &mut draft.date, 100.0, false);
                ui.end_row();
                ui.label("Valor (R$)");
                ui.add(
                    egui::TextEdit::singleline(&mut draft.amount).min_size(egui::vec2(100.0, 0.0)),
                );
                ui.end_row();
            });
            layout::row(ui, narrow, |ui| {
                if ui.button("Transferir").clicked() {
                    send(session, state, "transfer.add", draft.params());
                }
                if ui.button("Cancelar").clicked() {
                    keep = false;
                }
            });
        });
    if keep {
        state.transfer = Some(draft);
    }
}

/// Each sub-sheet that settles into the account: its budget, its spendings in the cycle, and a
/// form to add one. A card section also shows the open statement's budget (the next cycle's),
/// which purchases made now count against.
#[allow(clippy::too_many_arguments)]
fn subsheets(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    book: &FiscalYearBook,
    account: AccountId,
    cycle: usize,
    today: CivilDate,
    editable: bool,
    narrow: bool,
) {
    let config = book.config();
    let mut sections: Vec<_> = config
        .sections
        .iter()
        .filter(|s| s.display == SectionDisplay::Subsheet)
        .filter(|s| config.settles_into(s.id).is_ok_and(|a| a == account))
        .collect();
    sections.sort_by_key(|s| s.order);
    for section in sections {
        let id = section.id.to_string();
        let card = section.settlement == Settlement::OnStatementPayment;
        let entries = session.entries_in(section.id, cycle);
        let status = session.budget_status(section.id, cycle).ok().flatten();
        // Too long for one line on a phone.
        let break_with = if narrow { "\n" } else { " · " };
        let title = subsheet_title(&section.name, status, break_with);
        let was_open = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            ui.make_persistent_id(&id),
            false,
        )
        .is_open();
        let title = layout::block_title(ui, narrow, title);
        let shown = egui::CollapsingHeader::new(title)
            .id_salt(&id)
            .default_open(false)
            .show(ui, |ui| {
                if let Some(status) = status
                    && status.remaining.minor() < 0
                {
                    ui.colored_label(tokens.over_budget, "Gasto acima do orçamento.");
                }
                if card {
                    ui.colored_label(
                        tokens.text_muted,
                        "Compras pagas na fatura deste ciclo; as lançadas aqui entram nela.",
                    );
                }
                if narrow {
                    spendings(ui, session, state, tokens, &entries, card, editable);
                } else {
                    egui::Grid::new(format!("entries_{id}"))
                        .striped(true)
                        .show(ui, |ui| {
                            for entry in &entries {
                                ui.label(format::date(entry.date));
                                let response = ui.label(&entry.description);
                                hover_authorship(response, session, entry.id);
                                money_cell(ui, Some(spent(entry)), tokens);
                                let removable = editable && !(card && entry.is_settled());
                                if removable && ui.small_button("Remover").clicked() {
                                    let entry_id = entry.id.to_string();
                                    send(
                                        session,
                                        state,
                                        "entry.remove",
                                        Ok(json!({"id": entry_id})),
                                    );
                                }
                                ui.end_row();
                            }
                        });
                }
                if !editable {
                    return;
                }
                spending_form(ui, session, state, &id, cycle, today, narrow);
                if status.is_some() {
                    budget_form(ui, session, state, &id, cycle, narrow);
                }
            });
        // Clicked open: its new line starts on today's date, with the cursor there.
        if shown.header_response.clicked() && !was_open {
            if let Some(draft) = state.spending.get_mut(&id) {
                draft.date = format::date(today);
            }
            state.focus = Some(CycleFocus::SpendingDate(id));
        }
    }
}

/// A sub-sheet's name and, when it has a budget, how much of it is used; `break_with` goes
/// before the budget and before the spent.
pub(crate) fn subsheet_title(name: &str, status: Option<BudgetStatus>, break_with: &str) -> String {
    let Some(status) = status else {
        return name.to_string();
    };
    format!(
        "{name}{break_with}orçamento R$ {}{break_with}gasto R$ {} · resta R$ {}",
        format::amount(status.budget),
        format::amount(status.spent),
        format::amount(status.remaining)
    )
}

/// What `entry` adds to its sub-sheet's spending: an inflow (a refund) takes from it.
pub(crate) fn spent(entry: &Entry) -> Money {
    match entry.flow {
        Flow::Out => entry.planned,
        Flow::In => entry.planned.checked_neg().unwrap_or(entry.planned),
    }
}

/// A sub-sheet's spendings on a phone: a list, with who entered each and Remover on tap.
fn spendings(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    entries: &[Entry],
    card: bool,
    editable: bool,
) {
    for entry in entries {
        let id = entry.id.to_string();
        ui.push_id(&id, |ui| {
            let label = egui::RichText::new(&entry.description);
            let date = format::date(entry.date);
            let tapped = cycle_list::tap_row(ui, tokens, label, Some(spent(entry)), &date);
            if tapped.clicked() {
                cycle_list::toggle(&mut state.open_row, &id);
            }
            if state.open_row.as_deref() == Some(id.as_str()) {
                cycle_list::authorship(ui, session, entry.id, tokens);
                let removable = editable && !(card && entry.is_settled());
                if removable && ui.button("Remover").clicked() {
                    send(session, state, "entry.remove", Ok(json!({"id": id})));
                }
            }
            ui.separator();
        });
    }
}

fn spending_form(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    section: &str,
    cycle: usize,
    today: CivilDate,
    narrow: bool,
) {
    let mut draft = state
        .spending
        .remove(section)
        .unwrap_or_else(|| EntryDraft::new_in(Some(section.to_string()), cycle, today, Flow::Out));
    let focus = state.take_focus(ui, &CycleFocus::SpendingDate(section.to_string()));
    layout::row(ui, narrow, |ui| {
        date_field(ui, &mut draft.date, 90.0, focus);
        ui.add(
            egui::TextEdit::singleline(&mut draft.description)
                .hint_text("descrição")
                .desired_width(180.0),
        );
        ui.add(
            egui::TextEdit::singleline(&mut draft.planned)
                .hint_text("valor")
                .desired_width(90.0),
        );
        if ui.button("Lançar").clicked() {
            match draft.command() {
                Ok((id, params)) => {
                    state.after_save = Some(AfterSave::Spending(section.to_string()));
                    send(session, state, id, Ok(params));
                }
                Err(err) => state.error = Some(err),
            }
        }
    });
    state.spending.insert(section.to_string(), draft);
}

fn budget_form(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    section: &str,
    cycle: usize,
    narrow: bool,
) {
    match state.budget.take() {
        Some((id, mut amount)) if id == section => {
            let mut keep = true;
            layout::row(ui, narrow, |ui| {
                ui.label("Orçamento deste ciclo (R$)");
                ui.add(egui::TextEdit::singleline(&mut amount).desired_width(90.0));
                if ui.button("Salvar orçamento").clicked() {
                    let params = format::parse_amount(&amount).map(
                        |amount| json!({"section": section, "cycle": cycle, "amount": amount}),
                    );
                    send(session, state, "budget.set", params);
                }
                if ui.button("Cancelar").clicked() {
                    keep = false;
                }
            });
            if keep {
                state.budget = Some((id, amount));
            }
        }
        other => {
            state.budget = other;
            if ui.small_button("Ajustar orçamento deste ciclo").clicked() {
                state.budget = Some((section.to_string(), String::new()));
            }
        }
    }
}

/// What closing a cycle waits for while `cards` have purchases of it to pay.
pub fn unpaid_cards_note(cards: &[&str]) -> String {
    format!(
        "Para fechar este ciclo, pague antes a fatura em Cartão ({}).",
        cards.join(", ")
    )
}

#[allow(clippy::too_many_arguments)]
fn close_form(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    account: AccountId,
    cycle: usize,
    range: Cycle,
    closed: bool,
) {
    // Closing a cycle is the owner's; members do not see the form.
    if closed || !session.is_owner() {
        return;
    }
    if (0..cycle).any(|earlier| !session.is_cycle_closed(earlier)) {
        ui.colored_label(
            tokens.text_muted,
            "Para fechar este ciclo, feche antes os anteriores.",
        );
        return;
    }
    let cards = session.cards_to_pay(cycle);
    if !cards.is_empty() {
        ui.colored_label(tokens.text_muted, unpaid_cards_note(&cards));
        return;
    }
    let computed = session.balance(account, cycle);
    if state.close.is_none() && ui.button("Fechar ciclo").clicked() {
        state.close = Some(CloseDraft::default());
    }
    let Some(mut draft) = state.close.take() else {
        return;
    };
    let mut keep = true;
    egui::Frame::group(ui.style())
        .fill(tokens.bg_card)
        .show(ui, |ui| {
            let narrow = layout::is_narrow(ui.ctx(), tokens);
            ui.label(format!(
                "Fechar o ciclo em {}: o saldo calculado da conta deve bater com o do banco.",
                format::date(range.end())
            ));
            if let Ok(computed) = computed {
                ui.label(format!("Saldo calculado: R$ {}", format::amount(computed)));
            }
            layout::row(ui, narrow, |ui| {
                ui.label("Saldo do banco (R$)");
                ui.add(egui::TextEdit::singleline(&mut draft.bank_balance).desired_width(110.0));
            });
            let difference = format::parse_amount(&draft.bank_balance)
                .ok()
                .and_then(|text| {
                    Money::from_decimal_str(&text, oeconomicae_money::CurrencyCode::BRL).ok()
                })
                .and_then(|bank| session.closing_difference(account, cycle, bank).ok());
            if let Some(difference) = difference
                && !difference.is_zero()
            {
                ui.colored_label(
                    tokens.over_budget,
                    format!(
                        "Diferença de R$ {}: será registrada como ajuste.",
                        format::amount(difference)
                    ),
                );
                layout::row(ui, narrow, |ui| {
                    ui.label("Motivo");
                    ui.text_edit_singleline(&mut draft.reason);
                });
            }
            layout::row(ui, narrow, |ui| {
                if ui.button("Fechar ciclo").clicked() {
                    send(session, state, "cycle.close", draft.params(cycle, account));
                }
                if ui.button("Cancelar").clicked() {
                    keep = false;
                }
            });
        });
    if keep {
        state.close = Some(draft);
    }
}

#[cfg(test)]
mod tests {
    use super::sort_key;

    #[test]
    fn names_sort_alphabetically_ignoring_case_and_accents() {
        let mut names = ["Salário", "luz", "Água", "Escola", "aluguel", "Ônibus"];
        names.sort_by_cached_key(|n| sort_key(n));
        assert_eq!(
            names,
            ["Água", "aluguel", "Escola", "luz", "Ônibus", "Salário"]
        );
    }
}
