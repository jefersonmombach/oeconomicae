//! What a fiscal year's records already use. While the year is reopened to adjust its
//! configuration, those accounts and sections keep their behaviour, so no change rewrites what
//! was recorded (decided by the owner on 2026-12-05, `docs/sheets/gemini.md` §5).

use std::collections::HashSet;

use crate::ModelError;
use crate::config::{AccountKind, Configuration};
use crate::ids::{AccountId, SectionId};
use crate::ops::{Adjustment, Budget, Entry, InstallmentPlan, Statement, Transfer};

/// The accounts and sections a year's records use.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InUse {
    accounts: HashSet<AccountId>,
    sections: HashSet<SectionId>,
}

impl InUse {
    /// A section is used by its entries, budgets and installment purchases. An account is used
    /// by transfers, adjustments and card statements, and by the entries of every section that
    /// moves it: the section's means and, for a card, the account the card is paid from.
    pub fn collect(
        config: &Configuration,
        entries: &[Entry],
        transfers: &[Transfer],
        adjustments: &[Adjustment],
        budgets: &[Budget],
        statements: &[Statement],
        plans: &[InstallmentPlan],
    ) -> Self {
        let mut used = Self::default();
        used.sections.extend(entries.iter().map(|e| e.section));
        used.sections.extend(budgets.iter().map(|b| b.section()));
        used.sections
            .extend(plans.iter().map(InstallmentPlan::section));
        for transfer in transfers {
            used.accounts.extend([transfer.from(), transfer.to()]);
        }
        used.accounts
            .extend(adjustments.iter().map(Adjustment::account));
        used.accounts.extend(statements.iter().map(|s| s.card()));
        for entry in entries {
            let Some(section) = config.section(entry.section) else {
                continue;
            };
            used.accounts.insert(section.means);
            if let Some(AccountKind::Card { paid_from, .. }) =
                config.account(section.means).map(|a| a.kind)
            {
                used.accounts.insert(paid_from);
            }
        }
        used
    }

    pub fn account(&self, id: AccountId) -> bool {
        self.accounts.contains(&id)
    }

    pub fn section(&self, id: SectionId) -> bool {
        self.sections.contains(&id)
    }

    /// Checks that `after` keeps every account and section in use as `before` has it, apart
    /// from an account's name and a section's name, order and display. The opening balance of
    /// an account for which `opening_free` is true changes too: the owner corrects it while the
    /// year's first cycle is open (decided on 2026-12-10, `docs/sheets/gemini.md` §5).
    pub fn check_change(
        &self,
        before: &Configuration,
        after: &Configuration,
        opening_free: impl Fn(AccountId) -> bool,
    ) -> Result<(), ModelError> {
        for old in before.accounts.iter().filter(|a| self.account(a.id)) {
            let kept = after.account(old.id).is_some_and(|new| {
                new.kind == old.kind
                    && (new.opening_balance == old.opening_balance || opening_free(old.id))
            });
            if !kept {
                return Err(ModelError::AccountInUse(old.id));
            }
        }
        for old in before.sections.iter().filter(|s| self.section(s.id)) {
            let kept = after.section(old.id).is_some_and(|new| {
                new.direction == old.direction
                    && new.means == old.means
                    && new.settlement == old.settlement
                    && new.budget == old.budget
                    && new.installments_allowed == old.installments_allowed
            });
            if !kept {
                return Err(ModelError::SectionInUse(old.id));
            }
        }
        Ok(())
    }
}
