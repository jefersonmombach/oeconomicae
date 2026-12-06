//! A synthetic household configured like the spreadsheet, with two cycles of made-up records.
//! The expected numbers in `numbers.rs` are computed by hand from these records.

use oeconomicae_model::*;
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};

pub fn reais(minor: i128) -> Money {
    Money::new(minor, CurrencyCode::new("BRL", 2).unwrap())
}

pub fn d(y: i32, m: u8, day: u8) -> CivilDate {
    CivilDate::new(y, m, day).unwrap()
}

pub const CHECKING: AccountId = AccountId::from_u128(1);
pub const CARD: AccountId = AccountId::from_u128(2);
pub const RESERVE: AccountId = AccountId::from_u128(3);

pub const PRINCIPAL: SectionId = SectionId::from_u128(10);
pub const DEBIT: SectionId = SectionId::from_u128(11);
pub const CREDIT: SectionId = SectionId::from_u128(12);
pub const INSTALLMENTS: SectionId = SectionId::from_u128(13);
pub const FUEL: SectionId = SectionId::from_u128(14);

pub const STATEMENT_FEB: StatementId = StatementId::from_u128(50);

fn section(
    id: SectionId,
    order: u16,
    display: SectionDisplay,
    means: AccountId,
    settlement: Settlement,
    budget: Option<i128>,
) -> Section {
    Section {
        id,
        name: format!("Seção {order}"),
        order,
        display,
        direction: Direction::Both,
        means,
        settlement,
        budget: budget.map(reais),
        installments_allowed: id == INSTALLMENTS,
    }
}

pub fn year() -> FiscalYearBook {
    use SectionDisplay::*;
    use Settlement::*;
    let account = |id, name: &str, kind, opening| MoneyAccount {
        id,
        name: name.to_string(),
        kind,
        opening_balance: reais(opening),
    };
    let config = Configuration {
        currency: CurrencyCode::new("BRL", 2).unwrap(),
        accounts: vec![
            account(CHECKING, "Conta corrente", AccountKind::Checking, 150_000),
            account(
                CARD,
                "Cartão",
                AccountKind::Card {
                    closing_day: 20,
                    due_day: 5,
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
            section(PRINCIPAL, 0, PrincipalRows, CHECKING, OnExecute, None),
            section(DEBIT, 1, Subsheet, CHECKING, Immediate, Some(80_000)),
            section(CREDIT, 2, Subsheet, CARD, OnStatementPayment, Some(120_000)),
            section(INSTALLMENTS, 3, Subsheet, CARD, OnStatementPayment, None),
            section(FUEL, 4, Subsheet, CHECKING, Immediate, Some(60_000)),
        ],
        templates: vec![],
    };
    let calendar = FiscalYear::new(
        2027,
        vec![
            Cycle::new(d(2026, 12, 24), d(2027, 1, 27)).unwrap(),
            Cycle::new(d(2027, 1, 28), d(2027, 2, 24)).unwrap(),
            Cycle::new(d(2027, 2, 25), d(2027, 3, 26)).unwrap(),
        ],
    )
    .unwrap();
    let mut year = FiscalYearBook::configuring(HouseholdId::from_u128(1), calendar, config);
    year.start().unwrap();
    year
}

pub struct Data {
    pub entries: Vec<Entry>,
    pub transfers: Vec<Transfer>,
    pub adjustments: Vec<Adjustment>,
    pub budgets: Vec<Budget>,
    pub statements: Vec<Statement>,
}

impl Data {
    pub fn records(&self) -> oeconomicae_analytics::Records<'_> {
        oeconomicae_analytics::Records {
            entries: &self.entries,
            transfers: &self.transfers,
            adjustments: &self.adjustments,
            budgets: &self.budgets,
            statements: &self.statements,
        }
    }
}

fn entry(
    n: u128,
    section: SectionId,
    cycle: usize,
    date: CivilDate,
    flow: Flow,
    planned: i128,
    settled_on: Option<(CivilDate, i128)>,
) -> Entry {
    let mut entry = Entry::planned(
        EntryId::from_u128(n),
        section,
        cycle,
        date,
        "Item",
        flow,
        reais(planned),
    )
    .unwrap();
    if let Some((on, amount)) = settled_on {
        entry.settle(on, reais(amount)).unwrap();
    }
    entry
}

/// Cycle 0 (24-Dez..27-Jan) and cycle 1 (28-Jan..24-Fev):
///
/// - opening: checking 1.500,00, reserve 10.000,00, card 0
/// - cycle 0 Principal: salary +5.000,00 settled; light −342,00 settled; school −1.000,00 planned
/// - cycle 0: reserve → checking 2.000,00; bank fee adjustment −12,50
/// - cycle 0 Débito: 300,00 + 150,00 (settled at once); Combustível: 700,00 (budget 600,00)
/// - card purchases made in cycle 0, recorded in cycle 1: Crédito 250,00 and parcel 1/10 of
///   70,00, both on cycle 1's statement due 05-Fev, paid that day
/// - cycle 1 Débito budget overridden to 500,00
pub fn data() -> Data {
    use Flow::*;
    let mut credit = entry(
        7,
        CREDIT,
        1,
        d(2027, 1, 20),
        Out,
        25_000,
        Some((d(2027, 2, 5), 25_000)),
    );
    credit.statement = Some(STATEMENT_FEB);
    let mut parcel = entry(
        8,
        INSTALLMENTS,
        1,
        d(2027, 1, 20),
        Out,
        7_000,
        Some((d(2027, 2, 5), 7_000)),
    );
    parcel.statement = Some(STATEMENT_FEB);
    parcel.installment = Some((
        InstallmentPlanId::from_u128(1),
        Installment::new(1, 10).unwrap(),
    ));

    Data {
        entries: vec![
            entry(
                1,
                PRINCIPAL,
                0,
                d(2027, 1, 5),
                In,
                500_000,
                Some((d(2027, 1, 5), 500_000)),
            ),
            entry(
                2,
                PRINCIPAL,
                0,
                d(2027, 1, 10),
                Out,
                34_200,
                Some((d(2027, 1, 10), 34_200)),
            ),
            entry(3, PRINCIPAL, 0, d(2027, 1, 15), Out, 100_000, None),
            entry(
                4,
                DEBIT,
                0,
                d(2027, 1, 8),
                Out,
                30_000,
                Some((d(2027, 1, 8), 30_000)),
            ),
            entry(
                5,
                DEBIT,
                0,
                d(2027, 1, 9),
                Out,
                15_000,
                Some((d(2027, 1, 9), 15_000)),
            ),
            entry(
                6,
                FUEL,
                0,
                d(2027, 1, 12),
                Out,
                70_000,
                Some((d(2027, 1, 12), 70_000)),
            ),
            credit,
            parcel,
        ],
        transfers: vec![
            Transfer::new(
                TransferId::from_u128(1),
                0,
                d(2027, 1, 6),
                RESERVE,
                CHECKING,
                reais(200_000),
            )
            .unwrap(),
        ],
        adjustments: vec![
            Adjustment::new(
                AdjustmentId::from_u128(1),
                0,
                d(2027, 1, 27),
                CHECKING,
                reais(-1_250),
                "Tarifa",
            )
            .unwrap(),
        ],
        budgets: vec![Budget::new(DEBIT, d(2027, 1, 28), reais(50_000)).unwrap()],
        statements: vec![
            Statement::new(STATEMENT_FEB, CARD, 1, d(2027, 1, 20), d(2027, 2, 5)).unwrap(),
        ],
    }
}
