//! The fiscal-year codec: rows written by `RowWriter` read back as the same model, and rows the
//! model would refuse are errors.

use std::sync::{Arc, Mutex};

use oeconomicae_model::*;
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_storage::*;
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};
use serde_json::{Value, json};

#[derive(Debug)]
struct Fake {
    sent: Mutex<Vec<HttpRequest>>,
    body: String,
}

impl HttpTransport for Fake {
    fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>) {
        self.sent.lock().unwrap().push(request);
        on_done(Ok(HttpResponse {
            status: 200,
            body: self.body.as_bytes().to_vec(),
        }));
    }
}

fn client(body: &Value) -> (SupabaseClient, Arc<Fake>) {
    let fake = Arc::new(Fake {
        sent: Mutex::new(Vec::new()),
        body: body.to_string(),
    });
    let config = SupabaseConfig {
        url: "https://demo.supabase.test".to_string(),
        anon_key: "sb_publishable_test".to_string(),
    };
    (SupabaseClient::new(config, fake.clone()), fake)
}

fn load(body: &Value) -> Result<LoadedYear, StorageError> {
    let (client, _) = client(body);
    let slot = Arc::new(Mutex::new(None));
    let writer = slot.clone();
    client.load_year(
        "tok",
        FiscalYearId::from_u128(1),
        Box::new(move |r| *writer.lock().unwrap() = Some(r)),
    );
    let result = slot.lock().unwrap().take();
    result.unwrap()
}

fn d(y: i32, m: u8, day: u8) -> CivilDate {
    CivilDate::new(y, m, day).unwrap()
}

fn brl(text: &str) -> Money {
    Money::from_decimal_str(text, CurrencyCode::BRL).unwrap()
}

