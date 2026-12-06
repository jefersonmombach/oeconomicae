//! Writes a synthetic fiscal year to the local Supabase stack through the row codec, starts it,
//! records entries, a transfer, a budget, a card statement with an installment and an
//! adjustment, then lists and loads it back and checks it is the same year.
//!
//! ```sh
//! eval "$(supabase status -o env | grep -E '^(API_URL|PUBLISHABLE_KEY)=')"
//! API_URL=$API_URL PUBLISHABLE_KEY=$PUBLISHABLE_KEY cargo run -p oeconomicae-storage --example year_round_trip
//! ```
//!
//! Refuses any URL that is not on this machine, so it never writes to a real project.

use std::env;
use std::error::Error;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oeconomicae_model::{
    AccountId, AccountKind, Adjustment, AdjustmentId, Budget, Configuration, CycleId, Direction,
    Entry, EntryId, FiscalYearBook, FiscalYearId, Flow, HouseholdId, Installment, InstallmentPlan,
    InstallmentPlanId, MoneyAccount, RecurringTemplate, Section, SectionDisplay, SectionId,
    Settlement, Statement, StatementId, TemplateId, Transfer, TransferId,
};
use oeconomicae_money::{CurrencyCode, Money};
use oeconomicae_storage::{
    HttpRequest, LoadedYear, Method, OnDone, RowWriter, SupabaseClient, SupabaseConfig,
    platform_transport, year_row,
};
use oeconomicae_time::{CivilDate, Cycle, FiscalYear};
use serde_json::{Value, json};
use uuid::Uuid;

type Res<T> = Result<T, Box<dyn Error>>;

fn wait<T: Send + 'static>(call: impl FnOnce(OnDone<T>)) -> Res<T> {
    let (tx, rx) = mpsc::channel();
    call(Box::new(move |result| {
        let _ = tx.send(result);
    }));
    Ok(rx.recv_timeout(Duration::from_secs(30))??)
}

fn d(y: i32, m: u8, day: u8) -> Res<CivilDate> {
    Ok(CivilDate::new(y, m, day)?)
}

fn brl(text: &str) -> Res<Money> {
    Ok(Money::from_decimal_str(text, CurrencyCode::BRL)?)
}

