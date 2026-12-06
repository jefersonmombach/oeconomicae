//! Operational records of a fiscal year: entries, transfers, budgets, installment plans, card
//! statements and balance adjustments (`docs/sheets/gemini.md` §2.1, §2.4, §3).
//!
//! Entries, transfers, adjustments and statements belong to the cycle they were recorded in (an
//! index into the year's cycles, which never lose one); their dates only inform (decided by the
//! owner on 2026-12-06, `gemini.md` §5).

use oeconomicae_money::Money;
use oeconomicae_time::CivilDate;

use crate::ModelError;
use crate::config::{non_empty, not_negative};
use crate::ids::{
    AccountId, AdjustmentId, EntryId, InstallmentPlanId, SectionId, StatementId, TransferId,
};

/// Whether money comes in or goes out. Amounts are stored as non-negative values; the flow gives
/// the sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    In,
    Out,
}

impl Flow {
    /// `amount` signed by the flow: positive for `In`, negative for `Out`.
    pub fn signed(self, amount: Money) -> Result<Money, ModelError> {
        match self {
            Self::In => Ok(amount),
            Self::Out => Ok(amount.checked_neg()?),
        }
    }
}

/// Parcel `number` of `count` (`6/10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Installment {
    number: u16,
    count: u16,
}

impl Installment {
    pub fn new(number: u16, count: u16) -> Result<Self, ModelError> {
        if number == 0 || count == 0 || number > count {
            return Err(ModelError::InvalidInstallment { number, count });
        }
        Ok(Self { number, count })
    }

    pub const fn number(self) -> u16 {
        self.number
    }

    pub const fn count(self) -> u16 {
        self.count
    }
}

/// The settled part of an entry: the amount that counts in the balance, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settled {
    pub date: CivilDate,
    pub amount: Money,
}

/// One line of a section in a cycle: planned, and settled once it counts in the balance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: EntryId,
    pub section: SectionId,
    /// The cycle it counts in; for a card purchase on a statement, the statement's.
    pub cycle: usize,
    /// Informative (the purchase date for card entries); any day.
    pub date: CivilDate,
    pub description: String,
    pub flow: Flow,
    /// Planned amount, never negative.
    pub planned: Money,
    settled: Option<Settled>,
    /// The card statement the entry belongs to (card sections only).
    pub statement: Option<StatementId>,
    pub installment: Option<(InstallmentPlanId, Installment)>,
    /// Checked against the card statement ("conferido"); it never changes a balance.
    pub checked: bool,
}

impl Entry {
    /// A planned, not yet settled entry.
    pub fn planned(
        id: EntryId,
        section: SectionId,
        cycle: usize,
        date: CivilDate,
        description: impl Into<String>,
        flow: Flow,
        planned: Money,
    ) -> Result<Self, ModelError> {
        let description = description.into();
        non_empty(&description, "entry description")?;
        not_negative(planned, "planned amount")?;
        Ok(Self {
            id,
            section,
            cycle,
            date,
            description,
            flow,
            planned,
            settled: None,
            statement: None,
            installment: None,
            checked: false,
        })
    }

    pub fn settled(&self) -> Option<Settled> {
        self.settled
    }

    pub fn is_settled(&self) -> bool {
        self.settled.is_some()
    }

    /// Marks the entry as settled. An entry settles once; correcting it is a separate action.
    pub fn settle(&mut self, date: CivilDate, amount: Money) -> Result<(), ModelError> {
        if self.settled.is_some() {
            return Err(ModelError::AlreadySettled(self.id));
        }
        not_negative(amount, "settled amount")?;
        if amount.currency() != self.planned.currency() {
            return Err(ModelError::Money(
                oeconomicae_money::MoneyError::CurrencyMismatch {
                    expected: self.planned.currency(),
                    actual: amount.currency(),
                },
            ));
        }
        self.settled = Some(Settled { date, amount });
        Ok(())
    }

    /// Undoes the settlement ("Executado" unticked): the entry is planned again. Whether its
    /// cycle still allows it is for the caller (closed cycles are locked).
    pub fn unsettle(&mut self) {
        self.settled = None;
    }

    /// The settled amount with its sign (`None` while planned).
    pub fn signed_settled(&self) -> Result<Option<Money>, ModelError> {
        self.settled.map(|s| self.flow.signed(s.amount)).transpose()
    }
}

/// Money moved between two of the household's own accounts. One record, never two loose entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transfer {
    id: TransferId,
    cycle: usize,
    date: CivilDate,
    from: AccountId,
    to: AccountId,
    amount: Money,
}

impl Transfer {
    pub fn new(
        id: TransferId,
        cycle: usize,
        date: CivilDate,
        from: AccountId,
        to: AccountId,
        amount: Money,
    ) -> Result<Self, ModelError> {
        if from == to {
            return Err(ModelError::SameAccountTransfer(from));
        }
        positive(amount, "transfer amount")?;
        Ok(Self {
            id,
            cycle,
            date,
            from,
            to,
            amount,
        })
    }

    pub const fn id(self) -> TransferId {
        self.id
    }

    pub const fn cycle(self) -> usize {
        self.cycle
    }

    pub const fn date(self) -> CivilDate {
        self.date
    }

    pub const fn from(self) -> AccountId {
        self.from
    }