/// A synthetic operating year with one record of each kind, and its rows as the server returns
/// them.
fn year() -> (LoadedYear, Value) {
    let household = HouseholdId::from_u128(9);
    let checking = AccountId::from_u128(10);
    let card = AccountId::from_u128(11);
    let principal = SectionId::from_u128(20);
    let card_section = SectionId::from_u128(21);
    let cycles = vec![
        Cycle::new(d(2026, 12, 24), d(2027, 1, 27)).unwrap(),
        Cycle::new(d(2027, 1, 28), d(2027, 2, 24)).unwrap(),
    ];
    let config = Configuration {
        currency: CurrencyCode::BRL,
        accounts: vec![
            MoneyAccount {
                id: card,
                name: "Cartão".to_string(),
                kind: AccountKind::Card {
                    closing_day: 3,
                    due_day: 10,
                    paid_from: checking,
                },
                opening_balance: brl("0.00"),
            },
            MoneyAccount {
                id: checking,
                name: "Conta".to_string(),
                kind: AccountKind::Checking,
                opening_balance: brl("-1234.56"),
            },
        ],
        sections: vec![
            Section {
                id: principal,
                name: "Principal".to_string(),
                order: 0,
                display: SectionDisplay::PrincipalRows,
                direction: Direction::Both,
                means: checking,
                settlement: Settlement::OnExecute,
                budget: Some(brl("800.10")),
                installments_allowed: false,
            },
            Section {
                id: card_section,
                name: "Cartão".to_string(),
                order: 1,
                display: SectionDisplay::Subsheet,
                direction: Direction::Out,
                means: card,
                settlement: Settlement::OnStatementPayment,
                budget: None,
                installments_allowed: true,
            },
        ],
        templates: vec![RecurringTemplate {
            id: TemplateId::from_u128(30),
            section: principal,
            description: "Luz".to_string(),
            flow: Flow::Out,
            estimated: brl("180.00"),
        }],
    };
    let mut book = FiscalYearBook::configuring(
        household,
        FiscalYear::new(2027, cycles.clone()).unwrap(),
        config,
    );
    book.start().unwrap();

    let mut statement = Statement::new(
        StatementId::from_u128(40),
        card,
        1,
        d(2027, 1, 3),
        d(2027, 1, 10),
    )
    .unwrap();
    statement.pay(d(2027, 1, 9), brl("100.01")).unwrap();
    let plan = InstallmentPlan::new(
        InstallmentPlanId::from_u128(41),
        card_section,
        d(2026, 12, 26),
        "Geladeira",
        brl("300.01"),
        3,
    )
    .unwrap();
    let mut salary = Entry::planned(
        EntryId::from_u128(50),
        principal,
        0,
        d(2026, 12, 26),
        "Salário",
        Flow::In,
        brl("5000.00"),
    )
    .unwrap();
    salary.settle(d(2026, 12, 27), brl("4987.35")).unwrap();
    let mut parcel = Entry::planned(
        EntryId::from_u128(51),
        card_section,
        1,
        d(2026, 12, 27),
        "Geladeira",
        Flow::Out,
        brl("100.03"),
    )
    .unwrap();
    parcel.statement = Some(statement.id());
    parcel.checked = true;
    parcel.installment = Some((plan.id(), Installment::new(1, 3).unwrap()));
    // In cycle 1, though dated in cycle 0's days: the date only informs.
    let transfer = Transfer::new(
        TransferId::from_u128(60),
        1,
        d(2026, 12, 29),
        checking,
        card,
        brl("500.00"),
    )
    .unwrap();
    let budget = Budget::new(principal, d(2027, 1, 28), brl("750.00")).unwrap();
    let adjustment = Adjustment::new(
        AdjustmentId::from_u128(70),
        0,
        d(2026, 12, 30),
        checking,
        brl("-12.50"),
        "Tarifa",
    )
    .unwrap();
    let cycle_ids = vec![CycleId::from_u128(2), CycleId::from_u128(3)];
    let year_id = FiscalYearId::from_u128(1);

    let rows = RowWriter {
        year: year_id,
        household,
    };
    // Listed in an order the codec must not depend on.
    let body = json!([{
        "id": year_id.to_string(),
        "household_id": household.to_string(),
        "label": 2027,
        "state": "operating",
        "cycles": [rows.cycle(cycle_ids[1], cycles[1]), rows.cycle(cycle_ids[0], cycles[0])],
        "money_accounts": book.config().accounts.iter().map(|a| rows.account(a)).collect::<Vec<_>>(),
        "sections": book.config().sections.iter().rev().map(|s| rows.section(s)).collect::<Vec<_>>(),
        "recurring_templates": [rows.template(&book.config().templates[0])],
        "budgets": [rows.budget(uuid::Uuid::from_u128(80), &budget, cycle_ids[1])],
        "statements": [rows.statement(&statement, cycle_ids[1])],
        "installment_plans": [rows.installment_plan(&plan)],
        "entries": [rows.entry(&parcel, cycle_ids[1]), rows.entry(&salary, cycle_ids[0])],
        "transfers": [rows.transfer(&transfer, cycle_ids[1])],
        "adjustments": [rows.adjustment(&adjustment, cycle_ids[0])],
    }]);

    // The codec's order: accounts by name ("Cartão" before "Conta", as built), sections by
    // position, records by cycle and date.
    let expected = LoadedYear {
        id: year_id,
        book,
        cycle_ids,
        closed_cycles: vec![false; 2],
        entries: vec![salary, parcel],
        transfers: vec![transfer],
        adjustments: vec![adjustment],
        budgets: vec![budget],
        statements: vec![statement],
        installment_plans: vec![plan],
        copied_from: None,
        account_origins: Default::default(),
        section_origins: Default::default(),
        authorship: Default::default(),
    };
    (expected, body)
}

#[test]
fn a_year_written_by_the_row_writer_reads_back_the_same() {
    let (expected, body) = year();
    assert_eq!(load(&body), Ok(expected));
}

#[test]
fn a_closed_cycle_reads_back_as_closed() {
    let (mut expected, mut body) = year();
    // Cycles are listed out of order; the first one listed is the later cycle.
    body[0]["cycles"][1]["closed_at"] = json!("2027-01-28T10:00:00+00:00");
    expected.closed_cycles = vec![true, false];
    assert_eq!(load(&body), Ok(expected));
}

#[test]
fn a_copied_year_reads_back_where_it_and_its_accounts_and_sections_came_from() {
    let (mut expected, mut body) = year();
    let previous = FiscalYearId::from_u128(900);
    let account = expected.book.config().accounts[0].id;
    let section = expected.book.config().sections[0].id;
    let account_before = uuid::Uuid::from_u128(901);
    let section_before = uuid::Uuid::from_u128(902);
    body[0]["copied_from"] = json!(previous.to_string());
    for row in body[0]["money_accounts"].as_array_mut().unwrap() {
        if row["id"] == account.to_string() {
            row["copied_from"] = json!(account_before.to_string());
        }
    }
    for row in body[0]["sections"].as_array_mut().unwrap() {
        if row["id"] == section.to_string() {
            row["copied_from"] = json!(section_before.to_string());
        }
    }
    expected.copied_from = Some(previous);
    expected
        .account_origins
        .insert(account, AccountId::new(account_before));
    expected
        .section_origins
        .insert(section, SectionId::new(section_before));
    assert_eq!(load(&body), Ok(expected));

    body[0]["money_accounts"][0]["copied_from"] = json!("não é um uuid");
    assert!(matches!(load(&body), Err(StorageError::InvalidResponse(_))));
}

