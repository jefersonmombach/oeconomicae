//! Imprimir, in Ciclo: a dialog with the year's cycles, all ticked, and the ticked ones exported
//! as one PDF, each on its own page with the same rows the screen shows and the spendings of its
//! sub-sheets. Nothing is changed or sent, so no command is involved.

use std::collections::BTreeSet;

use oeconomicae_engine::{EngineError, Session};
use oeconomicae_exporters::pdf::{self, Column, Document, Part, Style, Table, Width};
use oeconomicae_model::{AccountId, FiscalYearBook, SectionDisplay};

use crate::cycle::{self, CycleState, Row, RowKind};
use crate::format;
use crate::health::FileSaver;
use crate::layout;
use crate::theme::Tokens;

/// How much of the window's height the list of cycles takes before it scrolls.
const LIST_SHARE: f32 = 0.5;

/// The dialog, while it is open: which cycles to print. Esc, a click outside and Cancelar close
/// it with nothing printed.
pub(crate) fn dialog(
    ui: &egui::Ui,
    session: &Session,
    state: &mut CycleState,
    files: &dyn FileSaver,
    book: &FiscalYearBook,
    account: AccountId,
    tokens: Tokens,
) {
    let Some(mut chosen) = state.printing.take() else {
        return;
    };
    let ctx = ui.ctx();
    let narrow = layout::is_narrow(ctx, tokens);
    let modal = egui::Modal::new(egui::Id::new("print_cycles")).show(ctx, |ui| {
        ui.set_max_width(layout::dialog_width(ctx));
        ui.heading("Imprimir ciclos");
        ui.add_space(6.0);
        ui.label("Desmarque os que não devem ir para o PDF.");
        ui.add_space(6.0);
        let count = book.calendar().cycles().len();
        let all = chosen.len() == count;
        let label = if all {
            "Desmarcar todos"
        } else {
            "Marcar todos"
        };
        if ui.button(label).clicked() {
            chosen = if all {
                BTreeSet::new()
            } else {
                (0..count).collect()
            };
        }
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .max_height(ctx.content_rect().height() * LIST_SHARE)
            .show(ui, |ui| {
                layout::touchable(ui, narrow, tokens);
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                for (index, range) in book.calendar().cycles().iter().enumerate() {
                    let mut ticked = chosen.contains(&index);
                    if ui
                        .checkbox(&mut ticked, format::cycle(index, *range))
                        .changed()
                    {
                        if ticked {
                            chosen.insert(index);
                        } else {
                            chosen.remove(&index);
                        }
                    }
                }
            });
        ui.add_space(6.0);
        layout::row(ui, narrow, |ui| {
            let cancel = ui.button("Cancelar").clicked();
            let print = ui
                .add_enabled(!chosen.is_empty(), egui::Button::new("Imprimir"))
                .clicked();
            (cancel, print)
        })
    });
    let (cancel, print) = modal.inner;
    if print {
        match export(session, files, book, account, &chosen) {
            Ok(place) => {
                state.error = None;
                state.printed = Some(format!("PDF exportado: {place}"));
            }
            Err(err) => state.error = Some(format!("O PDF não foi exportado: {err}")),
        }
    } else if !(cancel || modal.should_close()) {
        state.printing = Some(chosen);
    }
}

/// Saves the PDF of `cycles`; says where it went.
fn export(
    session: &Session,
    files: &dyn FileSaver,
    book: &FiscalYearBook,
    account: AccountId,
    cycles: &BTreeSet<usize>,
) -> Result<String, String> {
    let document = document(session, account, cycles).map_err(|err| session.explain(&err))?;
    let bytes = pdf::render(&document).map_err(|err| err.to_string())?;
    let name = file_name(book.calendar().label(), cycles);
    files.save(&name, "application/pdf", &bytes)
}

/// `oeconomicae-2027-ciclo-3.pdf` for one cycle, `oeconomicae-2027-ciclos.pdf` for more.
pub fn file_name(year: i32, cycles: &BTreeSet<usize>) -> String {
    match (cycles.first(), cycles.len()) {
        (Some(only), 1) => format!("oeconomicae-{year}-ciclo-{}.pdf", only.saturating_add(1)),
        _ => format!("oeconomicae-{year}-ciclos.pdf"),
    }
}

