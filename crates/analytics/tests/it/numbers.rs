use oeconomicae_analytics::*;
use oeconomicae_model::*;

use crate::household::*;

fn find<T>(items: &[T], key: impl Fn(&T) -> bool) -> &T {
    items.iter().find(|i| key(i)).unwrap()
}

#[test]
fn cycle_totals_match_the_hand_computed_spreadsheet() {
    let year = year();
    let data = data();
    let records = data.records();

    let first = cycle_totals(&year, &records, CHECKING, 0).unwrap();
    assert_eq!(first.carried_planned, reais(150_000));
    assert_eq!(first.carried_actual, reais(150_000));
    assert_eq!(first.principal_planned.inflow, reais(500_000));
    assert_eq!(first.principal_planned.outflow, reais(134_200));
    assert_eq!(first.principal_actual.outflow, reais(34_200));
    assert_eq!(first.transfers.inflow, reais(200_000));
    assert_eq!(first.adjustments, reais(-1_250));
    let subsheet = |t: &CycleTotals, s| *find(&t.subsheets, |x| x.section == s);
    assert_eq!(subsheet(&first, DEBIT).planned, reais(45_000));
    assert_eq!(subsheet(&first, FUEL).actual, reais(70_000));
    // Card purchases of cycle 0 count in cycle 1, when their statement is paid.
    assert_eq!(subsheet(&first, CREDIT).planned, reais(0));
    let reserve = |t: &CycleTotals, s| find(&t.reserves, |x| x.section == s).amount;
    assert_eq!(reserve(&first, DEBIT), reais(35_000));
    assert_eq!(reserve(&first, CREDIT), reais(120_000));
    assert_eq!(reserve(&first, FUEL), reais(0)); // overspent: the reserve stops at zero
    // 1.500 + 5.000 − 1.342 + 2.000 − (450 + 700) − (350 + 1.200 + 0)
    assert_eq!(first.closing_planned, reais(445_800));
    // 1.500 + 5.000 − 342 + 2.000 − (450 + 700) − 12,50
    assert_eq!(first.closing_actual, reais(699_550));

    let second = cycle_totals(&year, &records, CHECKING, 1).unwrap();
    assert_eq!(second.carried_planned, first.closing_planned);
    assert_eq!(second.carried_actual, first.closing_actual);
    assert_eq!(subsheet(&second, CREDIT).actual, reais(25_000));
    assert_eq!(subsheet(&second, INSTALLMENTS).actual, reais(7_000));
    assert_eq!(reserve(&second, DEBIT), reais(50_000)); // per-cycle override
    assert_eq!(reserve(&second, CREDIT), reais(95_000));
    // 4.458 − 320 − (500 + 950 + 600)
    assert_eq!(second.closing_planned, reais(208_800));
    assert_eq!(second.closing_actual, reais(667_550));
}

#[test]
fn the_actual_closing_matches_the_computed_balance() {
    let year = year();
    let data = data();
    let records = data.records();
    for (cycle, end) in [(0, d(2027, 1, 27)), (1, d(2027, 2, 24))] {
        let totals = cycle_totals(&year, &records, CHECKING, cycle).unwrap();
        assert_eq!(
            totals.closing_actual,
            balance(&year, &records, CHECKING, end).unwrap()
        );
    }
}

#[test]
fn planned_amounts_never_change_a_balance() {
    let year = year();
    let mut data = data();
    let before = balance(&year, &data.records(), CHECKING, d(2027, 3, 26)).unwrap();
    data.entries.push(
        Entry::planned(
            EntryId::from_u128(99),
            PRINCIPAL,
            d(2027, 2, 1),
            "Previsto",
            Flow::Out,
            reais(999_999),
        )
        .unwrap(),
    );
    assert_eq!(
        balance(&year, &data.records(), CHECKING, d(2027, 3, 26)).unwrap(),
        before
    );
    // Card purchases do not count before their statement is paid.
    assert_eq!(
        balance(&year, &data.records(), CHECKING, d(2027, 2, 4)).unwrap(),
        reais(699_550)
    );
    assert_eq!(
        balance(&year, &data.records(), CARD, d(2027, 3, 26)).unwrap(),
        reais(0)
    );
}

#[test]
fn a_transfer_keeps_the_total_across_accounts() {
    let year = year();
    let data = data();
    let mut without = data.records();
    without.transfers = &[];
    let total = |records: &Records<'_>| {
        [CHECKING, RESERVE]
            .iter()
            .map(|a| balance(&year, records, *a, d(2027, 1, 27)).unwrap().minor())
            .sum::<i128>()
    };
    assert_eq!(total(&data.records()), total(&without));
    assert_eq!(
        balance(&year, &data.records(), RESERVE, d(2027, 1, 27)).unwrap(),
        reais(800_000)
    );
}

#[test]
fn card_purchases_count_against_the_open_statement_budget() {
    let year = year();
    let data = data();
    let records = data.records();
    assert_eq!(budget_cycle_for(&year, CREDIT, d(2027, 1, 20)), Ok(Some(1)));
    assert_eq!(budget_cycle_for(&year, DEBIT, d(2027, 1, 20)), Ok(Some(0)));
    // A purchase in the last cycle belongs to next year's first statement.
    assert_eq!(budget_cycle_for(&year, CREDIT, d(2027, 3, 1)), Ok(None));
    // A purchase from the lead-in before the year belongs to its first statement.
    assert_eq!(
        budget_cycle_for(&year, CREDIT, d(2026, 12, 20)),
        Ok(Some(0))
    );
    assert_eq!(
        budget_cycle_for(&year, CREDIT, d(2026, 10, 24)),
        Ok(Some(0))
    );
    assert_eq!(budget_cycle_for(&year, CREDIT, d(2026, 10, 23)), Ok(None));
    assert_eq!(budget_cycle_for(&year, DEBIT, d(2026, 12, 20)), Ok(None));

    let status = budget_status(&year, &records, CREDIT, 1).unwrap().unwrap();
    assert_eq!(status.spent, reais(25_000));
    assert_eq!(status.remaining, reais(95_000));

    let fuel = budget_status(&year, &records, FUEL, 0).unwrap().unwrap();
    assert_eq!(fuel.remaining, reais(-10_000));
    assert_eq!(fuel.reserve, reais(0));
    assert_eq!(budget_status(&year, &records, INSTALLMENTS, 1), Ok(None));
}

#[test]
fn bad_references_return_errors() {
    let year = year();
    let mut data = data();
    assert_eq!(
        cycle_totals(&year, &data.records(), CHECKING, 3),
        Err(AnalyticsError::CycleOutOfRange(3))
    );
    assert_eq!(
        cycle_totals(&year, &data.records(), CHECKING, usize::MAX),
        Err(AnalyticsError::CycleOutOfRange(usize::MAX))
    );
    let nobody = AccountId::from_u128(99);
    assert_eq!(
        balance(&year, &data.records(), nobody, d(2027, 1, 1)),
        Err(AnalyticsError::UnknownAccount(nobody))
    );
    let lost = StatementId::from_u128(77);
    data.entries[6].statement = Some(lost);
    assert_eq!(
        cycle_totals(&year, &data.records(), CHECKING, 1),
        Err(AnalyticsError::UnknownStatement(lost))
    );
}
