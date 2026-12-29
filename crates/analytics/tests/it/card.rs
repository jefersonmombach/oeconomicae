use oeconomicae_analytics::*;
use oeconomicae_model::*;

use crate::household::*;

#[test]
fn a_card_statement_adds_purchases_and_takes_refunds() {
    let year = year();
    let mut data = data();
    let mut item = |id, planned, flow, checked| {
        let mut entry = Entry::planned(
            EntryId::from_u128(id),
            CREDIT,
            1,
            d(2027, 1, 2),
            "Item",
            flow,
            reais(planned),
        )
        .unwrap();
        entry.checked = checked;
        data.entries.push(entry);
    };
    item(100, 9_000, Flow::Out, true);
    item(101, 2_500, Flow::In, true);

    let view = card_statement(&year, &data.records(), CARD, 1).unwrap();
    // By date; both card sections, nothing of the checking account's.
    let ids: Vec<_> = view.items.iter().map(|e| e.id).collect();
    assert_eq!(ids, [100, 101, 7, 8].map(EntryId::from_u128));
    // 90 − 25 + 250 + 70
    assert_eq!(view.total, reais(38_500));
    assert_eq!((view.checked, view.checked_count), (reais(6_500), 2));

    let other = card_statement(&year, &data.records(), CARD, 0).unwrap();
    assert!(other.items.is_empty());
    assert_eq!(other.total, reais(0));
}

#[test]
fn a_paid_item_counts_by_its_settled_amount() {
    let year = year();
    let mut data = data();
    let credit = data.entries.iter_mut().find(|e| e.section == CREDIT);
    credit.unwrap().planned = reais(99_900);
    let view = card_statement(&year, &data.records(), CARD, 1).unwrap();
    assert_eq!(view.total, reais(32_000));
}
