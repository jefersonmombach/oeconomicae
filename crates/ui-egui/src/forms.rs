//! The configuration forms' contents as typed, and the command params each one sends. Pure
//! functions, so the forms are tested without drawing them; the engine checks the values.

use oeconomicae_engine::{Value, json};
use oeconomicae_model::{
    AccountKind, Direction, FiscalYearBook, Flow, MoneyAccount, RecurringTemplate, Section,
    SectionDisplay, Settlement,
};
use oeconomicae_time::FiscalYear;

use crate::format;

/// A money account being added (`id` is `None`) or changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountDraft {
    pub id: Option<String>,
    pub name: String,
    pub is_card: bool,
    pub closing_day: String,
    pub due_day: String,
    /// The checking account that pays the card (its id).
    pub paid_from: Option<String>,
    pub opening_balance: String,
}

impl AccountDraft {
    pub fn new_account() -> Self {
        Self {
            opening_balance: "0,00".to_string(),
            ..Self::default()
        }
    }

    pub fn from_account(account: &MoneyAccount) -> Self {
        let mut draft = Self {
            id: Some(account.id.to_string()),
            name: account.name.clone(),
            opening_balance: format::amount(account.opening_balance),
            ..Self::default()
        };
        if let AccountKind::Card {
            closing_day,
            due_day,
            paid_from,
        } = account.kind
        {
            draft.is_card = true;
            draft.closing_day = closing_day.to_string();
            draft.due_day = due_day.to_string();
            draft.paid_from = Some(paid_from.to_string());
        }
        draft
    }

    /// Params of `account.save`.
    pub fn params(&self) -> Result<Value, String> {
        let mut params = json!({
            "name": self.name,
            "kind": if self.is_card { "card" } else { "checking" },
            "openingBalance": format::parse_amount(&self.opening_balance)?,
        });
        if self.is_card {
            params["closingDay"] = json!(day(&self.closing_day, "fechamento")?);
            params["dueDay"] = json!(day(&self.due_day, "vencimento")?);
            params["paidFrom"] = json!(
                self.paid_from
                    .as_deref()
                    .ok_or("escolha a conta que paga o cartão")?
            );
        }
        with_id(params, self.id.as_deref())
    }
}

/// A section being added or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionDraft {
    pub id: Option<String>,
    pub name: String,
    pub order: String,
    pub display: SectionDisplay,
    pub direction: Direction,
    /// The money account the section moves (its id).
    pub means: Option<String>,
    pub settlement: Settlement,
    pub has_budget: bool,
    pub budget: String,
    pub installments_allowed: bool,
}

impl SectionDraft {
    /// A new section placed after `count` existing ones.
    pub fn new_section(count: usize) -> Self {
        Self {
            id: None,
            name: String::new(),
            order: count.to_string(),
            display: SectionDisplay::Subsheet,
            direction: Direction::Out,
            means: None,
            settlement: Settlement::Immediate,
            has_budget: false,
            budget: String::new(),
            installments_allowed: false,
        }
    }

    pub fn from_section(section: &Section) -> Self {
        Self {
            id: Some(section.id.to_string()),
            name: section.name.clone(),
            order: section.order.to_string(),
            display: section.display,
            direction: section.direction,
            means: Some(section.means.to_string()),
            settlement: section.settlement,
            has_budget: section.budget.is_some(),
            budget: section.budget.map(format::amount).unwrap_or_default(),
            installments_allowed: section.installments_allowed,
        }
    }

    /// Params of `section.save`.
    pub fn params(&self) -> Result<Value, String> {
        let order: u16 = self
            .order
            .trim()
            .parse()
            .map_err(|_| "a ordem é um número inteiro, 0 ou mais".to_string())?;
        let mut params = json!({
            "name": self.name,
            "order": order,
            "display": match self.display {
                SectionDisplay::PrincipalRows => "principalRows",
                SectionDisplay::Subsheet => "subsheet",
            },
            "direction": match self.direction {
                Direction::In => "in",
                Direction::Out => "out",
                Direction::Both => "both",
            },
            "means": self.means.as_deref().ok_or("escolha o meio da seção")?,
            "settlement": match self.settlement {
                Settlement::OnExecute => "onExecute",
                Settlement::Immediate => "immediate",
                Settlement::OnStatementPayment => "onStatementPayment",
            },
            "installmentsAllowed": self.installments_allowed,
        });
        if self.has_budget {
            params["budget"] = json!(format::parse_amount(&self.budget)?);
        }
        with_id(params, self.id.as_deref())
    }
}

