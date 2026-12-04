//! Reports by section and item, and balances per cycle, checked against `household.rs` by hand.

use oeconomicae_analytics::*;
use oeconomicae_model::*;

use crate::household::*;

fn column(inflow: i128, outflow: i128) -> Column {
    Column {
        inflow: reais(inflow),
        outflow: reais(outflow),
    }
}

fn totals(planned: (i128, i128), actual: (i128, i128)) -> Totals {
    Totals {
        planned: column(planned.0, planned.1),
        actual: column(actual.0, actual.1),
    }
}

fn section(report: &Report, id: SectionId) -> &SectionReport {
    report.sections.iter().find(|s| s.section == id).unwrap()
}

/// The fixture's records, with descriptions to group by.
fn described() -> Data {
    let mut data = data();
    for (entry, description) in data.entries.iter_mut().zip([
        "Salário", "Luz", "Escola", "Mercado", " mercado", "Posto", "Loja", "Sofá",
    ]) {
        entry.description = description.to_string();
    }
    data
}

#[test]
fn a_cycle_reports_its_sections_as_inflows_and_outflows() {
    let year = year();
    let data = described();
    let report = report(&year, &data.records(), Period::Cycle(0)).unwrap();

    // Principal: salary settled, light settled, school still planned.
    let principal = section(&report, PRINCIPAL);
    assert_eq!(
        principal.totals,
        totals((500_000, 134_200), (500_000, 34_200))
    );
    let names: Vec<_> = principal
        .items
        .iter()
        .map(|i| i.description.as_str())
        .collect();
    assert_eq!(names, ["Escola", "Luz", "Salário"]);
    assert_eq!(principal.items[0].totals, totals((0, 100_000), (0, 0)));
    // Two spellings of one item are one line, named by the first.
    let debit = section(&report, DEBIT);
    assert_eq!(debit.items.len(), 1);
    assert_eq!(debit.items[0].description, "Mercado");
    assert_eq!(debit.items[0].totals, totals((0, 45_000), (0, 45_000)));
    // Card purchases of cycle 0 are paid, and counted, in cycle 1.
    assert!(section(&report, CREDIT).items.is_empty());
    assert_eq!(
        report.totals,
        totals((500_000, 249_200), (500_000, 149_200))
    );

    // The same numbers as the cycle view.
    let cycle = cycle_totals(&year, &data.records(), CHECKING, 0).unwrap();
    assert_eq!(principal.totals.planned, cycle.principal_planned);
    assert_eq!(principal.totals.actual, cycle.principal_actual);
}

#[test]
fn the_year_adds_up_its_cycles() {
    let year = year();
    let data = described();
    let records = data.records();
    let second = report(&year, &records, Period::Cycle(1)).unwrap();
    assert_eq!(
        section(&second, CREDIT).totals,
        totals((0, 25_000), (0, 25_000))
    );
    assert_eq!(section(&second, INSTALLMENTS).items[0].description, "Sofá");
    assert_eq!(second.totals, totals((0, 32_000), (0, 32_000)));

    let whole = report(&year, &records, Period::Year).unwrap();
    assert_eq!(whole.totals, totals((500_000, 281_200), (500_000, 181_200)));
    let order: Vec<_> = whole.sections.iter().map(|s| s.section).collect();
    assert_eq!(order, [PRINCIPAL, DEBIT, CREDIT, INSTALLMENTS, FUEL]);

    assert_eq!(
        report(&year, &records, Period::Cycle(3)),
        Err(AnalyticsError::CycleOutOfRange(3))
    );
}

#[test]
fn balances_are_listed_per_cycle_for_accounts_that_hold_money() {
    let year = year();
    let data = data();
    let history = balance_history(&year, &data.records()).unwrap();
    // The card holds no money: its purchases count in the checking account.
    let accounts: Vec<_> = history.iter().map(|h| h.account).collect();
    assert_eq!(accounts, [CHECKING, RESERVE]);
    let checking = &history[0];
    assert_eq!(checking.opening, reais(150_000));
    // The actual closing of each cycle of the cycle view.
    assert_eq!(
        checking.closing,
        [reais(699_550), reais(667_550), reais(667_550)]
    );
    assert_eq!(
        history[1].closing,
        [reais(800_000), reais(800_000), reais(800_000)]
    );
}
