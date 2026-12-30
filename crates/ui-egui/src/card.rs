//! Cartão: one card's statement paid in a cycle (`docs/sheets/gemini.md` §3.2.3, §3.3). The
//! purchases and parcels it pays, checked one by one against the bank's statement ("conferido",
//! correcting the planned amount), moved to the next statement when they were not billed yet or
//! deleted after a confirmation, and the statement paid, which settles everything on it at once.
//! The items can be ordered and searched by date, description and amount. Purchases, on the chosen
//! statement or in installments from it on, are entered here. Every change goes through
//! `Session::dispatch`.

use std::cmp::Ordering;

use oeconomicae_engine::{
    CardStatement, EngineError, Session, Value, json, statement_amount, statement_total,
};
use oeconomicae_model::{
    AccountId, Direction, Entry, EntryId, FiscalYearBook, Flow, Section, Settlement, Statement,
    YearState,
};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::CivilDate;

use crate::cycle::{EntryDraft, date_field, execute_date, hover_authorship, sort_key};
use crate::cycle_list;
use crate::format;
use crate::layout;
use crate::theme::Tokens;

/// Longest search text accepted.
const MAX_SEARCH_CHARS: usize = 60;

/// A card's statement for one cycle and what it pays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementView {
    /// The card's statement paid in the cycle, once opened.
    pub statement: Option<Statement>,
    /// The card's purchases and parcels of the cycle, by date: on the statement, or waiting for
    /// it to be opened.
    pub items: Vec<Entry>,
    /// Purchases minus refunds (settled amounts once paid, planned before).
    pub total: Money,
    /// The same, for the items already checked.
    pub checked: Money,
    pub checked_count: usize,
    /// The usual closing and due dates, to open the statement.
    pub default_dates: Option<(CivilDate, CivilDate)>,
}

impl StatementView {
    /// The statement's items not on it yet (they will be collected when it is opened).
    pub fn waiting(&self) -> usize {
        self.items.iter().filter(|e| e.statement.is_none()).count()
    }
}

/// The first card of the year.
pub fn default_card(session: &Session) -> Option<AccountId> {
    session
        .fiscal_year()?
        .config()
        .accounts
        .iter()
        .find(|a| a.is_card())
        .map(|a| a.id)
}

/// `card`'s statement paid in cycle `cycle`.
pub fn statement_view(
    session: &Session,
    card: AccountId,
    cycle: usize,
) -> Result<StatementView, EngineError> {
    let CardStatement {
        statement,
        items,
        total,
        checked,
        checked_count,
    } = session.card_statement(card, cycle)?;
    Ok(StatementView {
        statement,
        items,
        total,
        checked,
        checked_count,
        default_dates: session.default_statement(card, cycle),
    })
}

/// The column the items are ordered by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SortColumn {
    #[default]
    Date,
    Description,
    Amount,
}

/// The order of the items: by date, the oldest first, until a column title is clicked.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemOrder {
    pub column: SortColumn,
    pub descending: bool,
}

impl ItemOrder {
    /// The title of `column` was clicked: the current column is reversed, another one starts
    /// ascending.
    pub fn click(&mut self, column: SortColumn) {
        *self = Self {
            column,
            descending: self.column == column && !self.descending,
        };
    }

    /// Equal items stay by date in both directions.
    fn compare(self, a: &Entry, b: &Entry) -> Ordering {
        let ordering = match self.column {
            SortColumn::Date => a.date.cmp(&b.date),
            SortColumn::Description => sort_key(&a.description).cmp(&sort_key(&b.description)),
            SortColumn::Amount => statement_amount(a).ok().cmp(&statement_amount(b).ok()),
        };
        let ordering = if self.descending {
            ordering.reverse()
        } else {
            ordering
        };
        ordering.then_with(|| (a.date, a.id).cmp(&(b.date, b.id)))
    }
}

/// The items whose date, description or amount matches `search` (all when it is blank), in
/// `order`.
pub fn listed_items<'a>(items: &'a [Entry], search: &str, order: ItemOrder) -> Vec<&'a Entry> {
    let search = sort_key(search);
    let mut listed: Vec<&Entry> = items.iter().filter(|e| matches(e, &search)).collect();
    listed.sort_by(|a, b| order.compare(a, b));
    listed
}

