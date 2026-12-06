use oeconomicae_model::*;

use crate::fixture::*;

fn entry(section: SectionId, flow: Flow, minor: i128) -> Entry {
    Entry::planned(
        EntryId::from_u128(1),
        section,
        0,
        d(2027, 1, 10),
        "Item",
        flow,
        reais(minor),
    )
    .unwrap()
}

#[test]
fn entries_are_checked_against_the_configuration() {
    let year = operating_year();
    assert_eq!(
        year.check_entry(&entry(PRINCIPAL, Flow::Out, 34_200)),
        Ok(())
    );
    assert_eq!(
        year.check_entry(&entry(PRINCIPAL, Flow::In, 500_000)),
        Ok(())
    );

    assert_eq!(
        year.check_entry(&entry(DEBIT, Flow::In, 100)),
        Err(ModelError::FlowNotAllowed(DEBIT))
    );
    assert_eq!(
        year.check_entry(&entry(SectionId::from_u128(99), Flow::Out, 100)),
        Err(ModelError::UnknownSection(SectionId::from_u128(99)))
    );

    // An entry belongs to the cycle it is recorded in: its date may be any day, even outside
    // the year, but its cycle is one of the year's.
    for date in [d(2027, 3, 27), d(2026, 10, 1), d(2030, 1, 1)] {
        let mut any_date = entry(DEBIT, Flow::Out, 100);
        any_date.date = date;
        assert_eq!(year.check_entry(&any_date), Ok(()));
    }
    let mut last = entry(DEBIT, Flow::Out, 100);
    last.cycle = 2;
    assert_eq!(year.check_entry(&last), Ok(()));
    last.cycle = 3;
    assert_eq!(year.check_entry(&last), Err(ModelError::UnknownCycle(3)));

    let mut with_statement = entry(DEBIT, Flow::Out, 100);
    with_statement.statement = Some(StatementId::from_u128(1));
    assert_eq!(
        year.check_entry(&with_statement),
        Err(ModelError::StatementOnNonCardSection(DEBIT))
    );

    let parcel = (
        InstallmentPlanId::from_u128(1),
        Installment::new(1, 10).unwrap(),
    );
    let mut credit_parcel = entry(CREDIT, Flow::Out, 7_000);
    credit_parcel.installment = Some(parcel);
    assert_eq!(
        year.check_entry(&credit_parcel),
        Err(ModelError::InstallmentsNotAllowed(CREDIT))
    );
    let mut installment = entry(INSTALLMENTS, Flow::Out, 7_000);
    installment.installment = Some(parcel);
    installment.statement = Some(StatementId::from_u128(1));
    assert_eq!(year.check_entry(&installment), Ok(()));
}

#[test]
fn nothing_is_recorded_while_the_year_is_configuring() {
    let year = FiscalYearBook::configuring(
        HouseholdId::from_u128(1),
        calendar_2027(),
        spreadsheet_config(),
    );
    assert!(matches!(
        year.check_entry(&entry(PRINCIPAL, Flow::Out, 100)),
        Err(ModelError::WrongYearState { .. })
    ));
}

#[test]
fn an_entry_settles_once_and_its_sign_follows_the_flow() {
    let mut light = entry(PRINCIPAL, Flow::Out, 40_000);
    assert_eq!(light.signed_settled(), Ok(None));
    light.settle(d(2027, 1, 15), reais(34_200)).unwrap();
    assert_eq!(light.signed_settled(), Ok(Some(reais(-34_200))));
    assert_eq!(
        light.settle(d(2027, 1, 16), reais(1)),
        Err(ModelError::AlreadySettled(light.id))
    );
    // Unticking "Executado" makes it planned again, and it can be settled anew.
    light.unsettle();
    assert_eq!(light.settled(), None);
    assert_eq!(light.signed_settled(), Ok(None));
    light.settle(d(2027, 1, 16), reais(34_500)).unwrap();
    assert_eq!(light.signed_settled(), Ok(Some(reais(-34_500))));

    let mut salary = entry(PRINCIPAL, Flow::In, 500_000);
    salary.settle(d(2027, 1, 5), reais(500_000)).unwrap();
    assert_eq!(salary.signed_settled(), Ok(Some(reais(500_000))));

    let mut negative = entry(PRINCIPAL, Flow::Out, 1);
    assert_eq!(
        negative.settle(d(2027, 1, 5), reais(-1)),
        Err(ModelError::Negative("settled amount"))
    );
    assert!(
        Entry::planned(
            EntryId::from_u128(2),
            DEBIT,
            0,
            d(2027, 1, 1),
            "x",
            Flow::Out,
            reais(-5)
        )
        .is_err()
    );
    assert!(
        Entry::planned(
            EntryId::from_u128(2),
            DEBIT,
            0,
            d(2027, 1, 1),
            " ",
            Flow::Out,
            reais(5)
        )
        .is_err()
    );
}

