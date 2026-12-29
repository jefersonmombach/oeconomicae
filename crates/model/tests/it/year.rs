use oeconomicae_model::*;
use oeconomicae_money::{CurrencyCode, Money};

use crate::fixture::*;

fn config_error(change: impl FnOnce(&mut Configuration)) -> ModelError {
    let mut config = spreadsheet_config();
    change(&mut config);
    config.validate().unwrap_err()
}

#[test]
fn the_spreadsheet_configuration_is_valid() {
    assert_eq!(spreadsheet_config().validate(), Ok(()));
}

#[test]
fn section_attribute_combinations_are_validated() {
    fn section(config: &mut Configuration, id: SectionId) -> &mut Section {
        config.sections.iter_mut().find(|s| s.id == id).unwrap()
    }
    assert_eq!(
        config_error(|c| section(c, DEBIT).settlement = Settlement::OnStatementPayment),
        ModelError::SettlementNeedsCard(DEBIT)
    );
    assert_eq!(
        config_error(|c| section(c, CREDIT).settlement = Settlement::Immediate),
        ModelError::SettlementNeedsChecking(CREDIT)
    );
    assert_eq!(
        config_error(|c| section(c, DEBIT).installments_allowed = true),
        ModelError::InstallmentsNeedCard(DEBIT)
    );
    assert_eq!(
        config_error(|c| section(c, DEBIT).means = AccountId::from_u128(99)),
        ModelError::UnknownAccount(AccountId::from_u128(99))
    );
    assert_eq!(
        config_error(|c| section(c, FUEL).budget = Some(reais(-1))),
        ModelError::Negative("budget")
    );
    assert!(matches!(
        config_error(
            |c| section(c, FUEL).budget = Some(Money::new(1, CurrencyCode::new("USD", 2).unwrap()))
        ),
        ModelError::Money(_)
    ));
    assert!(matches!(
        config_error(|c| section(c, FUEL).id = DEBIT),
        ModelError::DuplicateId(_)
    ));
    assert_eq!(
        config_error(|c| section(c, PRINCIPAL).name = "  ".to_string()),
        ModelError::Empty("section name")
    );
}

#[test]
fn an_incomplete_configuration_can_be_consistent_but_cannot_start() {
    let mut config = spreadsheet_config();
    config.sections.clear();
    config.templates.clear();
    assert_eq!(config.check_consistent(), Ok(()));
    assert_eq!(config.validate(), Err(ModelError::NoSections));

    let mut empty = spreadsheet_config();
    empty.sections.clear();
    empty.templates.clear();
    empty.accounts.clear();
    assert_eq!(empty.check_consistent(), Ok(()));
    assert_eq!(empty.validate(), Err(ModelError::NoCheckingAccount));

    // What a change could break is refused even while incomplete.
    let mut dangling = spreadsheet_config();
    dangling.accounts.retain(MoneyAccount::is_card);
    assert_eq!(
        dangling.check_consistent(),
        Err(ModelError::CardPaidFromNonChecking(CARD))
    );
}

#[test]
fn accounts_and_templates_are_validated() {
    assert_eq!(
        config_error(|c| c.accounts.retain(MoneyAccount::is_card)),
        ModelError::NoCheckingAccount
    );
    assert_eq!(config_error(|c| c.sections.clear()), ModelError::NoSections);
    assert_eq!(
        config_error(|c| c.accounts[1].kind = AccountKind::Card {
            closing_day: 0,
            due_day: 32,
            paid_from: CHECKING,
        }),
        ModelError::InvalidCardDays {
            closing_day: 0,
            due_day: 32
        }
    );
}

#[test]
fn a_card_is_paid_from_a_checking_account() {
    for payer in [CARD, AccountId::from_u128(99)] {
        assert_eq!(
            config_error(|c| c.accounts[1].kind = AccountKind::Card {
                closing_day: 20,
                due_day: 28,
                paid_from: payer,
            }),
            ModelError::CardPaidFromNonChecking(CARD)
        );
    }
    let config = spreadsheet_config();
    assert_eq!(config.settles_into(CREDIT), Ok(CHECKING));
    assert_eq!(config.settles_into(DEBIT), Ok(CHECKING));
    assert_eq!(
        config.settles_into(SectionId::from_u128(99)),
        Err(ModelError::UnknownSection(SectionId::from_u128(99)))
    );
}