/// Whether `entry` has `search` (a `sort_key`) in its description, in its amount (`1.234,56`,
/// `1234,56` or `1234.56`, with or without `R$`) or in its date, from the day, the month or the
/// year on (`05/01/2027`, `5/1`, `01/2027`, `2027`).
fn matches(entry: &Entry, search: &str) -> bool {
    if search.is_empty() || sort_key(&entry.description).contains(search) {
        return true;
    }
    let number = search.strip_prefix("r$").unwrap_or(search).trim_start();
    if !number.is_empty()
        && let Ok(amount) = statement_amount(entry)
    {
        let shown = format::amount(amount);
        if shown.contains(number)
            || shown.replace('.', "").contains(number)
            || amount.to_decimal_string().contains(number)
        {
            return true;
        }
    }
    let padded = format::date(entry.date);
    let short: Vec<&str> = padded
        .split('/')
        .map(|field| field.trim_start_matches('0'))
        .collect();
    [padded.as_str(), short.join("/").as_str()]
        .iter()
        .any(|date| {
            date.starts_with(search)
                || date
                    .match_indices('/')
                    .filter_map(|(slash, _)| date.get(slash.saturating_add(1)..))
                    .any(|rest| rest.starts_with(search))
        })
}

/// "n/m" for a parcel, empty otherwise.
pub fn parcel_label(entry: &Entry) -> String {
    entry
        .installment
        .map(|(_, i)| format!("{}/{}", i.number(), i.count()))
        .unwrap_or_default()
}

/// Params of `entry.update` that correct a purchase's amount after checking it against the
/// statement; cycle, date, description and flow stay.
pub fn correction_params(entry: &Entry, amount: &str) -> Result<Value, String> {
    Ok(json!({
        "id": entry.id.to_string(),
        "cycle": entry.cycle,
        "date": entry.date.to_string(),
        "description": entry.description,
        "flow": match entry.flow {
            Flow::In => "in",
            Flow::Out => "out",
        },
        "planned": format::parse_amount(amount)?,
    }))
}

/// Opening a statement: its closing and due dates as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenDraft {
    pub closing: String,
    pub due: String,
}

impl OpenDraft {
    pub fn from_dates(dates: Option<(CivilDate, CivilDate)>) -> Self {
        dates.map_or_else(Self::default, |(closing, due)| Self {
            closing: format::date(closing),
            due: format::date(due),
        })
    }

    /// Params of `statement.create` for `card`'s statement paid in cycle `cycle`.
    pub fn params(&self, card: AccountId, cycle: usize) -> Result<Value, String> {
        Ok(json!({
            "card": card.to_string(),
            "cycle": cycle,
            "closing": format::parse_date(&self.closing)?,
            "due": format::parse_date(&self.due)?,
        }))
    }
}

/// An installment purchase as typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallmentDraft {
    /// Its section (id).
    pub section: Option<String>,
    /// The cycle of the first parcel (index).
    pub cycle: usize,
    pub date: String,
    pub description: String,
    pub total: String,
    pub count: String,
}

impl InstallmentDraft {
    pub fn new(section: Option<String>, cycle: usize, date: CivilDate) -> Self {
        Self {
            section,
            cycle,
            date: format::date(date),
            description: String::new(),
            total: String::new(),
            count: "2".to_string(),
        }
    }

    /// Params of `installment.add`.
    pub fn params(&self) -> Result<Value, String> {
        let count: u16 = self
            .count
            .trim()
            .parse()
            .map_err(|_| "o número de parcelas é um inteiro, de 2 a 120".to_string())?;
        Ok(json!({
            "section": self.section.as_deref().ok_or("escolha a seção")?,
            "cycle": self.cycle,
            "date": format::parse_date(&self.date)?,
            "description": self.description,
            "total": format::parse_amount(&self.total)?,
            "count": count,
        }))
    }
}