/// A recurring template being added or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateDraft {
    pub id: Option<String>,
    /// Its section (id).
    pub section: Option<String>,
    pub description: String,
    pub flow: Flow,
    pub estimated: String,
}

impl TemplateDraft {
    pub fn new_template() -> Self {
        Self {
            id: None,
            section: None,
            description: String::new(),
            flow: Flow::Out,
            estimated: String::new(),
        }
    }

    pub fn from_template(template: &RecurringTemplate) -> Self {
        Self {
            id: Some(template.id.to_string()),
            section: Some(template.section.to_string()),
            description: template.description.clone(),
            flow: template.flow,
            estimated: format::amount(template.estimated),
        }
    }

    /// Params of `template.save`.
    pub fn params(&self) -> Result<Value, String> {
        let params = json!({
            "section": self.section.as_deref().ok_or("escolha a seção")?,
            "description": self.description,
            "flow": match self.flow {
                Flow::In => "in",
                Flow::Out => "out",
            },
            "estimated": format::parse_amount(&self.estimated)?,
        });
        with_id(params, self.id.as_deref())
    }
}

/// One cycle as typed: start and end dates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CycleDraft {
    pub start: String,
    pub end: String,
}

/// A fiscal year's cycles (and label, for a new year) as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YearDraft {
    pub label: String,
    pub cycles: Vec<CycleDraft>,
}

impl YearDraft {
    /// The cycles of `calendar`, to edit.
    pub fn from_calendar(calendar: &FiscalYear) -> Self {
        Self {
            label: calendar.label().to_string(),
            cycles: calendar
                .cycles()
                .iter()
                .map(|cycle| CycleDraft {
                    start: format::date(cycle.start()),
                    end: format::date(cycle.end()),
                })
                .collect(),
        }
    }

    /// The year after `book`: the next label, one cycle starting the day after `book` ends.
    pub fn next_after(book: &FiscalYearBook) -> Self {
        let calendar = book.calendar();
        let start = calendar
            .end()
            .and_then(|end| end.succ().ok())
            .map(format::date)
            .unwrap_or_default();
        Self {
            label: calendar.label().saturating_add(1).to_string(),
            cycles: vec![CycleDraft {
                start,
                end: String::new(),
            }],
        }
    }

    /// Adds a cycle that starts the day after the last one ends.
    pub fn add_cycle(&mut self) {
        let start = self
            .cycles
            .last()
            .and_then(|last| format::parse_date(&last.end).ok())
            .and_then(|end| oeconomicae_time::CivilDate::parse_iso(&end).ok())
            .and_then(|end| end.succ().ok())
            .map(format::date)
            .unwrap_or_default();
        self.cycles.push(CycleDraft {
            start,
            end: String::new(),
        });
    }

    /// The `cycles` param: `[{"start", "end"}]` in the engine's date form.
    pub fn cycles_param(&self) -> Result<Value, String> {
        if self.cycles.is_empty() {
            return Err("o exercício precisa de ao menos um ciclo".to_string());
        }
        let date = |text: &str, which: &str, number: usize| {
            if text.trim().is_empty() {
                Err(format!(
                    "ciclo {number}: falta a data de {which} (dd/mm/aaaa)"
                ))
            } else {
                format::parse_date(text).map_err(|err| format!("ciclo {number}: {err}"))
            }
        };
        let cycles = self
            .cycles
            .iter()
            .zip(1..)
            .map(|(cycle, number)| {
                Ok(json!({
                    "start": date(&cycle.start, "início", number)?,
                    "end": date(&cycle.end, "fim", number)?,
                }))
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Value::Array(cycles))
    }

    /// Params of `year.create` and `year.copyToNext`.
    pub fn year_params(&self) -> Result<Value, String> {
        let label: i32 = self
            .label
            .trim()
            .parse()
            .map_err(|_| "o exercício é um ano, como 2027".to_string())?;
        Ok(json!({"label": label, "cycles": self.cycles_param()?}))
    }

    /// Params of `year.setCycles`.
    pub fn set_cycles_params(&self) -> Result<Value, String> {
        Ok(json!({"cycles": self.cycles_param()?}))
    }
}

fn day(text: &str, what: &str) -> Result<u8, String> {
    text.trim()
        .parse::<u8>()
        .ok()
        .filter(|day| (1..=31).contains(day))
        .ok_or_else(|| format!("o dia de {what} vai de 1 a 31"))
}

fn with_id(mut params: Value, id: Option<&str>) -> Result<Value, String> {
    if let Some(id) = id {
        params["id"] = json!(id);
    }
    Ok(params)
}
