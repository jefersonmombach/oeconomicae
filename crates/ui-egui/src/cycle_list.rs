//! Ciclo on a phone (`docs/ui-design.md` › Layout): the rows of the cycle table as a list of
//! blocks. Each row shows its description, its state and the amount that matters now; a tap
//! opens its details and actions.

use oeconomicae_engine::{Session, json};
use oeconomicae_money::Money;
use oeconomicae_time::{CivilDate, Cycle};

use crate::cycle::{CycleState, Row, RowKind, edit_entry, entry_of, send, set_executed};
use crate::format;
use crate::layout::touch_height;
use crate::theme::Tokens;

/// One line of the list: a table row with its columns folded into signed amounts (an outflow
/// is negative).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub label: String,
    pub planned: Option<Money>,
    pub actual: Option<Money>,
    /// The state, in words: `executado`, `previsto`, `realizado`.
    pub state: String,
}

impl Line {
    fn new(kind: &RowKind, label: &str, planned: Option<Money>, actual: Option<Money>) -> Self {
        let state = match (kind, planned, actual) {
            (RowKind::Entry { executed: true, .. }, _, _) => "executado".to_string(),
            (_, _, None) => "previsto".to_string(),
            (_, Some(planned), Some(actual)) if planned != actual => {
                format!("realizado · previsto {}", format::amount(planned))
            }
            _ => "realizado".to_string(),
        };
        Self {
            label: label.to_string(),
            planned,
            actual,
            state,
        }
    }

    /// What the line shows: the actual amount, or the planned one until there is an actual.
    pub fn amount(&self) -> Option<Money> {
        self.actual.or(self.planned)
    }
}

/// The lines `row` makes: one, or two for the Total, which has both an inflow and an outflow.
pub fn lines(row: &Row) -> Vec<Line> {
    let negative = |amount: Option<Money>| amount.and_then(|a| a.checked_neg().ok());
    let inflow = |label| Line::new(&row.kind, label, row.planned_in, row.actual_in);
    let outflow = |label| {
        Line::new(
            &row.kind,
            label,
            negative(row.planned_out),
            negative(row.actual_out),
        )
    };
    if row.kind == RowKind::Total {
        vec![inflow("Total de entradas"), outflow("Total de saídas")]
    } else if row.planned_out.is_some() || row.actual_out.is_some() {
        vec![outflow(&row.label)]
    } else {
        vec![inflow(&row.label)]
    }
}

/// The title of the block a row goes in.
fn block(kind: &RowKind) -> &'static str {
    match kind {
        RowKind::Carried => "Saldo transferido",
        RowKind::Entry { .. } => "Principal",
        RowKind::Transfer { .. } => "Transferências",
        RowKind::Subsheet => "Sub-planilhas",
        RowKind::Reserve => "Reservas dos orçamentos",
        RowKind::Adjustments => "Ajustes",
        RowKind::Total | RowKind::Balance => "Fechamento do ciclo",
    }
}

/// Draws `label` over a muted `note` (none when empty), the amount at the right.
pub(crate) fn text_row(
    ui: &mut egui::Ui,
    tokens: Tokens,
    label: egui::RichText,
    amount: Option<Money>,
    note: &str,
) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        if let Some(amount) = amount {
            let mut text = egui::RichText::new(format::amount(amount));
            if amount.minor() < 0 {
                text = text.color(tokens.over_budget);
            }
            ui.add(egui::Label::new(text).extend());
        }
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.add(egui::Label::new(label).wrap());
            if !note.is_empty() {
                let note = egui::RichText::new(note).color(tokens.text_muted);
                ui.add(egui::Label::new(note).wrap());
            }
        });
    });
}

/// A card as wide as the screen, for a block of rows.
pub(crate) fn block_frame(ui: &mut egui::Ui, tokens: Tokens, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(tokens.bg_card)
        .corner_radius(tokens.radius_md)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(4.0);
}

/// A row's checkbox, large enough to touch, `name` for screen readers; whether it was ticked
/// or cleared.
pub(crate) fn tick(
    ui: &mut egui::Ui,
    tokens: Tokens,
    name: &str,
    enabled: bool,
    checked: &mut bool,
) -> bool {
    let height = touch_height(ui, tokens);
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().interact_size.y = height;
            ui.add_enabled(enabled, egui::Checkbox::new(checked, ""))
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *checked, name)
    });
    response.changed()
}