#[test]
fn an_entry_reads_back_who_created_and_last_changed_it() {
    let (mut expected, mut body) = year();
    let salary = expected.entries[0].id;
    for row in body[0]["entries"].as_array_mut().unwrap() {
        if row["id"] == salary.to_string() {
            row["created_by"] = json!("u-1");
            row["created_at"] = json!("2026-12-26T09:00:00.123+00:00");
            row["updated_by"] = json!(null);
            row["updated_at"] = json!("2026-12-27T18:30:00-03:00");
        }
    }
    expected.authorship.insert(
        salary,
        EntryAuthorship {
            created_by: Some("u-1".to_string()),
            created_at: oeconomicae_time::Timestamp::parse_rfc3339("2026-12-26T09:00:00Z").unwrap(),
            updated_by: None,
            updated_at: oeconomicae_time::Timestamp::parse_rfc3339("2026-12-27T21:30:00Z").unwrap(),
        },
    );
    assert_eq!(load(&body), Ok(expected));

    for row in body[0]["entries"].as_array_mut().unwrap() {
        if row["id"] == salary.to_string() {
            row["created_at"] = json!("ontem");
        }
    }
    assert!(matches!(load(&body), Err(StorageError::InvalidResponse(_))));
}

#[test]
fn a_continued_installment_plan_names_the_plan_it_continues() {
    let rows = RowWriter {
        year: FiscalYearId::from_u128(1),
        household: HouseholdId::from_u128(2),
    };
    let plan = InstallmentPlan::new(
        InstallmentPlanId::from_u128(3),
        SectionId::from_u128(4),
        CivilDate::new(2027, 9, 10).unwrap(),
        "Geladeira",
        Money::from_decimal_str("1000.00", CurrencyCode::BRL).unwrap(),
        10,
    )
    .unwrap();
    let row = rows.continued_installment_plan(&plan, InstallmentPlanId::from_u128(5));
    assert_eq!(
        row["continues"],
        InstallmentPlanId::from_u128(5).to_string()
    );
    assert_eq!(row["purchase_date"], "2027-09-10");
    assert_eq!(row["installment_count"], 10);
}

#[test]
fn amounts_travel_as_decimal_text_never_as_numbers() {
    let (_, body) = year();
    let entry = &body[0]["entries"][1];
    assert_eq!(entry["planned"], "5000.00");
    assert_eq!(entry["settled_amount"], "4987.35");
    assert_eq!(body[0]["adjustments"][0]["amount"], "-12.50");

    // A server answer with a JSON number for an amount is refused rather than read as a float.
    let mut numeric = body.clone();
    numeric[0]["entries"][1]["planned"] = json!(5000.0);
    assert!(matches!(
        load(&numeric),
        Err(StorageError::InvalidResponse(_))
    ));
}

#[test]
fn load_year_asks_for_one_year_with_amounts_cast_to_text() {
    let (_, body) = year();
    let (client, fake) = client(&body);
    client.load_year("tok", FiscalYearId::from_u128(1), Box::new(|_| {}));
    let url = fake.sent.lock().unwrap()[0].url.clone();
    assert!(url.starts_with("https://demo.supabase.test/rest/v1/fiscal_years?select="));
    assert!(url.ends_with("&id=eq.00000000-0000-0000-0000-000000000001"));
    for cast in [
        "planned%3A%3Atext",
        "opening_balance%3A%3Atext",
        "amount%3A%3Atext",
    ] {
        assert!(url.contains(cast), "{cast} in {url}");
    }
}