/// The Cartão screen's choices, forms and last error.
#[derive(Debug, Clone, Default)]
pub struct CardState {
    /// The fiscal year the choices belong to (its label).
    pub year: Option<i32>,
    pub card: Option<AccountId>,
    pub cycle: Option<usize>,
    pub open: Option<OpenDraft>,
    /// The payment date being typed.
    pub pay_date: Option<String>,
    /// An item's amount being corrected: (entry id, amount).
    pub correcting: Option<(String, String)>,
    /// The item whose deletion waits for a confirmation.
    pub deleting: Option<EntryId>,
    /// A purchase being typed for the chosen statement.
    pub purchase: Option<EntryDraft>,
    pub installment: Option<InstallmentDraft>,
    /// The text the listed items must match.
    pub search: String,
    pub order: ItemOrder,
    /// The item of the phone's list whose details are open (its id).
    pub open_row: Option<String>,
    pub error: Option<String>,
}

impl CardState {
    /// A change was saved: the forms close; the card, the cycle, the search and the order stay.
    pub fn on_saved(&mut self) {
        *self = Self {
            year: self.year,
            card: self.card,
            cycle: self.cycle,
            search: std::mem::take(&mut self.search),
            order: self.order,
            ..Self::default()
        };
    }

    pub fn on_failed(&mut self, reason: String) {
        self.error = Some(reason);
    }

    /// Fiscal year `label` was loaded: another year starts from its defaults.
    pub fn on_year_loaded(&mut self, label: i32) {
        if self.year != Some(label) {
            *self = Self {
                year: Some(label),
                ..Self::default()
            };
        }
    }
}

fn send(session: &mut Session, state: &mut CardState, id: &str, params: Result<Value, String>) {
    let result = params.and_then(|params| {
        session
            .dispatch(id, &params)
            .map_err(|err| session.explain(&err))
    });
    state.error = result.err();
}

pub fn show(ui: &mut egui::Ui, session: &mut Session, state: &mut CardState, tokens: Tokens) {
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
            "Este exercício ainda está em configuração; inicie-o em Configurações.",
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
    let Some(card) = state.card.or_else(|| default_card(session)) else {
        ui.colored_label(tokens.text_muted, "O exercício não tem cartão.");
        return;
    };
    state.card = Some(card);
    let today = session.today();
    let cycle = *state
        .cycle
        .get_or_insert_with(|| book.calendar().default_cycle_index(today));
    let Some(range) = book.calendar().cycles().get(cycle).copied() else {
        state.cycle = None;
        return;
    };
    let editable = book.state() == YearState::Operating;
    let config = book.config();

    let narrow = layout::is_narrow(ui.ctx(), tokens);
    let width = ui.available_width();
    layout::pickers(ui, narrow, |ui| {
        let cards: Vec<_> = config.accounts.iter().filter(|a| a.is_card()).collect();
        if cards.len() > 1 {
            egui::ComboBox::from_id_salt("card_picker")
                .selected_text(
                    cards
                        .iter()
                        .find(|a| a.id == card)
                        .map_or("", |a| a.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    for account in &cards {
                        if ui
                            .selectable_label(account.id == card, &account.name)
                            .clicked()
                        {
                            state.on_saved();
                            state.card = Some(account.id);
                        }
                    }
                });
        }
        egui::ComboBox::from_id_salt("card_cycle_picker")
            .selected_text(format!(
                "Fatura paga no ciclo {} · {}",
                cycle.saturating_add(1),
                range.to_br_string()
            ))
            .show_ui(ui, |ui| {
                for (index, c) in book.calendar().cycles().iter().enumerate() {
                    let text = format::cycle(index, *c);
                    if ui.selectable_label(index == cycle, text).clicked() {
                        state.on_saved();
                        state.cycle = Some(index);
                    }
                }
            });
    });
    // Another cycle or account was picked: what follows would still be drawn for the old one,
    // and its forms would keep the old dates. Draw it next frame instead.
    if state.cycle != Some(cycle) || state.card != Some(card) {
        ui.ctx().request_repaint();
        return;
    }
    if let Some(error) = &state.error {
        ui.colored_label(tokens.status_offline, error);
    }
    ui.add_space(6.0);

    let view = match statement_view(session, card, cycle) {
        Ok(view) => view,
        Err(err) => {
            ui.colored_label(tokens.status_offline, session.explain(&err));
            return;
        }
    };
    egui::ScrollArea::both().show(ui, |ui| {
        if narrow {
            ui.spacing_mut().text_edit_width = layout::NARROW_FIELD_WIDTH;
            ui.set_max_width(width);
        }
        statement_header(
            ui, session, state, tokens, &view, card, cycle, editable, narrow,
        );
        ui.add_space(6.0);
        items(ui, session, state, tokens, &view, editable, narrow);
        ui.add_space(6.0);
        pay(ui, session, state, tokens, &view, editable, narrow);
        if editable {
            ui.add_space(10.0);
            let paid = view.statement.is_some_and(|s| s.paid().is_some());
            new_purchase_buttons(ui, state, &book, card, cycle, range, today, paid, narrow);
            purchase_form(ui, session, state, tokens, &book, card);
            installment_form(ui, session, state, tokens, &book, card);
        }
    });
    confirm_delete(ui, session, state, tokens, &view, editable);
}

