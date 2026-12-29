//! Fiscal-year configuration: money accounts, sections and recurring templates
//! (`docs/sheets/gemini.md` §2.1–2.3).

use std::collections::HashSet;

use oeconomicae_money::{CurrencyCode, Money, MoneyError};

use crate::ids::{AccountId, SectionId, TemplateId};
use crate::{Flow, ModelError};

/// Where money really is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    Checking,
    /// A credit card; days of the month its statement closes and falls due, and the checking
    /// account its statements are paid from. Card entries count in that checking account's
    /// balance when their statement is paid; the card itself never holds a balance.
    Card {
        closing_day: u8,
        due_day: u8,
        paid_from: AccountId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoneyAccount {
    pub id: AccountId,
    pub name: String,
    pub kind: AccountKind,
    /// Balance at the start of the fiscal year.
    pub opening_balance: Money,
}

impl MoneyAccount {
    pub fn currency(&self) -> CurrencyCode {
        self.opening_balance.currency()
    }

    pub fn is_card(&self) -> bool {
        matches!(self.kind, AccountKind::Card { .. })
    }
}

/// How a section's entries appear in the cycle view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionDisplay {
    /// Each entry is a row of the Principal block.
    PrincipalRows,
    /// A sub-sheet, shown in the Principal block only by its total.
    Subsheet,
}

/// Which flows a section accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
    Both,
}

impl Direction {
    pub fn allows(self, flow: Flow) -> bool {
        matches!(
            (self, flow),
            (Self::Both, _) | (Self::In, Flow::In) | (Self::Out, Flow::Out)
        )
    }
}

/// When an entry starts counting in its money account's balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    /// When the user ticks "Executado".
    OnExecute,
    /// As soon as it is entered.
    Immediate,
    /// When the card statement it belongs to is paid.
    OnStatementPayment,
}

impl Settlement {
    /// The cycle whose budget and statement a spending made in cycle `current` counts in: the
    /// next one for a card, whose statement is still open, `current` itself otherwise. It may be
    /// past the year's last cycle.
    pub fn spending_cycle(self, current: usize) -> usize {
        match self {
            Self::OnStatementPayment => current.saturating_add(1),
            Self::OnExecute | Self::Immediate => current,
        }
    }
}

/// A block of the spreadsheet; its behaviour comes only from these attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub id: SectionId,
    pub name: String,
    pub order: u16,
    pub display: SectionDisplay,
    pub direction: Direction,
    /// The money account the section's entries move.
    pub means: AccountId,
    pub settlement: Settlement,
    /// Default budget per cycle; `None` when the section has no balance control.
    pub budget: Option<Money>,
    pub installments_allowed: bool,
}

/// An item that repeats every cycle and generates a planned entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringTemplate {
    pub id: TemplateId,
    pub section: SectionId,
    pub description: String,
    pub flow: Flow,
    /// Estimated amount, never negative; the flow gives the sign.
    pub estimated: Money,
}

/// Everything set up before a fiscal year starts operating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configuration {
    pub currency: CurrencyCode,
    pub accounts: Vec<MoneyAccount>,
    pub sections: Vec<Section>,
    pub templates: Vec<RecurringTemplate>,
}

impl Configuration {
    pub fn account(&self, id: AccountId) -> Option<&MoneyAccount> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn section(&self, id: SectionId) -> Option<&Section> {
        self.sections.iter().find(|s| s.id == id)
    }

    /// The checking account whose balance a section's settled entries change: the section's
    /// means, or for a card section the account the card is paid from.
    pub fn settles_into(&self, section: SectionId) -> Result<AccountId, ModelError> {
        let section = self
            .section(section)
            .ok_or(ModelError::UnknownSection(section))?;
        let means = self
            .account(section.means)
            .ok_or(ModelError::UnknownAccount(section.means))?;
        match means.kind {
            AccountKind::Checking => Ok(means.id),
            AccountKind::Card { paid_from, .. } => Ok(paid_from),
        }
    }