#[test]
fn the_year_list_gives_each_years_calendar() {
    let body = json!([
        {"id": FiscalYearId::from_u128(2).to_string(), "household_id": HouseholdId::from_u128(9).to_string(),
         "label": 2028, "state": "configuring", "cycles": []},
        {"id": FiscalYearId::from_u128(1).to_string(), "household_id": HouseholdId::from_u128(9).to_string(),
         "label": 2027, "state": "operating",
         "cycles": [{"start_date": "2027-01-28", "end_date": "2027-02-24"},
                    {"start_date": "2026-12-24", "end_date": "2027-01-27"}]},
    ]);
    let (client, fake) = client(&body);
    let slot = Arc::new(Mutex::new(None));
    let writer = slot.clone();
    client.list_years("tok", Box::new(move |r| *writer.lock().unwrap() = Some(r)));
    let years = slot.lock().unwrap().take().unwrap().unwrap();
    assert_eq!(years.len(), 2);
    assert_eq!(years[0].calendar, None);
    assert_eq!(years[1].state, YearState::Operating);
    let calendar = years[1].calendar.as_ref().unwrap();
    assert_eq!(calendar.start(), Some(d(2026, 12, 24)));
    assert!(
        fake.sent.lock().unwrap()[0]
            .url
            .contains("order=label.desc")
    );
}

/// A change that breaks a valid server answer.
type Breakage = Box<dyn Fn(&mut Value)>;

#[test]
fn rows_the_model_or_the_schema_would_refuse_are_errors() {
    let (_, body) = year();
    let cases: Vec<(&str, Breakage)> = vec![
        ("no year", Box::new(|b| *b = json!([]))),
        (
            "two years",
            Box::new(|b| *b = json!([b[0].clone(), b[0].clone()])),
        ),
        ("not an array", Box::new(|b| *b = json!({"id": 1}))),
        ("no cycles", Box::new(|b| b[0]["cycles"] = json!([]))),
        (
            "gap between cycles",
            Box::new(|b| b[0]["cycles"][0]["start_date"] = json!("2027-02-01")),
        ),
        (
            "bad id",
            Box::new(|b| b[0]["entries"][0]["id"] = json!("x")),
        ),
        (
            "bad date",
            Box::new(|b| b[0]["entries"][0]["date"] = json!("27/12/2026")),
        ),
        (
            "too many decimals",
            Box::new(|b| b[0]["entries"][0]["planned"] = json!("1.001")),
        ),
        (
            "negative planned",
            Box::new(|b| b[0]["entries"][0]["planned"] = json!("-1.00")),
        ),
        (
            "settled without date",
            Box::new(|b| b[0]["entries"][1]["settled_at"] = Value::Null),
        ),
        (
            "half an installment",
            Box::new(|b| b[0]["entries"][0]["installment_number"] = Value::Null),
        ),
        (
            "parcel 4 of 3",
            Box::new(|b| b[0]["entries"][0]["installment_number"] = json!(4)),
        ),
        (
            "unknown flow",
            Box::new(|b| b[0]["entries"][0]["flow"] = json!("sideways")),
        ),
        (
            "unknown state",
            Box::new(|b| b[0]["state"] = json!("archived")),
        ),
        (
            "unknown settlement",
            Box::new(|b| b[0]["sections"][0]["settlement"] = json!("never")),
        ),
        (
            "card without payer",
            Box::new(|b| b[0]["money_accounts"][0]["paid_from_account_id"] = Value::Null),
        ),
        (
            "closing day 300",
            Box::new(|b| b[0]["money_accounts"][0]["closing_day"] = json!(300)),
        ),
        (
            "transfer to itself",
            Box::new(|b| {
                let from = b[0]["transfers"][0]["from_account_id"].clone();
                b[0]["transfers"][0]["to_account_id"] = from;
            }),
        ),
        (
            "zero adjustment",
            Box::new(|b| b[0]["adjustments"][0]["amount"] = json!("0.00")),
        ),
        (
            "budget of an unknown cycle",
            Box::new(|b| {
                b[0]["budgets"][0]["cycle_id"] = json!(CycleId::from_u128(99).to_string());
            }),
        ),
        (
            "paid without amount",
            Box::new(|b| b[0]["statements"][0]["paid_amount"] = Value::Null),
        ),
        (
            "invalid configuration",
            Box::new(|b| {
                // Without a checking account the year could never have started.
                b[0]["money_accounts"][1]["kind"] = json!("card");
                b[0]["money_accounts"][1]["closing_day"] = json!(1);
                b[0]["money_accounts"][1]["due_day"] = json!(5);
                b[0]["money_accounts"][1]["paid_from_account_id"] =
                    json!(AccountId::from_u128(11).to_string());
            }),
        ),
    ];
    for (name, change) in cases {
        let mut broken = body.clone();
        change(&mut broken);
        assert!(
            matches!(load(&broken), Err(StorageError::InvalidResponse(_))),
            "{name}"
        );
    }
}