/// The dialog that asks before deleting an item. Cancelar, Esc and a click outside keep it.
fn confirm_delete(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    view: &StatementView,
    editable: bool,
) {
    let Some(id) = state.deleting else {
        return;
    };
    // The item may have been paid, moved or deleted since the dialog opened.
    let Some(entry) = view
        .items
        .iter()
        .find(|e| e.id == id && editable && !e.is_settled())
    else {
        state.deleting = None;
        return;
    };
    let modal = egui::Modal::new(egui::Id::new("confirm_delete_entry")).show(ui.ctx(), |ui| {
        // Inside a phone's screen, the dialog's margins included.
        ui.set_max_width((ui.ctx().content_rect().width() - 40.0).min(360.0));
        ui.heading("Excluir lançamento?");
        ui.add_space(6.0);
        let sign = if entry.flow == Flow::In { "-" } else { "" };
        ui.label(format!(
            "{} · {} · R$ {sign}{}",
            entry.description,
            format::date(entry.date),
            format::amount(entry.planned)
        ));
        if entry.installment.is_some() {
            ui.label(format!(
                "Só a parcela {} será excluída; as outras continuam.",
                parcel_label(entry)
            ));
        }
        ui.colored_label(tokens.over_budget, "Esta ação não pode ser desfeita.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let cancel = ui.button("Cancelar").clicked();
            let confirm = ui.button("Excluir lançamento").clicked();
            (cancel, confirm)
        })
        .inner
    });
    let (cancel, confirm) = modal.inner;
    if confirm {
        state.deleting = None;
        send(
            session,
            state,
            "entry.remove",
            Ok(json!({"id": id.to_string()})),
        );
    } else if cancel || modal.should_close() {
        state.deleting = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn statement_header(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    view: &StatementView,
    card: AccountId,
    cycle: usize,
    editable: bool,
    narrow: bool,
) {
    match view.statement {
        Some(statement) => {
            ui.strong(format!(
                "Fatura: fechamento {} · vencimento {}",
                format::date(statement.closing()),
                format::date(statement.due())
            ));
            match statement.paid() {
                Some(paid) => {
                    ui.colored_label(
                        tokens.status_online,
                        format!(
                            "Paga em {}: R$ {}",
                            format::date(paid.date),
                            format::amount(paid.amount)
                        ),
                    );
                }
                None => {
                    ui.label("Aberta: confira os itens com a fatura do banco antes de pagar.");
                }
            }
        }
        None => {
            ui.label("Este cartão ainda não tem fatura paga neste ciclo.");
            if !editable {
                return;
            }
            let mut draft = state
                .open
                .take()
                .unwrap_or_else(|| OpenDraft::from_dates(view.default_dates));
            layout::row(ui, narrow, |ui| {
                ui.label("Fechamento");
                date_field(ui, &mut draft.closing, 90.0, false);
                if narrow {
                    ui.end_row();
                }
                ui.label("Vencimento");
                date_field(ui, &mut draft.due, 90.0, false);
                if narrow {
                    ui.end_row();
                }
                let label = match view.waiting() {
                    0 => "Abrir fatura".to_string(),
                    1 => "Abrir fatura (com 1 item)".to_string(),
                    n => format!("Abrir fatura (com {n} itens)"),
                };
                if ui.button(label).clicked() {
                    send(
                        session,
                        state,
                        "statement.create",
                        draft.params(card, cycle),
                    );
                }
            });
            state.open = Some(draft);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn items(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    view: &StatementView,
    editable: bool,
    narrow: bool,
) {
    if view.items.is_empty() {
        ui.colored_label(tokens.text_muted, "Nenhuma compra nesta fatura.");
        return;
    }
    search_field(ui, &mut state.search, narrow);
    let listed = listed_items(&view.items, &state.search, state.order);
    if !state.search.trim().is_empty() {
        let zero = Money::zero(CurrencyCode::BRL);
        let sum = statement_total(zero, listed.iter().copied())
            .map_or_else(|_| "?".to_string(), format::amount);
        let text = if listed.is_empty() {
            "Nenhum item encontrado na busca.".to_string()
        } else {
            format!(
                "Busca: {} de {} itens · R$ {}",
                listed.len(),
                view.items.len(),
                sum
            )
        };
        ui.colored_label(tokens.text_muted, text);
    }
    if !listed.is_empty() && narrow {
        item_list(ui, session, state, tokens, &listed, editable);
    } else if !listed.is_empty() {
        item_rows(ui, session, state, &listed, editable);
    }
    ui.label(format!(
        "Total R$ {} · conferido R$ {} ({} de {} itens)",
        format::amount(view.total),
        format::amount(view.checked),
        view.checked_count,
        view.items.len()
    ));
}

fn search_field(ui: &mut egui::Ui, search: &mut String, narrow: bool) {
    layout::row(ui, narrow, |ui| {
        let label = ui.label("Buscar");
        ui.add(
            egui::TextEdit::singleline(search)
                .hint_text("Data, descrição ou valor")
                .desired_width(if narrow {
                    layout::NARROW_FIELD_WIDTH
                } else {
                    260.0
                })
                .char_limit(MAX_SEARCH_CHARS),
        )
        .labelled_by(label.id);
        if !search.is_empty() && ui.button("Limpar busca").clicked() {
            search.clear();
        }
    });
}

/// A column title that orders the items when clicked, with an arrow on the current one;
/// with a `frame` where it is not a column's title.
fn sort_title(
    ui: &mut egui::Ui,
    order: &mut ItemOrder,
    column: SortColumn,
    title: &str,
    frame: bool,
) {
    let text = match (order.column == column, order.descending) {
        (false, _) => title.to_string(),
        (true, false) => format!("{title} ⏶"),
        (true, true) => format!("{title} ⏷"),
    };
    let button = egui::Button::new(egui::RichText::new(text).strong()).frame(frame);
    if ui
        .add(button)
        .on_hover_text(format!("Ordenar por {}", title.to_lowercase()))
        .clicked()
    {
        order.click(column);
    }
}

fn item_rows(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    listed: &[&Entry],
    editable: bool,
) {
    egui::Grid::new("statement_items")
        .striped(true)
        .show(ui, |ui| {
            ui.strong("Conferido");
            sort_title(ui, &mut state.order, SortColumn::Date, "Data", false);
            sort_title(
                ui,
                &mut state.order,
                SortColumn::Description,
                "Descrição",
                false,
            );
            ui.strong("Parcela");
            sort_title(ui, &mut state.order, SortColumn::Amount, "Valor", false);
            ui.end_row();
            for &entry in listed {
                let id = entry.id.to_string();
                let open = editable && !entry.is_settled();
                let mut checked = entry.checked;
                if ui
                    .add_enabled(open, egui::Checkbox::new(&mut checked, ""))
                    .changed()
                {
                    send(
                        session,
                        state,
                        "entry.check",
                        Ok(json!({"id": id, "checked": checked})),
                    );
                }
                ui.label(format::date(entry.date));
                let response = if entry.statement.is_none() {
                    ui.label(format!("{} (aguarda a fatura)", entry.description))
                } else {
                    ui.label(&entry.description)
                };
                hover_authorship(response, session, entry.id);
                ui.label(parcel_label(entry));
                match state.correcting.take() {
                    Some((editing, mut text)) if editing == id => {
                        ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0));
                        ui.horizontal(|ui| {
                            correction_buttons(ui, session, state, entry, text, false);
                        });
                    }
                    other => {
                        state.correcting = other;
                        let sign = if entry.flow == Flow::In { "-" } else { "" };
                        ui.label(format!("{sign}{}", format::amount(shown_amount(entry))));
                        ui.horizontal(|ui| {
                            if open {
                                item_actions(ui, session, state, entry, false);
                            }
                        });
                    }
                }
                ui.end_row();
            }
        });
}

/// A button of an item: small in the table's rows, large enough to touch on a phone.
fn item_button(ui: &mut egui::Ui, narrow: bool, label: &str) -> bool {
    if narrow {
        ui.button(label).clicked()
    } else {
        ui.small_button(label).clicked()
    }
}

/// What can be done with an item that is not paid.
fn item_actions(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    entry: &Entry,
    narrow: bool,
) {
    let id = entry.id.to_string();
    if item_button(ui, narrow, "Corrigir valor") {
        let amount = format::amount(shown_amount(entry));
        state.correcting = Some((id.clone(), amount));
    }
    if item_button(ui, narrow, "Mover para a próxima fatura") {
        send(
            session,
            state,
            "entry.moveToNextStatement",
            Ok(json!({"id": id})),
        );
    }
    if item_button(ui, narrow, "Excluir") {
        state.deleting = Some(entry.id);
    }
}

/// Salvar and Cancelar of the amount being corrected, which stays open until one is clicked.
fn correction_buttons(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    entry: &Entry,
    text: String,
    narrow: bool,
) {
    if item_button(ui, narrow, "Salvar") {
        let params = correction_params(entry, &text);
        send(session, state, "entry.update", params);
    }
    if !item_button(ui, narrow, "Cancelar") {
        state.correcting = Some((entry.id.to_string(), text));
    }
}

/// The items on a phone: a list where a tap on an item opens who entered it and its actions.
fn item_list(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    listed: &[&Entry],
    editable: bool,
) {
    let height = layout::touch_height(ui, tokens);
    ui.colored_label(tokens.text_muted, "Ordenar por");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = height;
        for (column, title) in [
            (SortColumn::Date, "Data"),
            (SortColumn::Description, "Descrição"),
            (SortColumn::Amount, "Valor"),
        ] {
            sort_title(ui, &mut state.order, column, title, true);
        }
    });
    if editable && listed.iter().any(|e| !e.is_settled()) {
        ui.colored_label(
            tokens.text_muted,
            "Marque o que já conferiu. Toque num item para corrigir, mover ou excluir.",
        );
    }
    cycle_list::block_frame(ui, tokens, |ui| {
        for (index, &entry) in listed.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.push_id(entry.id, |ui| {
                item_row(ui, session, state, tokens, entry, editable);
            });
        }
    });
}

