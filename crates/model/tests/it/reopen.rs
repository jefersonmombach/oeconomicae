//! Reopening an operating year to adjust its configuration (`docs/sheets/gemini.md` §5,
//! 2026-12-05).

use oeconomicae_model::*;
use oeconomicae_time::{Cycle, FiscalYear};

use crate::fixture::*;

#[test]
fn a_year_reopens_until_its_last_cycle_ends() {
    // Its last cycle ends on 26-Mar-2027.
    let mut year = operating_year();
    assert_eq!(
        year.reopen(d(2027, 3, 27)),
        Err(ModelError::YearOver(d(2027, 3, 26)))
    );
    assert_eq!(year.state(), YearState::Operating);
    // Before it starts too: the year 2027 can be adjusted in 2026.
    year.reopen(d(2026, 12, 1)).unwrap();
    assert_eq!(year.state(), YearState::Reopened);
    let mut year = operating_year();
    year.reopen(d(2027, 3, 26)).unwrap();
    assert_eq!(year.state(), YearState::Reopened);
    // Nothing is recorded until it resumes.
    let entry = Entry::planned(
        EntryId::from_u128(1),
        PRINCIPAL,
        0,
        d(2027, 1, 5),
        "Luz",
        Flow::Out,
        reais(100),
    )
    .unwrap();
    assert!(matches!(
        year.check_entry(&entry),
        Err(ModelError::WrongYearState { .. })
    ));
    assert!(matches!(
        year.reopen(d(2027, 3, 1)),
        Err(ModelError::WrongYearState { .. })
    ));
}

#[test]
fn a_reopened_year_resumes_only_with_a_complete_configuration() {
    let mut year = operating_year();
    year.reopen(d(2027, 1, 10)).unwrap();
    year.config_mut().unwrap().sections.clear();
    assert_eq!(year.resume(), Err(ModelError::NoSections));
    assert_eq!(year.state(), YearState::Reopened);

    let mut year = operating_year();
    year.reopen(d(2027, 1, 10)).unwrap();
    year.config_mut().unwrap().sections[0].name = "Contas fixas".to_string();
    year.resume().unwrap();
    assert_eq!(year.state(), YearState::Operating);
    assert!(year.config_mut().is_err());
}

#[test]
fn a_reopened_year_moves_its_cycles_dates_and_adds_after_the_last() {
    let mut year = operating_year();
    year.reopen(d(2027, 1, 10)).unwrap();
    let mut cycles = calendar_2027().cycles().to_vec();
    cycles.push(Cycle::new(d(2027, 3, 27), d(2027, 4, 26)).unwrap());
    year.set_calendar(FiscalYear::new(2027, cycles.clone()).unwrap())
        .unwrap();
    assert_eq!(year.calendar().cycles().len(), 4);

    // The day between two cycles moves.
    let mut moved = cycles.clone();
    moved[0] = Cycle::new(d(2026, 12, 24), d(2027, 1, 26)).unwrap();
    moved[1] = Cycle::new(d(2027, 1, 27), d(2027, 2, 24)).unwrap();
    year.set_calendar(FiscalYear::new(2027, moved.clone()).unwrap())
        .unwrap();
    assert_eq!(year.calendar().cycles(), &moved[..]);
    // So does the end of the last, later.
    moved[3] = Cycle::new(d(2027, 3, 27), d(2027, 4, 30)).unwrap();
    year.set_calendar(FiscalYear::new(2027, moved.clone()).unwrap())
        .unwrap();

    // Or earlier: records keep their cycle whatever its dates (decided on 2026-12-06).
    moved[3] = Cycle::new(d(2027, 3, 27), d(2027, 4, 20)).unwrap();
    year.set_calendar(FiscalYear::new(2027, moved.clone()).unwrap())
        .unwrap();
    assert_eq!(year.calendar().end(), Some(d(2027, 4, 20)));

    // The year does not start on another day (it follows the year before) or lose a cycle.
    let mut later_start = moved.clone();
    later_start[0] = Cycle::new(d(2026, 12, 25), d(2027, 1, 26)).unwrap();
    let mut fewer = moved;
    fewer[2] = Cycle::new(d(2027, 2, 25), d(2027, 4, 20)).unwrap();
    fewer.pop();
    for cycles in [later_start, fewer] {
        assert_eq!(
            year.set_calendar(FiscalYear::new(2027, cycles).unwrap()),
            Err(ModelError::CyclesFrozen)
        );
    }
}