/// What is printed of `cycles`, as `account` sees them.
pub fn document(
    session: &Session,
    account: AccountId,
    cycles: &BTreeSet<usize>,
) -> Result<Document, EngineError> {
    let book = session.fiscal_year().ok_or(EngineError::NoFiscalYear)?;
    let year = book.calendar().label();
    let account_name = book
        .config()
        .account(account)
        .map_or("?", |account| account.name.as_str());
    let mut parts = Vec::new();
    for &index in cycles {
        let Some(range) = book.calendar().cycles().get(index) else {
            continue;
        };
        let situation = if session.is_cycle_closed(index) {
            "ciclo fechado"
        } else {
            "ciclo aberto"
        };
        let mut tables = vec![cycle_table(&cycle::rows(session, account, index)?)];
        tables.extend(subsheets(session, book, account, index));
        parts.push(Part {
            title: format::cycle(index, *range),
            notes: vec![format!(
                "Exercício {year} · {account_name} · {situation} · valores em R$"
            )],
            tables,
        });
    }
    Ok(Document {
        title: format!("Oeconomicae - ciclos de {year}"),
        footer: format!(
            "Oeconomicae · impresso em {}",
            format::date(session.today())
        ),
        parts,
    })
}

fn column(title: &str, width: Width, right: bool) -> Column {
    Column {
        title: title.to_string(),
        width,
        right,
    }
}

/// The table of the screen, with "Sim" where Executado is ticked.
fn cycle_table(rows: &[Row]) -> Table {
    let amounts = Width::Fixed(64);
    Table {
        title: String::new(),
        columns: vec![
            column("Executado", Width::Fixed(52), false),
            column("Descrição", Width::Rest, false),
            column("Entrada prevista", amounts, true),
            column("Saída prevista", amounts, true),
            column("Entrada realizada", amounts, true),
            column("Saída realizada", amounts, true),
        ],
        rows: rows
            .iter()
            .map(|row| {
                let executed = matches!(
                    row.kind,
                    RowKind::Entry {
                        executable: true,
                        executed: true,
                        ..
                    }
                );
                let mut cells = vec![
                    if executed { "Sim" } else { "" }.to_string(),
                    row.label.clone(),
                ];
                cells.extend(
                    [
                        row.planned_in,
                        row.planned_out,
                        row.actual_in,
                        row.actual_out,
                    ]
                    .map(|amount| amount.map_or_else(String::new, format::amount)),
                );
                let style = match row.kind {
                    RowKind::Carried | RowKind::Total | RowKind::Balance => Style::Strong,
                    RowKind::Subsheet | RowKind::Reserve | RowKind::Adjustments => Style::Muted,
                    RowKind::Entry { .. } | RowKind::Transfer { .. } => Style::Normal,
                };
                pdf::Row { cells, style }
            })
            .collect(),
    }
}

/// The spendings of each sub-sheet that has any in cycle `index`.
fn subsheets(
    session: &Session,
    book: &FiscalYearBook,
    account: AccountId,
    index: usize,
) -> Vec<Table> {
    let config = book.config();
    let mut sections: Vec<_> = config
        .sections
        .iter()
        .filter(|s| s.display == SectionDisplay::Subsheet)
        .filter(|s| config.settles_into(s.id).is_ok_and(|a| a == account))
        .collect();
    sections.sort_by_key(|s| s.order);
    sections
        .into_iter()
        .filter_map(|section| {
            let entries = session.entries_in(section.id, index);
            if entries.is_empty() {
                return None;
            }
            let status = session.budget_status(section.id, index).ok().flatten();
            Some(Table {
                title: cycle::subsheet_title(&section.name, status, " · "),
                columns: vec![
                    column("Data", Width::Fixed(64), false),
                    column("Descrição", Width::Rest, false),
                    column("Valor", Width::Fixed(80), true),
                ],
                rows: entries
                    .iter()
                    .map(|entry| pdf::Row {
                        cells: vec![
                            format::date(entry.date),
                            entry.description.clone(),
                            format::amount(cycle::spent(entry)),
                        ],
                        style: Style::Normal,
                    })
                    .collect(),
            })
        })
        .collect()
}