fn item_row(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    entry: &Entry,
    editable: bool,
) {
    let id = entry.id.to_string();
    let open = editable && !entry.is_settled();
    let mut note = format::date(entry.date);
    if entry.installment.is_some() {
        note.push_str(&format!(" · parcela {}", parcel_label(entry)));
    }
    if entry.statement.is_none() {
        note.push_str(" · aguarda a fatura");
    }
    let tapped = ui
        .horizontal_top(|ui| {
            let mut checked = entry.checked;
            let name = format!("Conferido: {}", entry.description);
            if cycle_list::tick(ui, tokens, &name, open, &mut checked) {
                send(
                    session,
                    state,
                    "entry.check",
                    Ok(json!({"id": id, "checked": checked})),
                );
            }
            let label = egui::RichText::new(&entry.description);
            cycle_list::tap_row(ui, tokens, label, statement_amount(entry).ok(), &note).clicked()
        })
        .inner;
    if tapped {
        cycle_list::toggle(&mut state.open_row, &id);
    }
    if state.open_row.as_deref() != Some(id.as_str()) {
        return;
    }
    cycle_list::authorship(ui, session, entry.id, tokens);
    if !open {
        return;
    }
    let height = layout::touch_height(ui, tokens);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = height;
        match state.correcting.take() {
            Some((editing, mut text)) if editing == id => {
                let label = ui.label("Valor (R$)");
                ui.add(egui::TextEdit::singleline(&mut text).desired_width(90.0))
                    .labelled_by(label.id);
                ui.end_row();
                correction_buttons(ui, session, state, entry, text, true);
            }
            other => {
                state.correcting = other;
                item_actions(ui, session, state, entry, true);
            }
        }
    });
}

