//! What a fiscal year hands over to the next one when the next one starts (docs/gaps.md G21).
//!
//! The previous year must be over: every cycle closed and every card purchase paid. Each money
//! account copied from it opens with the balance its origin closed with (the database writes
//! that, with the same rule as `oeconomicae_analytics::balance`), and an account that closes
//! with money cannot be left out. The installment purchases with parcels still to pay continue
//! here: the same purchase, on the section copied from theirs, with the next parcels paid one per
//! cycle from the first; parcels beyond this year wait for the year after.

use oeconomicae_analytics::balance;
use oeconomicae_model::{
    Entry, EntryId, FiscalYearBook, Flow, Installment, InstallmentPlan, InstallmentPlanId,
    Settlement,
};
use oeconomicae_money::Money;
use oeconomicae_storage::LoadedYear;

use crate::record_cmds::invalid;
use crate::{EngineError, Session, YearData};

/// The installment purchases carried into a year, each with the purchase it continues, and
/// their parcels.
#[derive(Debug, Default)]
pub(crate) struct Carry {
    pub plans: Vec<(InstallmentPlan, InstallmentPlanId)>,
    pub parcels: Vec<Entry>,
}

/// What `book` (the loaded year, started on a copy) receives from the year it was copied from.
/// Nothing for a year that was not copied.
pub(crate) fn carry_into(session: &Session, book: &FiscalYearBook) -> Result<Carry, EngineError> {
    let Some(from) = session.lineage().copied_from else {
        return Ok(Carry::default());
    };
    let previous = session
        .previous_year()
        .filter(|previous| previous.id == from)
        .ok_or_else(|| {
            invalid(
                "o exercício anterior não foi carregado; abra este exercício de novo para \
                 começá-lo",
            )
        })?;
    let label = book.calendar().label();
    let before = previous.book.calendar().label();

    let open = previous
        .closed_cycles
        .iter()
        .filter(|closed| !**closed)
        .count();
    if open > 0 {
        return Err(invalid(format!(
            "feche todos os ciclos de {before} antes (falta{} {open}): o saldo inicial de \
             {label} vem do fechamento de {before}",
            if open == 1 { "" } else { "m" }
        )));
    }
    let unpaid = unpaid_card_purchases(previous)?;
    if unpaid > 0 {
        return Err(invalid(format!(
            "{before} tem {unpaid} compra{} no cartão ainda não paga{}; pague as faturas \
             antes de começar {label}",
            if unpaid == 1 { "" } else { "s" },
            if unpaid == 1 { "" } else { "s" },
        )));
    }
    for account in &previous.book.config().accounts {
        let closing = closing_balance(previous, account.id)?;
        let kept = session
            .lineage()
            .accounts
            .values()
            .any(|o| *o == account.id);
        if !kept && !closing.is_zero() {
            return Err(invalid(format!(
                "a conta {} termina {before} com R$ {}; ela precisa continuar em {label}",
                account.name,
                closing.to_decimal_string().replace('.', ",")
            )));
        }
    }

    let mut carry = Carry::default();
    for plan in &previous.installment_plans {
        let last = previous
            .entries
            .iter()
            .filter_map(|e| e.installment)
            .filter(|(id, _)| *id == plan.id())
            .map(|(_, installment)| installment.number())
            .max()
            .unwrap_or(0);
        if last >= plan.count() {
            continue;
        }
        continue_plan(session, book, previous, plan, last, &mut carry)?;
    }
    Ok(carry)
}

/// The balance `account` of the previous year closed with.
pub(crate) fn closing_balance(
    previous: &LoadedYear,
    account: oeconomicae_model::AccountId,
) -> Result<Money, EngineError> {
    let end = previous
        .book
        .calendar()
        .end()
        .ok_or(EngineError::NoFiscalYear)?;
    let data = YearData {
        entries: previous.entries.clone(),
        transfers: previous.transfers.clone(),
        adjustments: previous.adjustments.clone(),
        budgets: Vec::new(),
        statements: previous.statements.clone(),
        installment_plans: Vec::new(),
    };
    Ok(balance(&previous.book, &data.records(), account, end)?)
}

fn unpaid_card_purchases(previous: &LoadedYear) -> Result<usize, EngineError> {
    let config = previous.book.config();
    let mut count = 0_usize;
    for entry in &previous.entries {
        let section = config
            .section(entry.section)
            .ok_or_else(|| invalid("o exercício anterior tem um lançamento sem seção"))?;
        if section.settlement == Settlement::OnStatementPayment && !entry.is_settled() {
            count = count.saturating_add(1);
        }
    }
    Ok(count)
}

/// Carries the parcels after `last` of `plan` into `book`.
fn continue_plan(
    session: &Session,
    book: &FiscalYearBook,
    previous: &LoadedYear,
    plan: &InstallmentPlan,
    last: u16,
    carry: &mut Carry,
) -> Result<(), EngineError> {
    let label = book.calendar().label();
    let old_section = previous
        .book
        .config()
        .section(plan.section())
        .ok_or_else(|| invalid("o exercício anterior tem um parcelamento sem seção"))?;
    let section = session
        .lineage()
        .sections
        .iter()
        .find(|(_, origin)| **origin == plan.section())
        .map(|(id, _)| *id)
        .and_then(|id| book.config().section(id))
        .ok_or_else(|| {
            invalid(format!(
                "a seção {} tem parcelas de \"{}\" a pagar em {label}; ela precisa continuar \
                 em {label}",
                old_section.name,
                plan.description()
            ))
        })?;
    if section.settlement != Settlement::OnStatementPayment || !section.installments_allowed {
        return Err(invalid(format!(
            "a seção {} precisa ser de cartão e aceitar parcelamento em {label}: \"{}\" tem \
             parcelas a pagar",
            section.name,
            plan.description()
        )));
    }

    let continued = InstallmentPlan::new(
        InstallmentPlanId::new(session.new_id()?),
        section.id,
        plan.purchase_date(),
        plan.description(),
        plan.total(),
        plan.count(),
    )?;
    let amounts = plan.parcels()?;
    let cycles = book.calendar().cycles();
    // The first carried parcel is paid in the first cycle, so it is dated in the cycle before
    // (the previous year's last, within this year's lead-in), like any card purchase.
    let first_date = match (
        previous.book.calendar().cycles().last(),
        book.calendar().lead_in_start(),
    ) {
        (Some(cycle), Some(lead_in)) => cycle.start().max(lead_in),
        _ => return Err(EngineError::NoFiscalYear),
    };
    for (index, number) in (last.saturating_add(1)..=plan.count()).enumerate() {
        let date = if index == 0 {
            first_date
        } else {
            match cycles.get(index.saturating_sub(1)) {
                Some(cycle) if index < cycles.len() => cycle.start(),
                // Paid after this year: carried again when the next one starts.
                _ => break,
            }
        };
        let amount = amounts
            .get(usize::from(number).saturating_sub(1))
            .map(|(_, amount)| *amount)
            .ok_or_else(|| invalid("parcelas demais"))?;
        let mut parcel = Entry::planned(
            EntryId::new(session.new_id()?),
            section.id,
            date,
            plan.description(),
            Flow::Out,
            amount,
        )?;
        parcel.installment = Some((continued.id(), Installment::new(number, plan.count())?));
        book.check_entry(&parcel)?;
        carry.parcels.push(parcel);
    }
    carry.plans.push((continued, plan.id()));
    Ok(())
}