#[test]
fn a_template_needs_a_flow_its_section_accepts() {
    assert_eq!(
        config_error(|c| {
            c.templates[0].section = DEBIT;
            c.templates[0].flow = Flow::In;
        }),
        ModelError::FlowNotAllowed(DEBIT)
    );
    assert_eq!(
        config_error(|c| c.templates[0].section = SectionId::from_u128(99)),
        ModelError::UnknownSection(SectionId::from_u128(99))
    );
}

#[test]
fn configuration_is_frozen_once_the_year_operates() {
    let mut year = FiscalYearBook::configuring(
        HouseholdId::from_u128(1),
        calendar_2027(),
        spreadsheet_config(),
    );
    year.config_mut().unwrap().sections[1].budget = Some(reais(90_000));
    year.start().unwrap();
    assert_eq!(year.state(), YearState::Operating);
    assert!(matches!(
        year.config_mut(),
        Err(ModelError::WrongYearState { .. })
    ));
    assert!(matches!(
        year.set_calendar(calendar_2028()),
        Err(ModelError::WrongYearState { .. })
    ));
    assert!(matches!(
        year.start(),
        Err(ModelError::WrongYearState { .. })
    ));
}

#[test]
fn a_year_closes_only_while_operating_and_with_every_cycle_closed() {
    let mut year = FiscalYearBook::configuring(
        HouseholdId::from_u128(1),
        calendar_2027(),
        spreadsheet_config(),
    );
    assert!(matches!(
        year.close(0),
        Err(ModelError::WrongYearState { .. })
    ));
    year.start().unwrap();
    assert_eq!(year.close(2), Err(ModelError::OpenCycles(2)));
    assert_eq!(year.state(), YearState::Operating);

    year.reopen(d(2027, 1, 10)).unwrap();
    assert!(matches!(
        year.close(0),
        Err(ModelError::WrongYearState { .. })
    ));
    year.resume().unwrap();

    year.close(0).unwrap();
    assert_eq!(year.state(), YearState::Closed);
    // For good: it neither closes again nor reopens, and its configuration stays as it was.
    assert!(matches!(
        year.close(0),
        Err(ModelError::WrongYearState { .. })
    ));
    assert!(matches!(
        year.reopen(d(2027, 1, 10)),
        Err(ModelError::WrongYearState { .. })
    ));
    assert!(year.config_mut().is_err());
}

#[test]
fn an_incomplete_configuration_cannot_start() {
    let mut config = spreadsheet_config();
    config.sections.clear();
    let mut year = FiscalYearBook::configuring(HouseholdId::from_u128(1), calendar_2027(), config);
    assert_eq!(year.start(), Err(ModelError::NoSections));
    assert_eq!(year.state(), YearState::Configuring);
}

#[test]
fn the_next_year_copies_the_configuration_without_touching_this_one() {
    let year = operating_year();
    let mut next = year.copy_for_next(calendar_2028()).unwrap();
    assert_eq!(next.state(), YearState::Configuring);
    assert_eq!(next.config(), year.config());

    next.config_mut().unwrap().sections[1].budget = Some(reais(1));
    assert_ne!(next.config(), year.config());
    assert_eq!(year.config(), &spreadsheet_config());

    // Starting on 24-Dez again, as the spreadsheet does, would overlap the year before.
    let overlapping = oeconomicae_time::FiscalYear::new(
        2028,
        vec![oeconomicae_time::Cycle::new(d(2027, 3, 20), d(2027, 4, 28)).unwrap()],
    )
    .unwrap();
    assert_eq!(
        year.copy_for_next(overlapping),
        Err(ModelError::YearsNotContiguous)
    );
    assert_eq!(
        year.copy_for_next(calendar_2027()),
        Err(ModelError::YearsNotContiguous)
    );
}