/// The amount an item is listed with: the settled one once paid, the planned one before.
fn shown_amount(entry: &Entry) -> Money {
    entry.settled().map_or(entry.planned, |s| s.amount)
}

#[allow(clippy::too_many_arguments)]
fn pay(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    view: &StatementView,
    editable: bool,
    narrow: bool,
) {
    let Some(statement) = view.statement else {
        return;
    };
    if statement.paid().is_some() || !editable {
        return;
    }
    if view.waiting() > 0 {
        ui.colored_label(
            tokens.over_budget,
            "Há itens que contam neste ciclo e não estão na fatura.",
        );
    }
    let mut date = state
        .pay_date
        .take()
        .unwrap_or_else(|| format::date(statement.due()));
    layout::row(ui, narrow, |ui| {
        ui.label("Pagar em");
        date_field(ui, &mut date, 90.0, false);
        let label = format!("Pagar fatura (R$ {})", format::amount(view.total));
        if ui.button(label).clicked() {
            let params = format::parse_date(&date)
                .map(|on| json!({"id": statement.id().to_string(), "date": on}));
            send(session, state, "statement.pay", params);
        }
    });
    state.pay_date = Some(date);
}

/// `card`'s sections, in their order: where its purchases go.
fn card_sections(book: &FiscalYearBook, card: AccountId) -> Vec<&Section> {
    let mut sections: Vec<_> = book
        .config()
        .sections
        .iter()
        .filter(|s| s.means == card && s.settlement == Settlement::OnStatementPayment)
        .collect();
    sections.sort_by_key(|s| s.order);
    sections
}