fn main() -> Res<()> {
    let url = env::var("API_URL")?;
    let key = env::var("PUBLISHABLE_KEY")?;
    let host = url
        .trim_start_matches("http://")
        .split([':', '/'])
        .next()
        .unwrap_or_default();
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(format!("only the local stack, not {url}").into());
    }
    let transport = platform_transport();
    let config = SupabaseConfig {
        url: url.trim_end_matches('/').to_string(),
        anon_key: key.clone(),
    };
    let client = SupabaseClient::new(config.clone(), transport.clone());

    // A new synthetic user and household per run.
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let email = format!("year-{stamp}@example.test");
    let password = format!("pw-{stamp}-local");
    let signup_body = serde_json::to_vec(&json!({"email": email, "password": password}))?;
    wait(|done| {
        transport.fetch(
            HttpRequest {
                method: Method::Post,
                url: format!("{}/auth/v1/signup", config.url),
                headers: vec![
                    ("apikey".to_string(), key.clone()),
                    ("Content-Type".to_string(), "application/json".to_string()),
                ],
                body: Some(signup_body),
            },
            done,
        );
    })?;
    let session = wait(|done| client.sign_in_with_password(&email, &password, done))?;
    let token = session.access_token.as_str();
    let household = wait(|done| {
        client.rpc(
            token,
            "create_household",
            &json!({"p_name": "Casa sintética"}),
            done,
        );
    })?;
    let household = HouseholdId::new(Uuid::parse_str(household.as_str().unwrap_or_default())?);

    // Ids are made here so the model can check every record before it is written.
    let mut next = 0_u128;
    let mut id = || {
        next += 1;
        Uuid::from_u128((stamp << 32) | next)
    };

    let checking = AccountId::new(id());
    let reserve = AccountId::new(id());
    let card = AccountId::new(id());
    let principal = SectionId::new(id());
    let market = SectionId::new(id());
    let card_section = SectionId::new(id());
    let config = Configuration {
        currency: CurrencyCode::BRL,
        accounts: vec![
            MoneyAccount {
                id: checking,
                name: "Conta corrente".to_string(),
                kind: AccountKind::Checking,
                opening_balance: brl("1000.00")?,
            },
            MoneyAccount {
                id: reserve,
                name: "Reserva".to_string(),
                kind: AccountKind::Checking,
                opening_balance: brl("250.75")?,
            },
            MoneyAccount {
                id: card,
                name: "Cartão".to_string(),
                kind: AccountKind::Card {
                    closing_day: 3,
                    due_day: 10,
                    paid_from: checking,
                },
                opening_balance: brl("0")?,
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
                budget: None,
                installments_allowed: false,
            },
            Section {
                id: market,
                name: "Mercado".to_string(),
                order: 1,
                display: SectionDisplay::Subsheet,
                direction: Direction::Out,
                means: checking,
                settlement: Settlement::OnExecute,
                budget: Some(brl("800.00")?),
                installments_allowed: false,
            },
            Section {
                id: card_section,
                name: "Cartão".to_string(),
                order: 2,
                display: SectionDisplay::Subsheet,
                direction: Direction::Out,
                means: card,
                settlement: Settlement::OnStatementPayment,
                budget: None,
                installments_allowed: true,
            },
        ],
        templates: vec![RecurringTemplate {
            id: TemplateId::new(id()),
            section: principal,
            description: "Salário".to_string(),
            flow: Flow::In,
            estimated: brl("5000.00")?,
        }],
    };
    let cycles = vec![
        Cycle::new(d(2026, 12, 24)?, d(2027, 1, 27)?)?,
        Cycle::new(d(2027, 1, 28)?, d(2027, 2, 24)?)?,
    ];
    let cycle_ids: Vec<CycleId> = cycles.iter().map(|_| CycleId::new(id())).collect();
    let year_id = FiscalYearId::new(id());
    let mut book =
        FiscalYearBook::configuring(household, FiscalYear::new(2027, cycles.clone())?, config);
    let rows = RowWriter {
        year: year_id,
        household,
    };

    let insert = |table: &str, body: Value| -> Res<Value> {
        wait(|done| client.rest(token, Method::Post, table, &[], Some(&body), done))
    };
    insert("fiscal_years", year_row(year_id, household, 2027))?;
    insert(
        "cycles",
        Value::Array(
            cycle_ids
                .iter()
                .zip(&cycles)
                .map(|(id, cycle)| rows.cycle(*id, *cycle))
                .collect(),
        ),
    )?;
    // Checking accounts first: a card refers to the account that pays it.
    let mut accounts = book.config().accounts.clone();
    accounts.sort_by_key(MoneyAccount::is_card);
    insert(
        "money_accounts",
        Value::Array(accounts.iter().map(|a| rows.account(a)).collect()),
    )?;
    insert(
        "sections",
        Value::Array(
            book.config()
                .sections
                .iter()
                .map(|s| rows.section(s))
                .collect(),
        ),
    )?;
    insert(
        "recurring_templates",
        Value::Array(
            book.config()
                .templates
                .iter()
                .map(|t| rows.template(t))
                .collect(),
        ),
    )?;
    wait(|done| {
        client.rpc(
            token,
            "start_fiscal_year",
            &json!({"p_year": year_id.to_string()}),
            done,
        )
    })?;
    book.start()?;
    println!("configured and started fiscal year 2027");

    let statement = Statement::new(
        StatementId::new(id()),
        card,
        0,
        d(2027, 1, 3)?,
        d(2027, 1, 10)?,
    )?;
    let plan = InstallmentPlan::new(
        InstallmentPlanId::new(id()),
        card_section,
        d(2026, 12, 26)?,
        "Geladeira",
        brl("300.01")?,
        3,
    )?;
    let mut salary = Entry::planned(
        EntryId::new(id()),
        principal,
        0,
        d(2026, 12, 26)?,
        "Salário",
        Flow::In,
        brl("5000.00")?,
    )?;
    salary.settle(d(2026, 12, 27)?, brl("4987.35")?)?;
    let groceries = Entry::planned(
        EntryId::new(id()),
        market,
        0,
        d(2026, 12, 28)?,
        "Feira",
        Flow::Out,
        brl("234.50")?,
    )?;
    let first_parcel = plan
        .parcels()?
        .first()
        .map(|(installment, amount)| (*installment, *amount))
        .ok_or("no parcels")?;
    let mut parcel = Entry::planned(
        EntryId::new(id()),
        card_section,
        0,
        plan.purchase_date(),
        plan.description(),
        Flow::Out,
        first_parcel.1,
    )?;
    parcel.statement = Some(statement.id());
    parcel.installment = Some((plan.id(), Installment::new(1, 3)?));
    for entry in [&salary, &groceries, &parcel] {
        book.check_entry(entry)?;
    }
    let transfer = Transfer::new(
        TransferId::new(id()),
        0,
        d(2026, 12, 29)?,
        checking,
        reserve,
        brl("500.00")?,
    )?;
    book.check_transfer(&transfer)?;
    let budget = Budget::new(market, cycles[0].start(), brl("750.00")?)?;
    let adjustment = Adjustment::new(
        AdjustmentId::new(id()),
        0,
        d(2026, 12, 30)?,
        checking,
        brl("-12.50")?,
        "Tarifa não lançada",
    )?;

    insert("statements", rows.statement(&statement, cycle_ids[0]))?;
    insert("installment_plans", rows.installment_plan(&plan))?;
    insert(
        "entries",
        Value::Array(vec![
            rows.entry(&salary, cycle_ids[0]),
            rows.entry(&groceries, cycle_ids[0]),
            rows.entry(&parcel, cycle_ids[0]),
        ]),
    )?;
    insert("transfers", rows.transfer(&transfer, cycle_ids[0]))?;
    insert("budgets", rows.budget(id(), &budget, cycle_ids[0]))?;
    insert("adjustments", rows.adjustment(&adjustment, cycle_ids[0]))?;
    println!("recorded entries, transfer, budget, statement, installment and adjustment");

    let years = wait(|done| client.list_years(token, done))?;
    println!(
        "list_years: {:?}",
        years.iter().map(|y| (y.label, y.state)).collect::<Vec<_>>()
    );
    let loaded = wait(|done| client.load_year(token, year_id, done))?;

    let mut expected = LoadedYear {
        id: year_id,
        book: sorted_accounts(book),
        cycle_ids,
        closed_cycles: vec![false; 2],
        entries: vec![salary, groceries, parcel],
        transfers: vec![transfer],
        adjustments: vec![adjustment],
        budgets: vec![budget],
        statements: vec![statement],
        installment_plans: vec![plan],
        copied_from: None,
        account_origins: Default::default(),
        section_origins: Default::default(),
        authorship: loaded.authorship.clone(),
    };
    expected.entries.sort_by_key(|e| (e.date, e.id));
    // The database stamps who created each entry: the signed-in user, never what was sent.
    let stamped = expected.entries.iter().all(|e| {
        loaded.authorship.get(&e.id).is_some_and(|a| {
            a.created_by.as_deref() == Some(session.user_id.as_str())
                && a.updated_by.as_deref() == Some(session.user_id.as_str())
        })
    });
    if !stamped {
        return Err(format!(
            "entries not stamped with their author: {:?}",
            loaded.authorship
        )
        .into());
    }
    if loaded != expected {
        return Err(format!("read back differs:\n{loaded:#?}\nexpected:\n{expected:#?}").into());
    }
    println!(
        "load_year: read back the same year ({} accounts, {} sections, {} entries)",
        loaded.book.config().accounts.len(),
        loaded.book.config().sections.len(),
        loaded.entries.len()
    );
    Ok(())
}

/// `book` with its accounts in the codec's order (name, then id). An operating book's
/// configuration is frozen, so the order is fixed on a configuring copy and the year restarted.
fn sorted_accounts(book: FiscalYearBook) -> FiscalYearBook {
    let mut config = book.config().clone();
    config
        .accounts
        .sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
    let mut sorted = FiscalYearBook::configuring(book.household(), book.calendar().clone(), config);
    let _ = sorted.start();
    sorted
}
