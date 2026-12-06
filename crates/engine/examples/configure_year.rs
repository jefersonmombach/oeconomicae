//! Configures and operates a fiscal year through the engine's commands against the local
//! Supabase stack, as the screens do: a new synthetic user creates the household and fiscal year
//! 2027, adds accounts, sections and a template, starts the year, records the first cycle
//! (recurring items, Executado, a Débito spending, a transfer, a budget) and closes it against
//! the bank balance, then copies the year to 2028. Once 2027 is over (its statements paid and
//! its cycles closed), 2028 starts with 2027's closing balances and the parcels still to pay.
//! Last, the owner invites a second synthetic user, who creates an account, accepts, records an
//! entry and cannot close a cycle; the owner sees who created it.
//!
//! ```sh
//! eval "$(supabase status -o env | grep -E '^(API_URL|PUBLISHABLE_KEY)=')"
//! API_URL=$API_URL PUBLISHABLE_KEY=$PUBLISHABLE_KEY cargo run -p oeconomicae-engine --example configure_year
//! ```
//!
//! Refuses any URL that is not on this machine, so it never writes to a real project.

use std::env;
use std::error::Error;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use oeconomicae_model::EntryId;

use oeconomicae_engine::{
    FixedClock, IdSource, Session, SessionEvent, SupabaseClient, SupabaseConfig, Value, json,
};
use oeconomicae_model::AccountId;
use oeconomicae_storage::platform_transport;
use oeconomicae_time::CivilDate;

type Res<T> = Result<T, Box<dyn Error>>;

/// Ids unique to this run: the time it started, then a counter.
#[derive(Debug)]
struct RunIds(u128, AtomicU64);

impl IdSource for RunIds {
    fn new_id(&self) -> Result<uuid::Uuid, String> {
        let n = self.1.fetch_add(1, Ordering::Relaxed);
        Ok(uuid::Uuid::from_u128((self.0 << 32) | u128::from(n)))
    }
}