/// The buttons that open the purchase forms, one form at a time.
#[allow(clippy::too_many_arguments)]
fn new_purchase_buttons(
    ui: &mut egui::Ui,
    state: &mut CardState,
    book: &FiscalYearBook,
    card: AccountId,
    cycle: usize,
    range: oeconomicae_time::Cycle,
    today: CivilDate,
    paid: bool,
    narrow: bool,
) {
    if state.purchase.is_some() || state.installment.is_some() {
        return;
    }
    let sections = card_sections(book, card);
    // Day-to-day purchases usually go to the section that is not for installments.
    let usual = sections
        .iter()
        .find(|s| !s.installments_allowed)
        .or(sections.first());
    layout::row(ui, narrow, |ui| {
        if let Some(section) = usual
            && ui
                .add_enabled(!paid, egui::Button::new("Nova compra"))
                .on_hover_text("Lança uma compra na fatura escolhida no início da tela")
                .on_disabled_hover_text("Esta fatura já foi paga; escolha outra")
                .clicked()
        {
            // Dated today, as in Lançar: the statement is usually paid in a later cycle.
            state.purchase = Some(EntryDraft::new_in(
                Some(section.id.to_string()),
                cycle,
                today,
                Flow::Out,
            ));
        }
        if let Some(section) = sections.iter().find(|s| s.installments_allowed)
            && ui.button("Nova compra parcelada").clicked()
        {
            state.installment = Some(InstallmentDraft::new(
                Some(section.id.to_string()),
                cycle,
                execute_date(range, today),
            ));
        }
    });
}

