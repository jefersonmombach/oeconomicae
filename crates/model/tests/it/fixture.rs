//! A synthetic household configured like the spreadsheet (`docs/sheets/gemini.md` §2.2). All
//! names and amounts are made up.

use oeconomicae_model::*;
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};

pub fn brl() -> CurrencyCode {
    CurrencyCode::new("BRL", 2).unwrap()
}

pub fn reais(minor: i128) -> Money {
    Money::new(minor, brl())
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

pub fn calendar_2027() -> FiscalYear {
    FiscalYear::new(
        2027,
        vec![
            Cycle::new(d(2026, 12, 24), d(2027, 1, 27)).unwrap(),
            Cycle::new(d(2027, 1, 28), d(2027, 2, 24)).unwrap(),
            Cycle::new(d(2027, 2, 25), d(2027, 3, 26)).unwrap(),
        ],
    )
    .unwrap()
}

pub fn calendar_2028() -> FiscalYear {
    FiscalYear::new(
        2028,
        vec![Cycle::new(d(2027, 3, 27), d(2027, 4, 28)).unwrap()],
    )
    .unwrap()
}

fn section(
    id: SectionId,
    name: &str,
    order: u16,
    display: SectionDisplay,
    means: AccountId,
    settlement: Settlement,
) -> Section {
    Section {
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
        budget: None,
        installments_allowed: false,
    }
}

pub fn spreadsheet_config() -> Configuration {
    use SectionDisplay::*;
    use Settlement::*;
    Configuration {
        currency: brl(),
        accounts: vec![
            MoneyAccount {
                id: CHECKING,
                name: "Conta corrente".to_string(),
                kind: AccountKind::Checking,
                opening_balance: reais(150_000),
            },
            MoneyAccount {
                id: CARD,
                name: "Cartão".to_string(),
                kind: AccountKind::Card {
                    closing_day: 20,
                    due_day: 28,
                    paid_from: CHECKING,
                },
                opening_balance: reais(0),
            },
            MoneyAccount {
                id: RESERVE,
                name: "Fundo de Reserva".to_string(),
                kind: AccountKind::Checking,
                opening_balance: reais(1_000_000),
            },
        ],
        sections: vec![
            section(
                PRINCIPAL,
                "Principal",
                0,
                PrincipalRows,
                CHECKING,
                OnExecute,
            ),
            Section {
                budget: Some(reais(80_000)),
                ..section(DEBIT, "Dia-a-Dia Débito", 1, Subsheet, CHECKING, Immediate)
            },
            Section {
                budget: Some(reais(120_000)),
                ..section(
                    CREDIT,
                    "Dia-a-Dia Crédito",
                    2,
                    Subsheet,
                    CARD,
                    OnStatementPayment,
                )
            },
            Section {
                installments_allowed: true,
                ..section(
                    INSTALLMENTS,
                    "Parceladas",
                    3,
                    Subsheet,
                    CARD,
                    OnStatementPayment,
                )
            },
            Section {
                budget: Some(reais(60_000)),
                ..section(FUEL, "Combustível", 4, Subsheet, CHECKING, Immediate)
            },
        ],
        templates: vec![RecurringTemplate {
            id: TemplateId::from_u128(100),
            section: PRINCIPAL,
            description: "Luz".to_string(),
            flow: Flow::Out,
            estimated: reais(40_000),
        }],
    }
}

pub fn operating_year() -> FiscalYearBook {
    let mut year = FiscalYearBook::configuring(
        HouseholdId::from_u128(1),
        calendar_2027(),
        spreadsheet_config(),
    );
    year.start().unwrap();
    year
}
