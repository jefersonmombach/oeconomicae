//! Synthetic demo household for development and tests: configured like the spreadsheet, with a
//! few made-up records in the cycle that holds `today`. No real data.

use oeconomicae_model::{
    AccountId, AccountKind, Configuration, Direction, Entry, EntryId, FiscalYearBook, Flow,
    HouseholdId, ModelError, MoneyAccount, RecurringTemplate, Section, SectionDisplay, SectionId,
    Settlement, TemplateId, Transfer, TransferId,
};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};

use crate::YearData;

const CHECKING: AccountId = AccountId::from_u128(1);
const CARD: AccountId = AccountId::from_u128(2);
const RESERVE: AccountId = AccountId::from_u128(3);
const PRINCIPAL: SectionId = SectionId::from_u128(10);
const DEBIT: SectionId = SectionId::from_u128(11);
const CREDIT: SectionId = SectionId::from_u128(12);
const INSTALLMENTS: SectionId = SectionId::from_u128(13);
const FUEL: SectionId = SectionId::from_u128(14);

/// A fiscal year of 12 cycles running from the 24th to the 23rd that contains `today`, already
/// operating, and a few records in today's cycle.
pub(crate) fn household(today: CivilDate) -> Result<(FiscalYearBook, YearData), ModelError> {
    let brl = CurrencyCode::new("BRL", 2)?;
    let reais = |minor| Money::new(minor, brl);

    // The year named N runs from 24-Dez of N−1 to 23-Dez of N.
    let label = if (today.month(), today.day()) >= (12, 24) {
        today.year().saturating_add(1)
    } else {
        today.year()
    };
    let first = CivilDate::new(label.saturating_sub(1), 12, 24)?;
    let mut cycles = Vec::with_capacity(12);
    for i in 0..12 {
        let start = first.checked_add_months(i)?;
        let end = first.checked_add_months(i + 1)?.pred()?;
        cycles.push(Cycle::new(start, end)?);
    }
    let calendar = FiscalYear::new(label, cycles)?;

    let account = |id, name: &str, kind, opening| MoneyAccount {
        id,
        name: name.to_string(),
        kind,
        opening_balance: reais(opening),
    };
    let section =
        |id, name: &str, order, display, means, settlement, budget: Option<i128>| Section {
            id,
            name: name.to_string(),
            order,
            display,
            direction: if display == SectionDisplay::PrincipalRows {
                Direction::Both
            } else {
                Direction::Out
            },
            means,
            settlement,
            budget: budget.map(reais),
            installments_allowed: id == INSTALLMENTS,
        };
    use SectionDisplay::{PrincipalRows, Subsheet};
    use Settlement::{Immediate, OnExecute, OnStatementPayment};
    let config = Configuration {
        currency: brl,
        accounts: vec![
            account(CHECKING, "Conta Corrente", AccountKind::Checking, 150_000),
            account(
                CARD,
                "Cartão de Crédito",
                AccountKind::Card {
                    closing_day: 20,
                    due_day: 28,
                    paid_from: CHECKING,
                },
                0,
            ),
            account(
                RESERVE,
                "Fundo de Reserva",
                AccountKind::Checking,
                1_000_000,
            ),
        ],
        sections: vec![
            section(
                PRINCIPAL,
                "Principal",
                0,
                PrincipalRows,
                CHECKING,
                OnExecute,
                None,
            ),
            section(
                DEBIT,
                "Gastos Dia-a-Dia - Débito",
                1,
                Subsheet,
                CHECKING,
                Immediate,
                Some(80_000),
            ),
            section(
                CREDIT,
                "Gastos Dia-a-Dia - Crédito",
                2,
                Subsheet,
                CARD,
                OnStatementPayment,
                Some(120_000),
            ),
            section(
                INSTALLMENTS,
                "Despesas Parceladas",
                3,
                Subsheet,
                CARD,
                OnStatementPayment,
                None,
            ),
            section(
                FUEL,
                "Gastos Combustível",
                4,
                Subsheet,
                CHECKING,
                Immediate,
                Some(60_000),
            ),
        ],
        templates: vec![RecurringTemplate {
            id: TemplateId::from_u128(100),
            section: PRINCIPAL,
            description: "Luz".to_string(),
            flow: Flow::Out,
            estimated: reais(40_000),
        }],
    };
    let mut year = FiscalYearBook::configuring(HouseholdId::from_u128(1), calendar, config);
    year.start()?;

    let cycle = year.calendar().cycle_index_of(today).unwrap_or(0);
    let cycle_start = year.calendar().cycle_of(today).map_or(today, Cycle::start);
    let mut salary = Entry::planned(
        EntryId::from_u128(1),
        PRINCIPAL,
        cycle,
        cycle_start,
        "Salário",
        Flow::In,
        reais(500_000),
    )?;
    salary.settle(cycle_start, reais(500_000))?;
    let light = Entry::planned(
        EntryId::from_u128(2),
        PRINCIPAL,
        cycle,
        cycle_start,
        "Luz",
        Flow::Out,
        reais(40_000),
    )?;
    let mut market = Entry::planned(
        EntryId::from_u128(3),
        DEBIT,
        cycle,
        cycle_start,
        "Mercado",
        Flow::Out,
        reais(23_450),
    )?;
    market.settle(cycle_start, reais(23_450))?;
    let reserve_in = Transfer::new(
        TransferId::from_u128(1),
        cycle,
        cycle_start,
        RESERVE,
        CHECKING,
        reais(100_000),
    )?;

    Ok((
        year,
        YearData {
            entries: vec![salary, light, market],
            transfers: vec![reserve_in],
            ..YearData::default()
        },
    ))
}