    pub const fn to(self) -> AccountId {
        self.to
    }

    pub const fn amount(self) -> Money {
        self.amount
    }
}

/// A section's budget in one cycle (identified by the cycle's start date).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    section: SectionId,
    cycle_start: CivilDate,
    amount: Money,
}

impl Budget {
    pub fn new(
        section: SectionId,
        cycle_start: CivilDate,
        amount: Money,
    ) -> Result<Self, ModelError> {
        not_negative(amount, "budget")?;
        Ok(Self {
            section,
            cycle_start,
            amount,
        })
    }

    pub const fn section(self) -> SectionId {
        self.section
    }

    pub const fn cycle_start(self) -> CivilDate {
        self.cycle_start
    }

    pub const fn amount(self) -> Money {
        self.amount
    }
}

/// A card purchase paid in installments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallmentPlan {
    id: InstallmentPlanId,
    section: SectionId,
    purchase_date: CivilDate,
    description: String,
    total: Money,
    count: u16,
}

impl InstallmentPlan {
    /// Upper bound on the number of installments.
    pub const MAX_COUNT: u16 = 120;

    pub fn new(
        id: InstallmentPlanId,
        section: SectionId,
        purchase_date: CivilDate,
        description: impl Into<String>,
        total: Money,
        count: u16,
    ) -> Result<Self, ModelError> {
        let description = description.into();
        non_empty(&description, "installment description")?;
        positive(total, "installment total")?;
        if !(2..=Self::MAX_COUNT).contains(&count) {
            return Err(ModelError::InstallmentCount(count));
        }
        Ok(Self {
            id,
            section,
            purchase_date,
            description,
            total,
            count,
        })
    }

    pub const fn id(&self) -> InstallmentPlanId {
        self.id
    }

    pub const fn section(&self) -> SectionId {
        self.section
    }

    pub const fn purchase_date(&self) -> CivilDate {
        self.purchase_date
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub const fn total(&self) -> Money {
        self.total
    }

    pub const fn count(&self) -> u16 {
        self.count
    }

    /// The parcel amounts, `1/n` first; they sum to the total and the leftover centavos are on
    /// the first.
    pub fn parcels(&self) -> Result<Vec<(Installment, Money)>, ModelError> {
        let amounts = self.total.split(u32::from(self.count))?;
        (1..=self.count)
            .zip(amounts)
            .map(|(number, amount)| Ok((Installment::new(number, self.count)?, amount)))
            .collect()
    }
}

/// One closing of a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Statement {
    id: StatementId,
    card: AccountId,
    /// The cycle it is paid in, with every purchase on it.
    cycle: usize,
    closing: CivilDate,
    due: CivilDate,
    paid: Option<Settled>,
}

impl Statement {
    pub fn new(
        id: StatementId,
        card: AccountId,
        cycle: usize,
        closing: CivilDate,
        due: CivilDate,
    ) -> Result<Self, ModelError> {
        if due < closing {
            return Err(ModelError::DueBeforeClosing { closing, due });
        }
        Ok(Self {
            id,
            card,
            cycle,
            closing,
            due,
            paid: None,
        })
    }

    pub const fn id(self) -> StatementId {
        self.id
    }

    pub const fn card(self) -> AccountId {
        self.card
    }

    pub const fn cycle(self) -> usize {
        self.cycle
    }

    pub const fn closing(self) -> CivilDate {
        self.closing
    }

    pub const fn due(self) -> CivilDate {
        self.due
    }

    pub const fn paid(self) -> Option<Settled> {
        self.paid
    }

    /// Records the payment. A statement is paid once.
    pub fn pay(&mut self, date: CivilDate, amount: Money) -> Result<(), ModelError> {
        if self.paid.is_some() {
            return Err(ModelError::StatementAlreadyPaid(self.id));
        }
        not_negative(amount, "paid amount")?;
        self.paid = Some(Settled { date, amount });
        Ok(())
    }
}

/// An explicit balance correction, recorded when a cycle's computed balance differs from the
/// bank's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjustment {
    id: AdjustmentId,
    cycle: usize,
    date: CivilDate,
    account: AccountId,
    /// Signed correction.
    amount: Money,
    reason: String,
}

impl Adjustment {
    pub fn new(
        id: AdjustmentId,
        cycle: usize,
        date: CivilDate,
        account: AccountId,
        amount: Money,
        reason: impl Into<String>,
    ) -> Result<Self, ModelError> {
        let reason = reason.into();
        non_empty(&reason, "adjustment reason")?;
        if amount.is_zero() {
            return Err(ModelError::ZeroAdjustment);
        }
        Ok(Self {
            id,
            cycle,
            date,
            account,
            amount,
            reason,
        })
    }

    pub const fn id(&self) -> AdjustmentId {
        self.id
    }

    pub const fn cycle(&self) -> usize {
        self.cycle
    }

    pub const fn date(&self) -> CivilDate {
        self.date
    }

    pub const fn account(&self) -> AccountId {
        self.account
    }

    pub const fn amount(&self) -> Money {
        self.amount
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }
}

fn positive(money: Money, what: &'static str) -> Result<(), ModelError> {
    if money.minor() > 0 {
        Ok(())
    } else {
        Err(ModelError::NotPositive(what))
    }
}
