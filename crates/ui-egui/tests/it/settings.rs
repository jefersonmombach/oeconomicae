use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_ui_egui::settings::{opening_text, start_note};

fn brl(text: &str) -> Money {
    Money::from_decimal_str(text, CurrencyCode::BRL).unwrap()
}

#[test]
fn a_copied_account_opens_with_the_previous_years_closing() {
    assert_eq!(
        opening_text(brl("1500.00"), false, None, None),
        "saldo inicial R$ 1.500,00"
    );
    // Copied from 2027: the typed (copied) 1.500,00 is not what it opens with.
    assert_eq!(
        opening_text(brl("1500.00"), true, Some(2027), Some(brl("6891.20"))),
        "saldo inicial R$ 6.891,20, o saldo final de 2027"
    );
    assert_eq!(
        opening_text(brl("1500.00"), true, None, None),
        "saldo inicial: o saldo final do exercício anterior"
    );
}

#[test]
fn starting_a_copied_year_says_what_it_takes_and_what_it_waits_for() {
    assert_eq!(start_note(2028, None, None), None);
    let ready = start_note(2028, Some(2027), Some(0)).unwrap();
    assert!(ready.contains("saldo final de 2027"), "{ready}");
    assert!(ready.contains("passam para 2028"), "{ready}");
    let waiting = start_note(2028, Some(2027), Some(2)).unwrap();
    assert!(
        waiting.starts_with("2027 ainda tem 2 ciclos abertos"),
        "{waiting}"
    );
    let one = start_note(2028, Some(2027), Some(1)).unwrap();
    assert!(
        one.starts_with("2027 ainda tem 1 ciclo aberto: feche-o"),
        "{one}"
    );
}