/// Draws a row to tap: `label` over a muted `note`, the amount at the right.
pub(crate) fn tap_row(
    ui: &mut egui::Ui,
    tokens: Tokens,
    label: egui::RichText,
    amount: Option<Money>,
    note: &str,
) -> egui::Response {
    let name = label.text().to_string();
    let height = touch_height(ui, tokens);
    let response = ui
        .scope_builder(
            egui::UiBuilder::new()
                .id_salt("tap_row")
                .layout(egui::Layout::top_down(egui::Align::Min))
                .sense(egui::Sense::click()),
            |ui| {
                // Text that can be selected would take the tap.
                ui.style_mut().interaction.selectable_labels = false;
                ui.set_width(ui.available_width());
                ui.set_min_height(height);
                // Two lines of text, in the middle of the row.
                let text = 2.0 * ui.text_style_height(&egui::TextStyle::Body)
                    + ui.spacing().item_spacing.y;
                ui.add_space(((height - text) / 2.0).max(0.0));
                text_row(ui, tokens, label, amount, note);
            },
        )
        .response;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    if response.hovered() || response.has_focus() {
        let stroke = if response.has_focus() {
            ui.visuals().selection.stroke
        } else {
            ui.visuals().widgets.hovered.bg_stroke
        };
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            2.0,
            stroke,
            egui::StrokeKind::Outside,
        );
    }
    response
}

/// Opens the details of row `key` in `open`, closing any other row's, or closes them.
pub(crate) fn toggle(open: &mut Option<String>, key: &str) {
    *open = if open.as_deref() == Some(key) {
        None
    } else {
        Some(key.to_string())
    };
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn show(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    rows: &[Row],
    range: Cycle,
    today: CivilDate,
    editable: bool,
) {
    for group in rows.chunk_by(|a, b| block(&a.kind) == block(&b.kind)) {
        let Some(first) = group.first() else {
            continue;
        };
        block_frame(ui, tokens, |ui| {
            ui.strong(block(&first.kind));
            for (index, row) in group.iter().enumerate() {
                for (part, line) in lines(row).iter().enumerate() {
                    ui.separator();
                    ui.push_id((index, part), |ui| {
                        line_row(
                            ui, session, state, tokens, row, line, range, today, editable,
                        );
                    });
                }
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn line_row(
    ui: &mut egui::Ui,
    session: &mut Session,
    state: &mut CycleState,
    tokens: Tokens,
    row: &Row,
    line: &Line,
    range: Cycle,
    today: CivilDate,
    editable: bool,
) {
    let key = match &row.kind {
        RowKind::Entry { id, .. } | RowKind::Transfer { id } => id.as_str(),
        _ => line.label.as_str(),
    };
    let label = match row.kind {
        RowKind::Total | RowKind::Balance => egui::RichText::new(&line.label).strong(),
        _ => egui::RichText::new(&line.label),
    };
    let response = ui
        .horizontal_top(|ui| {
            if let RowKind::Entry {
                id,
                executable: true,
                executed,
            } = &row.kind
            {
                let mut checked = *executed;
                let name = format!("Executado: {}", line.label);
                if tick(ui, tokens, &name, editable, &mut checked) {
                    set_executed(session, state, id, checked, range, today);
                }
            }
            tap_row(ui, tokens, label, line.amount(), &line.state)
        })
        .inner;
    if response.clicked() {
        toggle(&mut state.open_row, key);
    }
    if state.open_row.as_deref() != Some(key) {
        return;
    }
    for (name, amount) in [("Previsto", line.planned), ("Realizado", line.actual)] {
        if let Some(amount) = amount {
            ui.label(format!("{name}: R$ {}", format::amount(amount)));
        }
    }
    match &row.kind {
        RowKind::Entry { id, .. } => {
            if let Some(entry) = entry_of(session, id).map(|e| e.id) {
                authorship(ui, session, entry, tokens);
            }
            if editable && ui.button("Editar").clicked() {
                edit_entry(session, state, id);
                // The form is below the whole list, out of sight.
                state.reveal_entry = true;
            }
        }
        RowKind::Transfer { id } if editable && ui.button("Remover").clicked() => {
            send(session, state, "transfer.remove", Ok(json!({"id": id})));
        }
        _ => {}
    }
}

/// Who created and last changed `entry`, written out: a phone has no pointer to hover with.
pub(crate) fn authorship(
    ui: &mut egui::Ui,
    session: &Session,
    entry: oeconomicae_model::EntryId,
    tokens: Tokens,
) {
    let text = session.entry_authorship(entry).map_or_else(
        || "Autoria não registrada".to_string(),
        |a| format::authorship(&a),
    );
    ui.colored_label(tokens.text_muted, text);
}
