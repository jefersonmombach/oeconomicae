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
    // Card purchases made in cycle 0 were recorded in cycle 1, whose statement pays them.
    assert_eq!(subsheet(&first, CREDIT).planned, reais(0));
    let reserve = |t: &CycleTotals, s| find(&t.reserves, |x| x.section == s).amount;
    assert_eq!(reserve(&first, DEBIT), reais(35_000));
    assert_eq!(reserve(&first, CREDIT), reais(120_000));
    assert_eq!(reserve(&first, FUEL), reais(0)); // overspent: the reserve stops at zero
    // The Total row: 1.500 carried + 5.000 + 2.000 in; 1.342 + (450 + 700) + (350 + 1.200 + 0) out.
    assert_eq!(first.total_planned.inflow, reais(850_000));
    assert_eq!(first.total_planned.outflow, reais(404_200));
    // 1.500 carried + 5.000 + 2.000 in; 342 + (450 + 700) + 12,50 out.
    assert_eq!(first.total_actual.inflow, reais(850_000));
    assert_eq!(first.total_actual.outflow, reais(150_450));
    // 1.500 + 5.000 − 1.342 + 2.000 − (450 + 700) − (350 + 1.200 + 0)
    assert_eq!(first.closing_planned, reais(445_800));
    // 1.500 + 5.000 − 342 + 2.000 − (450 + 700) − 12,50
    assert_eq!(first.closing_actual, reais(699_550));

    let second = cycle_totals(&year, &records, CHECKING, 1).unwrap();
    assert_eq!(second.carried_planned, first.closing_planned);
    assert_eq!(second.carried_actual, first.closing_actual);
    // Nothing else comes in: the Total's inflow is what the first cycle left.
    assert_eq!(second.total_planned.inflow, first.closing_planned);
    assert_eq!(second.total_actual.inflow, first.closing_actual);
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
    for cycle in [0, 1] {
        let totals = cycle_totals(&year, &records, CHECKING, cycle).unwrap();
        assert_eq!(
            totals.closing_actual,
            balance(&year, &records, CHECKING, cycle).unwrap()
        );
    }
}

#[test]
fn planned_amounts_never_change_a_balance() {
    let year = year();
    let mut data = data();
    let before = balance(&year, &data.records(), CHECKING, usize::MAX).unwrap();
    data.entries.push(
        Entry::planned(
            EntryId::from_u128(99),
            PRINCIPAL,
            1,
            d(2027, 2, 1),
            "Previsto",
            Flow::Out,
            reais(999_999),
        )
        .unwrap(),
    );
    assert_eq!(
        balance(&year, &data.records(), CHECKING, usize::MAX).unwrap(),
        before
    );
    // Card purchases count in the cycle of the statement that pays them.
    assert_eq!(
        balance(&year, &data.records(), CHECKING, 0).unwrap(),
        reais(699_550)
    );
    assert_eq!(
        balance(&year, &data.records(), CARD, usize::MAX).unwrap(),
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
            .map(|a| balance(&year, records, *a, 0).unwrap().minor())
            .sum::<i128>()
    };
    assert_eq!(total(&data.records()), total(&without));
    assert_eq!(
        balance(&year, &data.records(), RESERVE, 0).unwrap(),
        reais(800_000)
    );
}

#[test]
fn card_purchases_count_against_their_cycles_budget() {
    let year = year();
    let data = data();
    let records = data.records();
    let status = budget_status(&year, &records, CREDIT, 1).unwrap().unwrap();
    assert_eq!(status.spent, reais(25_000));
    assert_eq!(status.remaining, reais(95_000));
    let first = budget_status(&year, &records, CREDIT, 0).unwrap().unwrap();
    assert_eq!(first.spent, reais(0));

    let fuel = budget_status(&year, &records, FUEL, 0).unwrap().unwrap();
    assert_eq!(fuel.remaining, reais(-10_000));
    assert_eq!(fuel.reserve, reais(0));
    assert_eq!(budget_status(&year, &records, INSTALLMENTS, 1), Ok(None));
}

#[test]
fn a_record_counts_in_its_cycle_whatever_its_date() {
    let year = year();
    let mut data = data();
    // Dated in cycle 1's days, and outside the year, but recorded in cycle 0.
    let mut late = Entry::planned(
        EntryId::from_u128(98),
        DEBIT,
        0,
        d(2027, 2, 10),
        "Padaria",
        Flow::Out,
        reais(5_000),
    )
    .unwrap();
    late.settle(d(2027, 2, 10), reais(5_000)).unwrap();
    let mut outside = late.clone();
    outside.id = EntryId::from_u128(97);
    outside.date = d(2026, 6, 1);
    data.entries.extend([late, outside]);
    data.transfers.push(
        Transfer::new(
            TransferId::from_u128(9),
            0,
            d(2027, 3, 1),
            CHECKING,
            RESERVE,
            reais(1_000),
        )
        .unwrap(),
    );
    let records = data.records();
    let first = cycle_totals(&year, &records, CHECKING, 0).unwrap();
    let debit = find(&first.subsheets, |x| x.section == DEBIT).actual;
    assert_eq!(debit, reais(55_000));
    assert_eq!(first.transfers.outflow, reais(1_000));
    // 6.995,50 − 2 × 50,00 − 10,00
    assert_eq!(first.closing_actual, reais(688_550));
    assert_eq!(balance(&year, &records, CHECKING, 0), Ok(reais(688_550)));
    let second = cycle_totals(&year, &records, CHECKING, 1).unwrap();
    assert_eq!(
        find(&second.subsheets, |x| x.section == DEBIT).actual,
        reais(0)
    );
}

#[test]
fn bad_references_return_errors() {
    let year = year();
    let data = data();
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
        balance(&year, &data.records(), nobody, 0),
        Err(AnalyticsError::UnknownAccount(nobody))
    );
}