/// The form's Seção row, when there is a choice.
fn section_row(ui: &mut egui::Ui, id: &str, sections: &[&Section], chosen: &mut Option<String>) {
    if sections.len() < 2 {
        return;
    }
    ui.label("Seção");
    egui::ComboBox::from_id_salt(id)
        .selected_text(
            sections
                .iter()
                .find(|s| Some(s.id.to_string()) == *chosen)
                .map_or("", |s| s.name.as_str()),
        )
        .show_ui(ui, |ui| {
            for section in sections {
                ui.selectable_value(chosen, Some(section.id.to_string()), &section.name);
            }
        });
    ui.end_row();
}

/// A purchase (or a refund, where the section takes both) on the chosen statement.
fn purchase_form(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    book: &FiscalYearBook,
    card: AccountId,
) {
    let Some(mut draft) = state.purchase.take() else {
        return;
    };
    let sections = card_sections(book, card);
    let mut keep = true;
    egui::Frame::group(ui.style())
        .fill(tokens.bg_card)
        .show(ui, |ui| {
            egui::Grid::new("purchase_form").show(ui, |ui| {
                section_row(ui, "purchase_section", &sections, &mut draft.section);
                let direction = sections
                    .iter()
                    .find(|s| Some(s.id.to_string()) == draft.section)
                    .map(|s| s.direction);
                // A section that only takes one direction fixes it.
                match direction {
                    Some(Direction::In) => draft.flow = Flow::In,
                    Some(Direction::Out) | None => draft.flow = Flow::Out,
                    Some(Direction::Both) => {
                        ui.label("Tipo");
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut draft.flow, Flow::Out, "Compra");
                            ui.radio_value(&mut draft.flow, Flow::In, "Estorno");
                        });
                        ui.end_row();
                    }
                }
                let label = ui.label("Descrição");
                ui.text_edit_singleline(&mut draft.description)
                    .labelled_by(label.id);
                ui.end_row();
                ui.label("Data da compra");
                date_field(ui, &mut draft.date, 100.0, false);
                ui.end_row();
                let label = ui.label("Valor (R$)");
                ui.add(
                    egui::TextEdit::singleline(&mut draft.planned)
                        .hint_text("0,00")
                        .desired_width(100.0),
                )
                .labelled_by(label.id);
                ui.end_row();
            });
            ui.horizontal(|ui| {
                if ui.button("Lançar compra").clicked() {
                    match draft.command() {
                        Ok((id, params)) => send(session, state, id, Ok(params)),
                        Err(err) => state.error = Some(err),
                    }
                }
                if ui.button("Cancelar").clicked() {
                    state.error = None;
                    keep = false;
                }
            });
        });
    if keep {
        state.purchase = Some(draft);
    }
}

fn installment_form(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CardState,
    tokens: Tokens,
    book: &FiscalYearBook,
    card: AccountId,
) {
    let Some(mut draft) = state.installment.take() else {
        return;
    };
    let mut sections = card_sections(book, card);
    sections.retain(|s| s.installments_allowed);
    let mut keep = true;
    egui::Frame::group(ui.style())
        .fill(tokens.bg_card)
        .show(ui, |ui| {
            egui::Grid::new("installment_form").show(ui, |ui| {
                section_row(ui, "installment_section", &sections, &mut draft.section);
                ui.label("Descrição");
                ui.text_edit_singleline(&mut draft.description);
                ui.end_row();
                ui.label("Data da compra");
                date_field(ui, &mut draft.date, 100.0, false);
                ui.end_row();
                ui.label("Total (R$)");
                ui.add(egui::TextEdit::singleline(&mut draft.total).desired_width(100.0));
                ui.end_row();
                ui.label("Parcelas");
                ui.add(egui::TextEdit::singleline(&mut draft.count).desired_width(40.0));
                ui.end_row();
            });
            ui.colored_label(
                tokens.text_muted,
                "Cada parcela vai para uma fatura; a diferença de centavos fica na primeira.",
            );
            ui.horizontal(|ui| {
                if ui.button("Lançar parcelas").clicked() {
                    send(session, state, "installment.add", draft.params());
                }
                if ui.button("Cancelar").clicked() {
                    keep = false;
                }
            });
        });
    if keep {
        state.installment = Some(draft);
    }
}