#[test]
fn a_transfer_needs_two_accounts_and_a_positive_amount() {
    let year = operating_year();
    let withdrawal = Transfer::new(
        TransferId::from_u128(1),
        0,
        d(2027, 1, 5),
        RESERVE,
        CHECKING,
        reais(200_000),
    )
    .unwrap();
    assert_eq!(year.check_transfer(&withdrawal), Ok(()));

    let new = |from, to, minor| {
        Transfer::new(
            TransferId::from_u128(1),
            0,
            d(2027, 1, 5),
            from,
            to,
            reais(minor),
        )
    };
    assert_eq!(
        new(CHECKING, CHECKING, 100),
        Err(ModelError::SameAccountTransfer(CHECKING))
    );
    assert_eq!(
        new(RESERVE, CHECKING, 0),
        Err(ModelError::NotPositive("transfer amount"))
    );
    assert_eq!(
        new(RESERVE, CHECKING, -1),
        Err(ModelError::NotPositive("transfer amount"))
    );
    let unknown = new(AccountId::from_u128(99), CHECKING, 100).unwrap();
    assert_eq!(
        year.check_transfer(&unknown),
        Err(ModelError::UnknownAccount(AccountId::from_u128(99)))
    );
    let in_no_cycle = Transfer::new(
        TransferId::from_u128(2),
        3,
        d(2027, 1, 5),
        CHECKING,
        RESERVE,
        reais(100),
    )
    .unwrap();
    assert_eq!(
        year.check_transfer(&in_no_cycle),
        Err(ModelError::UnknownCycle(3))
    );
}

#[test]
fn installment_parcels_sum_to_the_total_with_leftover_centavos_first() {
    let plan = |minor, count| {
        InstallmentPlan::new(
            InstallmentPlanId::from_u128(1),
            INSTALLMENTS,
            d(2027, 1, 10),
            "Compra",
            reais(minor),
            count,
        )
    };
    let even: Vec<_> = plan(70_000, 10).unwrap().parcels().unwrap();
    assert_eq!(even.len(), 10);
    assert!(even.iter().all(|(_, amount)| *amount == reais(7_000)));
    assert_eq!(even[0].0, Installment::new(1, 10).unwrap());
    assert_eq!(even[9].0, Installment::new(10, 10).unwrap());

    let uneven = plan(70_001, 3).unwrap().parcels().unwrap();
    let amounts: Vec<i128> = uneven.iter().map(|(_, m)| m.minor()).collect();
    assert_eq!(amounts, vec![23_335, 23_333, 23_333]);
    assert_eq!(amounts.iter().sum::<i128>(), 70_001);

    assert_eq!(plan(70_000, 1), Err(ModelError::InstallmentCount(1)));
    assert_eq!(
        plan(70_000, InstallmentPlan::MAX_COUNT + 1),
        Err(ModelError::InstallmentCount(InstallmentPlan::MAX_COUNT + 1))
    );
    assert_eq!(
        plan(0, 2),
        Err(ModelError::NotPositive("installment total"))
    );
    assert!(Installment::new(0, 3).is_err());
    assert!(Installment::new(4, 3).is_err());
}

#[test]
fn statements_and_adjustments_keep_their_rules() {
    let mut statement = Statement::new(
        StatementId::from_u128(1),
        CARD,
        0,
        d(2027, 1, 20),
        d(2027, 1, 28),
    )
    .unwrap();
    statement.pay(d(2027, 1, 28), reais(98_765)).unwrap();
    assert_eq!(
        statement.pay(d(2027, 1, 29), reais(1)),
        Err(ModelError::StatementAlreadyPaid(statement.id()))
    );
    assert!(matches!(
        Statement::new(
            StatementId::from_u128(2),
            CARD,
            0,
            d(2027, 1, 28),
            d(2027, 1, 20)
        ),
        Err(ModelError::DueBeforeClosing { .. })
    ));

    let adjustment = |minor, reason: &str| {
        Adjustment::new(
            AdjustmentId::from_u128(1),
            0,
            d(2027, 1, 27),
            CHECKING,
            reais(minor),
            reason,
        )
    };
    assert!(adjustment(-1_250, "Tarifa não lançada").is_ok());
    assert_eq!(adjustment(0, "x"), Err(ModelError::ZeroAdjustment));
    assert_eq!(
        adjustment(100, " "),
        Err(ModelError::Empty("adjustment reason"))
    );
    assert!(Budget::new(DEBIT, d(2026, 12, 24), reais(-1)).is_err());
}
