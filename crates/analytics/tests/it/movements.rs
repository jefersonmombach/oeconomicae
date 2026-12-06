//! An account's movements, checked against `household.rs` by hand.

use oeconomicae_analytics::*;
use oeconomicae_model::*;

use crate::household::*;

#[test]
fn the_checking_account_lists_what_moved_its_balance_by_cycle_then_date() {
    let year = year();
    let data = data();
    let records = data.records();
    let lines = movements(&year, &records, CHECKING).unwrap();
    let amounts: Vec<_> = lines
        .iter()
        .map(|m| (m.cycle, m.date, m.amount.minor()))
        .collect();
    // The school fee is still planned and does not show; the card purchases show in their
    // statement's cycle, on the day it was paid.
    assert_eq!(
        amounts,
        [
            (0, d(2027, 1, 5), 500_000),
            (0, d(2027, 1, 6), 200_000),
            (0, d(2027, 1, 8), -30_000),
            (0, d(2027, 1, 9), -15_000),
            (0, d(2027, 1, 10), -34_200),
            (0, d(2027, 1, 12), -70_000),
            (0, d(2027, 1, 27), -1_250),
            (1, d(2027, 2, 5), -25_000),
            (1, d(2027, 2, 5), -7_000),
        ]
    );
    assert_eq!(lines[1].kind, MovementKind::TransferIn { from: RESERVE });
    assert_eq!(
        lines[6].kind,
        MovementKind::Adjustment {
            reason: "Tarifa".to_string()
        }
    );
    // The last line of each cycle has the cycle's closing balance.
    for line in &lines {
        let last_of_cycle = lines.iter().rfind(|m| m.cycle == line.cycle).unwrap();
        assert_eq!(
            last_of_cycle.balance,
            balance(&year, &records, CHECKING, line.cycle).unwrap()
        );
    }
    assert_eq!(lines[6].balance, reais(699_550));
    assert_eq!(lines[8].balance, reais(667_550));
}

#[test]
fn the_reserve_shows_the_transfer_out_and_the_card_shows_nothing() {
    let year = year();
    let data = data();
    let records = data.records();
    let reserve = movements(&year, &records, RESERVE).unwrap();
    assert_eq!(reserve.len(), 1);
    assert_eq!(reserve[0].kind, MovementKind::TransferOut { to: CHECKING });
    assert_eq!(reserve[0].amount, reais(-200_000));
    assert_eq!(reserve[0].balance, reais(800_000));
    assert!(movements(&year, &records, CARD).unwrap().is_empty());
    assert_eq!(
        movements(&year, &records, AccountId::from_u128(99)),
        Err(AnalyticsError::UnknownAccount(AccountId::from_u128(99)))
    );
}