    /// Checks that the configuration is complete and consistent, so a fiscal year can start.
    pub fn validate(&self) -> Result<(), ModelError> {
        if !self.accounts.iter().any(|a| !a.is_card()) {
            return Err(ModelError::NoCheckingAccount);
        }
        self.validate_accounts()?;
        if self.sections.is_empty() {
            return Err(ModelError::NoSections);
        }
        self.validate_sections()?;
        self.validate_templates()
    }

    /// Checks that every account, section and template is valid and refers to ones that exist,
    /// without asking for a complete configuration: what each change made while configuring
    /// must keep true.
    pub fn check_consistent(&self) -> Result<(), ModelError> {
        self.validate_accounts()?;
        self.validate_sections()?;
        self.validate_templates()
    }

    fn validate_accounts(&self) -> Result<(), ModelError> {
        let mut ids = HashSet::new();
        for account in &self.accounts {
            if !ids.insert(account.id) {
                return Err(ModelError::DuplicateId(account.id.to_string()));
            }
            non_empty(&account.name, "account name")?;
            self.same_currency(account.opening_balance)?;
            if let AccountKind::Card {
                closing_day,
                due_day,
                ..
            } = account.kind
                && (!(1..=31).contains(&closing_day) || !(1..=31).contains(&due_day))
            {
                return Err(ModelError::InvalidCardDays {
                    closing_day,
                    due_day,
                });
            }
        }
        for account in &self.accounts {
            if let AccountKind::Card { paid_from, .. } = account.kind {
                match self.account(paid_from) {
                    Some(payer) if !payer.is_card() => {}
                    _ => return Err(ModelError::CardPaidFromNonChecking(account.id)),
                }
            }
        }
        Ok(())
    }

    fn validate_sections(&self) -> Result<(), ModelError> {
        let mut ids = HashSet::new();
        for section in &self.sections {
            if !ids.insert(section.id) {
                return Err(ModelError::DuplicateId(section.id.to_string()));
            }
            non_empty(&section.name, "section name")?;
            let means = self
                .account(section.means)
                .ok_or(ModelError::UnknownAccount(section.means))?;
            match (section.settlement, means.is_card()) {
                (Settlement::OnStatementPayment, false) => {
                    return Err(ModelError::SettlementNeedsCard(section.id));
                }
                (Settlement::OnExecute | Settlement::Immediate, true) => {
                    return Err(ModelError::SettlementNeedsChecking(section.id));
                }
                _ => {}
            }
            if section.installments_allowed && !means.is_card() {
                return Err(ModelError::InstallmentsNeedCard(section.id));
            }
            if let Some(budget) = section.budget {
                self.same_currency(budget)?;
                not_negative(budget, "budget")?;
            }
        }
        Ok(())
    }

    fn validate_templates(&self) -> Result<(), ModelError> {
        let mut ids = HashSet::new();
        for template in &self.templates {
            if !ids.insert(template.id) {
                return Err(ModelError::DuplicateId(template.id.to_string()));
            }
            non_empty(&template.description, "template description")?;
            let section = self
                .section(template.section)
                .ok_or(ModelError::UnknownSection(template.section))?;
            if !section.direction.allows(template.flow) {
                return Err(ModelError::FlowNotAllowed(section.id));
            }
            self.same_currency(template.estimated)?;
            not_negative(template.estimated, "estimated amount")?;
        }
        Ok(())
    }

    pub(crate) fn same_currency(&self, money: Money) -> Result<(), ModelError> {
        if money.currency() == self.currency {
            Ok(())
        } else {
            Err(ModelError::Money(MoneyError::CurrencyMismatch {
                expected: self.currency,
                actual: money.currency(),
            }))
        }
    }
}

pub(crate) fn non_empty(text: &str, what: &'static str) -> Result<(), ModelError> {
    if text.trim().is_empty() {
        Err(ModelError::Empty(what))
    } else {
        Ok(())
    }
}

pub(crate) fn not_negative(money: Money, what: &'static str) -> Result<(), ModelError> {
    if money.minor() < 0 {
        Err(ModelError::Negative(what))
    } else {
        Ok(())
    }
}