/// Polls until nothing is on its way and returns the events seen.
fn settle(session: &mut Session) -> Res<Vec<SessionEvent>> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut events = Vec::new();
    loop {
        events.extend(session.poll());
        if !session.is_busy() {
            return Ok(events);
        }
        if Instant::now() > deadline {
            return Err("timed out".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// The id of the loaded year's entry described `description`.
fn entry_id(session: &Session, description: &str) -> Res<String> {
    session
        .year_data()
        .and_then(|data| data.entries.iter().find(|e| e.description == description))
        .map(|e| e.id.to_string())
        .ok_or_else(|| format!("no entry {description}").into())
}

/// Runs a command, waits for it and fails on a refused save.
fn run(session: &mut Session, id: &str, params: Value) -> Res<Value> {
    let result = session.dispatch(id, &params)?;
    let events = settle(session)?;
    if let Some(SessionEvent::SaveFailed(err)) = events
        .iter()
        .find(|e| matches!(e, SessionEvent::SaveFailed(_)))
    {
        return Err(format!("{id}: {err}").into());
    }
    println!("{id}: {events:?}");
    Ok(result)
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
    let config = SupabaseConfig {
        url: url.trim_end_matches('/').to_string(),
        anon_key: key.clone(),
    };
    let transport = platform_transport();

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let email = format!("config-{stamp}@example.test");
    let password = format!("pw-{stamp}-local");
    let client = SupabaseClient::new(config, transport);
    let clock = Arc::new(FixedClock(CivilDate::new(2027, 1, 10)?));

    // The local stack confirms e-mails at once, so creating the account signs in.
    let mut session = Session::new(
        clock.clone(),
        Arc::new(RunIds(stamp, AtomicU64::new(1))),
        Some(client.clone()),
    );
    run(
        &mut session,
        "auth.signUp",
        json!({"email": email, "password": password}),
    )?;
    run(
        &mut session,
        "household.create",
        json!({"name": "Casa sintética"}),
    )?;
    run(
        &mut session,
        "year.create",
        json!({"label": 2027, "cycles": [
            {"start": "2026-12-24", "end": "2027-01-27"},
            {"start": "2027-01-28", "end": "2027-02-24"},
        ]}),
    )?;
    let checking = run(
        &mut session,
        "account.save",
        json!({"name": "Conta corrente", "kind": "checking", "openingBalance": "1500.00"}),
    )?;
    let checking = checking["id"].as_str().unwrap_or_default().to_string();
    let card = run(
        &mut session,
        "account.save",
        json!({"name": "Cartão", "kind": "card", "closingDay": 3, "dueDay": 10,
               "paidFrom": checking, "openingBalance": "0.00"}),
    )?;
    let card = card["id"].as_str().unwrap_or_default().to_string();
    let fund = run(
        &mut session,
        "account.save",
        json!({"name": "Fundo de Reserva", "kind": "checking", "openingBalance": "10000.00"}),
    )?;
    let fund = fund["id"].as_str().unwrap_or_default().to_string();
    // Renamed in place.
    run(
        &mut session,
        "account.save",
        json!({"id": checking, "name": "Conta principal", "kind": "checking",
               "openingBalance": "1234.56"}),
    )?;
    let principal = run(
        &mut session,
        "section.save",
        json!({"name": "Principal", "order": 0, "display": "principalRows", "direction": "both",
               "means": checking, "settlement": "onExecute", "installmentsAllowed": false}),
    )?;
    let principal = principal["id"].as_str().unwrap_or_default().to_string();
    let credit = run(
        &mut session,
        "section.save",
        json!({"name": "Crédito", "order": 1, "display": "subsheet", "direction": "out",
               "means": card, "settlement": "onStatementPayment", "budget": "900.00",
               "installmentsAllowed": true}),
    )?;
    let credit = credit["id"].as_str().unwrap_or_default().to_string();
    let debit = run(
        &mut session,
        "section.save",
        json!({"name": "Débito", "order": 2, "display": "subsheet", "direction": "out",
               "means": checking, "settlement": "immediate", "budget": "600.00",
               "installmentsAllowed": false}),
    )?;
    let debit = debit["id"].as_str().unwrap_or_default().to_string();
    run(
        &mut session,
        "template.save",
        json!({"section": principal, "description": "Salário", "flow": "in",
               "estimated": "5000.00"}),
    )?;
    run(
        &mut session,
        "year.setCycles",
        json!({"cycles": [{"start": "2026-12-24", "end": "2027-01-23"},
                          {"start": "2027-01-24", "end": "2027-02-24"},
                          {"start": "2027-02-25", "end": "2027-03-24"}]}),
    )?;
    run(&mut session, "year.start", json!({}))?;
    if session
        .dispatch("account.remove", &json!({"id": card}))
        .is_ok()
    {
        return Err("an operating year's configuration changed".into());
    }

    // The first cycle (24-Dez to 23-Jan): the salary arrives, a spending, a transfer.
    run(&mut session, "cycle.addRecurring", json!({"cycle": 0}))?;
    let salary = session
        .year_data()
        .and_then(|data| data.entries.first())
        .map(|entry| entry.id.to_string())
        .ok_or("no recurring item")?;
    run(
        &mut session,
        "entry.update",
        json!({"id": salary, "cycle": 0, "date": "2026-12-26", "description": "Salário", "flow": "in",
               "planned": "5123.45"}),
    )?;
    run(
        &mut session,
        "entry.execute",
        json!({"id": salary, "date": "2026-12-27"}),
    )?;
    run(
        &mut session,
        "entry.add",
        json!({"section": debit, "cycle": 0, "date": "2027-01-05", "description": "Padaria",
               "flow": "out", "planned": "23.40"}),
    )?;
    // On the card, recorded in cycle 2 (the open statement): a purchase and an installment
    // purchase, then the statement paid in cycle 2 (due 10-Feb) collects the purchase and the
    // first parcel; checking corrects the purchase. The third parcel is after the year: 2028
    // takes it when it starts.
    run(
        &mut session,
        "entry.add",
        json!({"section": credit, "cycle": 1, "date": "2027-01-05", "description": "Farmácia",
               "flow": "out", "planned": "87.30"}),
    )?;
    run(
        &mut session,
        "installment.add",
        json!({"section": credit, "cycle": 1, "date": "2027-01-06", "description": "Geladeira",
               "total": "450.01", "count": 3}),
    )?;
    let card_id = AccountId::new(uuid::Uuid::parse_str(&card)?);
    let (closing, due) = session
        .default_statement(card_id, 1)
        .ok_or("no default statement")?;
    let first_statement = run(
        &mut session,
        "statement.create",
        json!({"card": card, "cycle": 1, "closing": closing.to_string(), "due": due.to_string()}),
    )?;
    if first_statement["collected"] != 2 {
        return Err(format!("statement collected {first_statement}").into());
    }
    let pharmacy = entry_id(&session, "Farmácia")?;
    run(
        &mut session,
        "entry.check",
        json!({"id": pharmacy, "checked": true}),
    )?;
    run(
        &mut session,
        "entry.update",
        json!({"id": pharmacy, "cycle": 1, "date": "2027-01-05", "description": "Farmácia",
               "flow": "out", "planned": "85.90"}),
    )?;
    run(
        &mut session,
        "transfer.add",
        json!({"cycle": 0, "date": "2027-01-10", "from": fund, "to": checking, "amount": "1000.00"}),
    )?;
    run(
        &mut session,
        "budget.set",
        json!({"section": debit, "cycle": 0, "amount": "650.00"}),
    )?;
    run(
        &mut session,
        "budget.set",
        json!({"section": debit, "cycle": 0, "amount": "700.00"}),
    )?;
    // 1.234,56 + 5.123,45 - 23,40 + 1.000,00 = 7.334,61; the bank says 7.322,11.
    if session
        .dispatch(
            "cycle.close",
            &json!({"cycle": 0, "account": checking, "bankBalance": "7322.11"}),
        )
        .is_ok()
    {
        return Err("a difference closed without a reason".into());
    }
    run(
        &mut session,
        "cycle.close",
        json!({"cycle": 0, "account": checking, "bankBalance": "7322.11",
               "reason": "Tarifa bancária"}),
    )?;
    let adjustments: Vec<i128> = session
        .year_data()
        .map(|data| {
            data.adjustments
                .iter()
                .map(|a| a.amount().minor())
                .collect()
        })
        .unwrap_or_default();
    // The database computed the same balance as the engine: its adjustment is the difference.
    if !session.is_cycle_closed(0) || adjustments != [-1250] {
        return Err(format!("the cycle closed with adjustments {adjustments:?}").into());
    }
    if session
        .dispatch("entry.unexecute", &json!({"id": salary}))
        .is_ok()
    {
        return Err("a closed cycle changed".into());
    }
    println!("cycle 1 closed with one adjustment of -12,50");

    // A purchase dated in the closed cycle goes in an open one, and moves to the next statement
    // (and its cycle); then the first statement is paid.
    run(
        &mut session,
        "entry.add",
        json!({"section": credit, "cycle": 1, "date": "2027-01-20", "description": "Livro",
               "flow": "out", "planned": "45.00"}),
    )?;
    let (closing, due) = session
        .default_statement(card_id, 2)
        .ok_or("no default statement")?;
    run(
        &mut session,
        "statement.create",
        json!({"card": card, "cycle": 2, "closing": closing.to_string(), "due": due.to_string()}),
    )?;
    let book = entry_id(&session, "Livro")?;
    run(
        &mut session,
        "entry.moveToNextStatement",
        json!({"id": book}),
    )?;
    let first_id = first_statement["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    run(
        &mut session,
        "statement.pay",
        json!({"id": first_id, "date": "2027-02-10"}),
    )?;
    let data = session.year_data().ok_or("no records")?;
    let paid = data
        .statements
        .iter()
        .find(|s| s.id().to_string() == first_id)
        .and_then(|s| s.paid())
        .map(|p| p.amount.minor());
    let balance = session
        .balance(AccountId::new(uuid::Uuid::parse_str(&checking)?), 1)?
        .minor();
    // 85,90 + 150,01 paid; 7.322,11 (the closing) − 235,91 = 7.086,20.
    if paid != Some(23_591) || balance != 708_620 {
        return Err(format!("paid {paid:?}, balance {balance}").into());
    }
    println!("statement paid: R$ 235,91; balance at the end of cycle 2 R$ 7.086,20");
    run(
        &mut session,
        "year.copyToNext",
        json!({"label": 2028, "cycles": [{"start": "2027-03-25", "end": "2027-04-30"}]}),
    )?;

    let overview = session.overview();
    let year = session.fiscal_year().ok_or("no year loaded")?;
    println!(
        "now showing {:?} ({:?}): {} accounts, {} sections, {} templates; {} years listed",
        overview.fiscal_year,
        overview.year_state,
        year.config().accounts.len(),
        year.config().sections.len(),
        year.config().templates.len(),
        session.years().len(),
    );
    if overview.fiscal_year != Some(2028) || year.config().templates.len() != 1 {
        return Err("the copy is not what was configured".into());
    }
    if session.dispatch("year.start", &json!({})).is_ok() {
        return Err("2028 started before 2027 was over".into());
    }

    // 2027 ends: the second statement (the book and the second parcel) is paid, and the last
    // two cycles close at the computed balance.
    let year_id = |session: &Session, label: i32| -> Res<String> {
        session
            .years()
            .iter()
            .find(|y| y.label == label)
            .map(|y| y.id.to_string())
            .ok_or_else(|| format!("no year {label}").into())
    };
    let id = year_id(&session, 2027)?;
    run(&mut session, "year.open", json!({"id": id}))?;
    let second = session
        .year_data()
        .and_then(|data| data.statements.iter().find(|s| s.paid().is_none()))
        .map(|s| s.id().to_string())
        .ok_or("no second statement")?;
    run(
        &mut session,
        "statement.pay",
        json!({"id": second, "date": "2027-03-10"}),
    )?;
    let checking_id = AccountId::new(uuid::Uuid::parse_str(&checking)?);
    let fund_id = AccountId::new(uuid::Uuid::parse_str(&fund)?);
    for cycle in [1, 2] {
        let bank = session.balance(checking_id, cycle)?.to_decimal_string();
        run(
            &mut session,
            "cycle.close",
            json!({"cycle": cycle, "account": checking, "bankBalance": bank}),
        )?;
    }
    let closing = session.balance(checking_id, usize::MAX)?;
    let fund_closing = session.balance(fund_id, usize::MAX)?;
    // 7.086,20 − 45,00 − 150,00 (the second statement).
    if closing.minor() != 689_120 {
        return Err(format!("2027 closed at {}", closing.to_decimal_string()).into());
    }

    // 2028 shows what it will receive, then starts.
    let id = year_id(&session, 2028)?;
    run(&mut session, "year.open", json!({"id": id}))?;
    let account_named = |session: &Session, name: &str| -> Res<AccountId> {
        session
            .fiscal_year()
            .and_then(|y| y.config().accounts.iter().find(|a| a.name == name))
            .map(|a| a.id)
            .ok_or_else(|| format!("no account {name}").into())
    };
    let checking_28 = account_named(&session, "Conta principal")?;
    let fund_28 = account_named(&session, "Fundo de Reserva")?;
    if session.previous_year_label() != Some(2027)
        || session.carried_opening(checking_28) != Some(closing)
        || session.carried_opening(fund_28) != Some(fund_closing)
    {
        return Err("2028 does not show the balances 2027 hands over".into());
    }
    run(&mut session, "year.start", json!({}))?;
    let year = session.fiscal_year().ok_or("no year loaded")?;
    let opening = |id: AccountId| year.config().account(id).map(|a| a.opening_balance);
    if session.overview().year_state != Some(oeconomicae_model::YearState::Operating)
        || opening(checking_28) != Some(closing)
        || opening(fund_28) != Some(fund_closing)
    {
        return Err("2028 did not open with 2027's closing balances".into());
    }
    let carried: Vec<String> = session
        .year_data()
        .map(|data| {
            data.entries
                .iter()
                .filter_map(|e| e.installment.map(|(_, i)| (e, i)))
                .map(|(e, i)| {
                    format!(
                        "{} {}/{} in cycle {} on {}",
                        e.description,
                        i.number(),
                        i.count(),
                        e.cycle.saturating_add(1),
                        e.date
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    if carried != ["Geladeira 3/3 in cycle 1 on 2027-01-06"] {
        return Err(format!("2028 carried {carried:?}").into());
    }
    println!(
        "2028 started: opening R$ {} and R$ {}; carried {carried:?}",
        closing.to_decimal_string(),
        fund_closing.to_decimal_string()
    );

    // A card purchase from 2027's last cycle is paid, and recorded, in 2028's first cycle.
    let credit_28 = session
        .fiscal_year()
        .and_then(|y| y.config().sections.iter().find(|s| s.name == "Crédito"))
        .map(|s| s.id.to_string())
        .ok_or("no Crédito in 2028")?;
    run(
        &mut session,
        "entry.add",
        json!({"section": credit_28, "cycle": 0, "date": "2027-03-20", "description": "Presente",
               "flow": "out", "planned": "60.00"}),
    )?;
    entry_id(&session, "Presente")?;
    println!("a purchase of 20-Mar-2027 is recorded in 2028");

    // A second person joins as a member and does the day to day.
    let member_email = format!("member-{stamp}@example.test");
    run(
        &mut session,
        "member.invite",
        json!({"email": member_email}),
    )?;
    let mut member = Session::new(
        clock,
        Arc::new(RunIds(stamp.wrapping_add(1), AtomicU64::new(1))),
        Some(client),
    );
    run(
        &mut member,
        "auth.signUp",
        json!({"email": member_email, "password": password}),
    )?;
    let invite = member
        .pending_invites()
        .first()
        .map(|i| i.id.to_string())
        .ok_or("the member sees no invitation")?;
    run(&mut member, "invite.accept", json!({"id": invite}))?;
    if member.is_owner() || member.household().is_none() {
        return Err("the member did not join as a member".into());
    }
    let year_2028 = member
        .years()
        .iter()
        .find(|y| y.label == 2028)
        .map(|y| y.id.to_string())
        .ok_or("the member does not see 2028")?;
    run(&mut member, "year.open", json!({"id": year_2028}))?;
    let principal_28 = member
        .fiscal_year()
        .and_then(|y| y.config().sections.iter().find(|s| s.name == "Principal"))
        .map(|s| s.id.to_string())
        .ok_or("no Principal in 2028")?;
    run(
        &mut member,
        "entry.add",
        json!({"section": principal_28, "cycle": 0, "date": "2027-04-05", "description": "Feira",
               "flow": "out", "planned": "85.00"}),
    )?;
    match member.check_enabled("cycle.close") {
        Err(err) if err.to_string().contains("só o dono") => {}
        other => return Err(format!("a member could close a cycle: {other:?}").into()),
    }
    run(&mut session, "year.open", json!({"id": year_2028}))?;
    let feira = EntryId::new(uuid::Uuid::parse_str(&entry_id(&session, "Feira")?)?);
    let author = session
        .entry_authorship(feira)
        .and_then(|a| a.created.by)
        .ok_or("no author for the member's entry")?;
    if author != member_email {
        return Err(format!("the entry says it was created by {author}").into());
    }
    println!(
        "{} members; the member's entry reads “criado por {author}”",
        session.household().map_or(0, |h| h.members.len())
    );
    Ok(())
}
