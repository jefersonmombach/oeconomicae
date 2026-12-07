use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::format::*;

fn brl(minor: i128) -> Money {
    Money::new(minor, CurrencyCode::BRL)
}

#[test]
fn amounts_are_shown_with_thousand_dots_and_a_decimal_comma() {
    for (minor, shown) in [
        (0, "0,00"),
        (5, "0,05"),
        (123_456, "1.234,56"),
        (-1_250, "-12,50"),
        (100_000_000, "1.000.000,00"),
        (99_999, "999,99"),
    ] {
        assert_eq!(amount(brl(minor)), shown);
    }
}

#[test]
fn typed_amounts_become_the_engines_decimal_form() {
    for (typed, sent) in [
        ("1.234,56", "1234.56"),
        ("1234,56", "1234.56"),
        ("1234,5", "1234.5"),
        ("1234", "1234"),
        ("R$ 1.234,56", "1234.56"),
        ("-12,50", "-12.50"),
        (" 0,99 ", "0.99"),
        ("12.50", "12.50"),
        ("1.234", "1234"),
        ("1.234.567", "1234567"),
    ] {
        assert_eq!(parse_amount(typed).as_deref(), Ok(sent), "{typed}");
    }
    // What was shown can be typed back.
    assert_eq!(
        parse_amount(&amount(brl(-123_456))).as_deref(),
        Ok("-1234.56")
    );
}

#[test]
fn an_empty_field_asks_for_its_value() {
    assert_eq!(
        parse_amount("  "),
        Err("informe o valor (ex.: 1.234,56)".to_string())
    );
    assert_eq!(
        parse_date(""),
        Err("informe a data (dd/mm/aaaa)".to_string())
    );
}

#[test]
fn text_that_is_not_an_amount_is_refused() {
    for typed in [
        "",
        " ",
        "abc",
        "1,234,56",
        "12,345",
        "1.23.4",
        "12,",
        ",5",
        "1e3",
        "--1",
        "1.2345,00",
        "12.5.0",
        &"9".repeat(40),
    ] {
        assert!(parse_amount(typed).is_err(), "{typed:?}");
    }
}

#[test]
fn dates_are_typed_as_brazilians_write_them() {
    assert_eq!(date(CivilDate::new(2026, 12, 24).unwrap()), "24/12/2026");
    for (typed, sent) in [
        ("24/12/2026", "2026-12-24"),
        ("4/1/2027", "2027-01-04"),
        (" 29/02/2024 ", "2024-02-29"),
        ("2026-12-24", "2026-12-24"),
    ] {
        assert_eq!(parse_date(typed).as_deref(), Ok(sent), "{typed}");
    }
    for typed in [
        "",
        "31/02/2027",
        "24/12/26",
        "24-12-2026",
        "24/13/2026",
        "1/1/20277",
        "aa/bb/cccc",
        "24/12/2026/1",
    ] {
        assert!(parse_date(typed).is_err(), "{typed:?}");
    }
}

#[test]
fn the_hover_over_an_entry_says_who_created_and_changed_it() {
    use oeconomicae_engine::{Authorship, Stamp};
    use oeconomicae_time::LocalDateTime;
    let at = |day: u8, hour: u8, minute: u8| LocalDateTime {
        date: CivilDate::new(2026, 12, day).unwrap(),
        hour,
        minute,
    };
    let created = Stamp {
        by: Some("ana@example.test".to_string()),
        at: at(4, 9, 5),
    };
    assert_eq!(
        authorship(&Authorship {
            created: created.clone(),
            changed: None
        }),
        "Criado por ana@example.test em 04/12/2026 09:05"
    );
    assert_eq!(
        authorship(&Authorship {
            created,
            changed: Some(Stamp {
                by: None,
                at: at(5, 18, 30)
            }),
        }),
        "Criado por ana@example.test em 04/12/2026 09:05\n\
         Alterado em 05/12/2026 18:30 (autor desconhecido)"
    );
}

#[test]
fn a_cycle_in_a_picker_reads_like_the_spreadsheet() {
    let date = |y, m, d| CivilDate::new(y, m, d).unwrap();
    let first = oeconomicae_time::Cycle::new(date(2026, 12, 24), date(2027, 1, 23)).unwrap();
    assert_eq!(cycle(0, first), "Ciclo 1 · 24/Dez a 23/Jan");
}

#[test]
fn a_date_is_masked_to_dd_mm_aaaa_as_it_is_typed() {
    for (typed, shown) in [
        ("06122027", "06/12/2027"),
        ("0612", "06/12"),
        ("061", "06/1"),
        ("06", "06"),
        ("06/", "06/"),
        ("4/1/2027", "04/01/2027"),
        ("06/12/2027", "06/12/2027"),
        ("06/12/20279", "06/12/2027"),
        ("0a6-12", "06/12"),
        ("/", ""),
        ("", ""),
    ] {
        assert_eq!(mask_date(typed), shown, "{typed:?}");
    }
    // What it shows is what the date reads.
    assert_eq!(
        parse_date(&mask_date("06122027")).as_deref(),
        Ok("2027-12-06")
    );
}

#[test]
fn a_mailto_link_carries_the_recipients_subject_and_body_encoded() {
    assert_eq!(
        mailto(
            &["ana@example.test", "bia+casa@example.test"],
            "Situação — Ciclo 3",
            "Linha 1\nR$ 1.234,56 & mais",
        ),
        "mailto:ana@example.test,bia%2Bcasa@example.test\
         ?subject=Situa%C3%A7%C3%A3o%20%E2%80%94%20Ciclo%203\
         &body=Linha%201%0D%0AR%24%201.234%2C56%20%26%20mais"
    );
}