fn in_use_by_one_debit_entry() -> InUse {
    let entry = Entry::planned(
        EntryId::from_u128(1),
        DEBIT,
        0,
        d(2027, 1, 5),
        "Mercado",
        Flow::Out,
        reais(100),
    )
    .unwrap();
    InUse::collect(&spreadsheet_config(), &[entry], &[], &[], &[], &[], &[])
}

#[test]
fn what_records_use_keeps_its_behaviour() {
    let used = in_use_by_one_debit_entry();
    assert!(used.section(DEBIT));
    assert!(used.account(CHECKING));
    assert!(!used.section(FUEL));
    assert!(!used.account(RESERVE));

    let before = spreadsheet_config();
    let change = |edit: fn(&mut Configuration)| {
        let mut after = before.clone();
        edit(&mut after);
        used.check_change(&before, &after, |_| false)
    };
    // Names, order and display are free.
    assert_eq!(
        change(|c| {
            c.sections[1].name = "Mercado".to_string();
            c.sections[1].order = 9;
            c.sections[1].display = SectionDisplay::PrincipalRows;
            c.accounts[0].name = "Banco".to_string();
        }),
        Ok(())
    );
    // Behaviour of what is in use is not.
    assert_eq!(
        change(|c| c.sections[1].budget = Some(reais(1))),
        Err(ModelError::SectionInUse(DEBIT))
    );
    assert_eq!(
        change(|c| c.sections[1].direction = Direction::Both),
        Err(ModelError::SectionInUse(DEBIT))
    );
    assert_eq!(
        change(|c| c.sections.retain(|s| s.id != DEBIT)),
        Err(ModelError::SectionInUse(DEBIT))
    );
    assert_eq!(
        change(|c| c.accounts[0].opening_balance = reais(1)),
        Err(ModelError::AccountInUse(CHECKING))
    );
    // What nothing uses yet can change, and new items can be added.
    assert_eq!(
        change(|c| {
            c.sections[4].budget = None;
            c.accounts[2].opening_balance = reais(5);
            c.templates.clear();
        }),
        Ok(())
    );
}

#[test]
fn an_account_in_use_changes_its_opening_balance_only_where_it_is_free() {
    let used = in_use_by_one_debit_entry();
    let before = spreadsheet_config();
    let mut after = before.clone();
    after.accounts[0].opening_balance = reais(1);
    assert_eq!(
        used.check_change(&before, &after, |id| id == CHECKING),
        Ok(())
    );
    assert_eq!(
        used.check_change(&before, &after, |id| id != CHECKING),
        Err(ModelError::AccountInUse(CHECKING))
    );
    // Free opening balance or not, its kind stays.
    after.accounts[0].kind = before.accounts[1].kind;
    assert!(after.accounts[0].kind != before.accounts[0].kind);
    assert_eq!(
        used.check_change(&before, &after, |_| true),
        Err(ModelError::AccountInUse(CHECKING))
    );
}

#[test]
fn a_card_purchase_uses_the_card_and_the_account_paying_it() {
    let entry = Entry::planned(
        EntryId::from_u128(2),
        CREDIT,
        0,
        d(2027, 1, 5),
        "Farmácia",
        Flow::Out,
        reais(100),
    )
    .unwrap();
    let transfer = Transfer::new(
        TransferId::from_u128(3),
        0,
        d(2027, 1, 6),
        CHECKING,
        RESERVE,
        reais(100),
    )
    .unwrap();
    let used = InUse::collect(
        &spreadsheet_config(),
        &[entry],
        &[transfer],
        &[],
        &[],
        &[],
        &[],
    );
    assert!(used.account(CARD) && used.account(CHECKING) && used.account(RESERVE));
    assert!(used.section(CREDIT) && !used.section(INSTALLMENTS));
}
