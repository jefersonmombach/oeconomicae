//! Household members: creating an account, invitations, what only the owner does, and who
//! created and changed each entry.

use oeconomicae_engine::{EngineError, Session, SessionEvent, Value};
use oeconomicae_storage::HttpRequest;
use oeconomicae_time::{CivilDate, LocalDateTime};
use serde_json::json;

use crate::support::{
    ANA, BIA, CHECKING, FakeTransport, HOUSEHOLD, INVITE, ManualClock, PRINCIPAL, YEAR_2027,
    configured, configured_at, session_json, with_year_as, year_2027,
};

const LIGHT: &str = "00000000-0000-0000-0000-000000000051";
const RENT: &str = "00000000-0000-0000-0000-000000000052";
const OLD: &str = "00000000-0000-0000-0000-000000000053";

fn sent(transport: &FakeTransport) -> Vec<HttpRequest> {
    transport.sent.lock().unwrap().clone()
}

fn body(request: &HttpRequest) -> Value {
    serde_json::from_slice(request.body.as_deref().unwrap()).unwrap()
}

fn disabled_reason(session: &Session, id: &str) -> String {
    match session.check_enabled(id) {
        Err(EngineError::CommandDisabled { reason, .. }) => reason,
        other => panic!("{id} should be disabled: {other:?}"),
    }
}

#[test]
fn creating_an_account_signs_in_or_waits_for_the_e_mail_confirmation() {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    session
        .dispatch(
            "auth.signUp",
            &json!({"email": " bia@example.test ", "password": "segredo"}),
        )
        .unwrap();
    assert!(session.is_busy());
    assert!(sent(&transport)[0].url.ends_with("/auth/v1/signup"));
    transport.answer(200, r#"{"id":"u-9","email":"bia@example.test"}"#);
    assert_eq!(
        session.poll(),
        vec![SessionEvent::ConfirmationSent(
            "bia@example.test".to_string()
        )]
    );
    assert!(!session.overview().supabase_connected);
    assert!(!session.is_busy());

    session
        .dispatch(
            "auth.signUp",
            &json!({"email": "bia@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    assert_eq!(session.poll(), vec![SessionEvent::SignedIn]);
    assert!(
        sent(&transport)
            .last()
            .unwrap()
            .url
            .contains("/rest/v1/households")
    );
    assert!(matches!(
        session.dispatch(
            "auth.signUp",
            &json!({"email": "bia@example.test", "password": "segredo"})
        ),
        Err(EngineError::CommandDisabled { .. })
    ));
}

#[test]
fn someone_without_a_household_sees_their_invitations_and_accepts_one() {
    let transport = FakeTransport::holding();
    let mut session = configured(transport.clone());
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    session.poll();
    transport.answer(200, "[]");
    assert_eq!(session.poll(), vec![]);
    assert!(
        sent(&transport)
            .last()
            .unwrap()
            .url
            .ends_with("/rest/v1/rpc/my_invites")
    );
    transport.answer(
        200,
        &json!([{"id": INVITE, "household_name": "Casa", "invited_by": "bia@example.test",
                 "created_at": "2026-12-03T10:00:00+00:00"}])
        .to_string(),
    );
    assert_eq!(session.poll(), vec![SessionEvent::NoHousehold]);
    let invites = session.pending_invites();
    assert_eq!(invites.len(), 1);
    assert_eq!(invites[0].household_name, "Casa");

    assert!(matches!(
        session.dispatch("invite.accept", &json!({"id": HOUSEHOLD})),
        Err(EngineError::InvalidParams(_))
    ));
    session
        .dispatch("invite.accept", &json!({"id": INVITE}))
        .unwrap();
    let request = sent(&transport).pop().unwrap();
    assert!(request.url.ends_with("/rest/v1/rpc/accept_invite"));
    assert_eq!(body(&request), json!({"p_id": INVITE}));
    transport.answer(200, &json!(HOUSEHOLD).to_string());
    assert_eq!(session.poll(), vec![SessionEvent::Saved]);
    // The household is read again: now Ana is in it, as a member.
    assert!(
        sent(&transport)
            .last()
            .unwrap()
            .url
            .contains("/rest/v1/households")
    );
    transport.answer(200, &crate::support::households("member"));
    session.poll();
    assert!(session.overview().has_household);
    assert!(!session.is_owner());
    assert!(session.pending_invites().is_empty());
    assert!(session.check_enabled("invite.accept").is_err());
}

/// Answers the reload after a write: the household, the year list, then the year shown (2027).
fn reload(session: &mut Session, transport: &FakeTransport) {
    transport.answer(200, &crate::support::households("owner"));
    session.poll();
    transport.answer(200, &crate::support::years_list("operating"));
    session.poll();
    let last = sent(transport).pop().unwrap();
    assert!(
        last.url.ends_with(&format!("id=eq.{YEAR_2027}")),
        "{}",
        last.url
    );
    transport.answer(200, &year_2027("operating", true));
    session.poll();
    assert!(!session.is_busy());
    transport.sent.lock().unwrap().clear();
}

#[test]
fn the_owner_invites_withdraws_and_removes() {
    let (mut session, transport) =
        with_year_as("owner", "operating", &year_2027("operating", true));
    assert!(session.is_owner());
    // The others in the family: not the signed-in user, nor who was only invited.
    assert_eq!(session.other_members_emails(), ["bia@example.test"]);
    let household = session.household().unwrap();
    assert_eq!(household.members.len(), 2);
    assert_eq!(household.invites.len(), 1);

    for (email, why) in [
        ("caio@example.test", "já foi convidado"),
        ("BIA@example.test", "já faz parte"),
        ("sem-arroba", "inválido"),
        ("a@b@example.test", "inválido"),
        ("duda @example.test", "inválido"),
    ] {
        match session.dispatch("member.invite", &json!({"email": email})) {
            Err(EngineError::InvalidParams(msg)) => assert!(msg.contains(why), "{email}: {msg}"),
            other => panic!("{email}: {other:?}"),
        }
    }
    assert!(sent(&transport).is_empty());

    session
        .dispatch("member.invite", &json!({"email": " Duda@Example.test "}))
        .unwrap();
    let request = sent(&transport).pop().unwrap();
    assert!(request.url.ends_with("/rest/v1/rpc/invite_member"));
    assert_eq!(body(&request), json!({"p_email": "duda@example.test"}));
    transport.answer(200, "\"00000000-0000-0000-0000-0000000000c2\"");
    assert_eq!(session.poll(), vec![SessionEvent::Saved]);
    // The household, the year list and the year shown are read again.
    reload(&mut session, &transport);

    session
        .dispatch("member.cancelInvite", &json!({"id": INVITE}))
        .unwrap();
    let request = sent(&transport).pop().unwrap();
    assert!(request.url.ends_with("/rest/v1/rpc/cancel_invite"));
    assert_eq!(body(&request), json!({"p_id": INVITE}));
    transport.answer(200, "null");
    session.poll();
    reload(&mut session, &transport);

    match session.dispatch("member.remove", &json!({"userId": ANA})) {
        Err(EngineError::InvalidParams(msg)) => assert!(msg.contains("dono"), "{msg}"),
        other => panic!("{other:?}"),
    }
    session
        .dispatch("member.remove", &json!({"userId": BIA}))
        .unwrap();
    let request = sent(&transport).pop().unwrap();
    assert!(request.url.ends_with("/rest/v1/rpc/remove_member"));
    assert_eq!(body(&request), json!({"p_user": BIA}));
}

#[test]
fn a_member_does_the_day_to_day_but_not_the_owners_part() {
    let (session, _) = with_year_as("member", "operating", &year_2027("operating", true));
    assert!(!session.is_owner());
    for id in [
        "year.create",
        "year.copyToNext",
        "cycle.close",
        "member.invite",
        "member.cancelInvite",
        "member.remove",
    ] {
        assert!(disabled_reason(&session, id).contains("só o dono"), "{id}");
    }
    for id in [
        "entry.add",
        "transfer.add",
        "budget.set",
        "statement.create",
        "year.open",
    ] {
        assert!(session.check_enabled(id).is_ok(), "{id}");
    }

    let (session, _) = with_year_as("member", "configuring", &year_2027("configuring", true));
    for id in [
        "year.setCycles",
        "year.start",
        "account.save",
        "section.save",
        "template.save",
    ] {
        assert!(disabled_reason(&session, id).contains("só o dono"), "{id}");
    }
    let (session, _) = with_year_as("owner", "configuring", &year_2027("configuring", true));
    for id in [
        "year.setCycles",
        "year.start",
        "account.save",
        "section.save",
    ] {
        assert!(session.check_enabled(id).is_ok(), "{id}");
    }
}

#[test]
fn an_entry_says_who_created_and_changed_it_in_local_time() {
    let mut year: Value = serde_json::from_str(&year_2027("operating", true)).unwrap();
    let entry = |id: &str, description: &str, created: Value, updated: Value| {
        json!({"id": id, "cycle_id": "00000000-0000-0000-0000-000000000002",
               "section_id": PRINCIPAL, "date": "2026-12-28",
               "description": description, "flow": "out", "planned": "400.00",
               "settled_amount": null, "settled_at": null, "statement_id": null,
               "installment_plan_id": null, "installment_number": null,
               "installment_count": null,
               "created_by": created[0], "created_at": created[1],
               "updated_by": updated[0], "updated_at": updated[1]})
    };
    year[0]["entries"] = json!([
        entry(
            LIGHT,
            "Luz",
            json!([ANA, "2026-12-28T01:15:00.5+00:00"]),
            json!([BIA, "2026-12-29T14:40:00+00:00"])
        ),
        entry(
            RENT,
            "Aluguel",
            json!([BIA, "2026-12-28T12:00:00+00:00"]),
            json!([BIA, "2026-12-28T12:00:00+00:00"])
        ),
        entry(
            OLD,
            "Antigo",
            json!([null, "2026-12-01T12:00:00+00:00"]),
            json!([
                "00000000-0000-0000-0000-0000000000ee",
                "2026-12-02T12:00:00+00:00"
            ])
        ),
    ]);
    let transport = FakeTransport::holding();
    // Brasília time (UTC-3).
    let mut session = configured_at(transport.clone(), ManualClock::at(0));
    session
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    transport.answer(200, &session_json("tok", "ref"));
    session.poll();
    transport.answer(200, &crate::support::households("owner"));
    session.poll();
    transport.answer(200, &crate::support::years_list("operating"));
    session.poll();
    transport.answer(200, &year.to_string());
    session.poll();
    assert_eq!(session.overview().fiscal_year, Some(2027));

    let at = |d: u8, hour: u8, minute: u8| LocalDateTime {
        date: CivilDate::new(2026, 12, d).unwrap(),
        hour,
        minute,
    };
    let id = |text: &str| oeconomicae_model::EntryId::new(uuid::Uuid::parse_str(text).unwrap());

    let light = session.entry_authorship(id(LIGHT)).unwrap();
    assert_eq!(light.created.by.as_deref(), Some("ana@example.test"));
    assert_eq!(light.created.at, at(27, 22, 15));
    let changed = light.changed.unwrap();
    assert_eq!(changed.by.as_deref(), Some("bia@example.test"));
    assert_eq!(changed.at, at(29, 11, 40));

    let rent = session.entry_authorship(id(RENT)).unwrap();
    assert_eq!(rent.created.by.as_deref(), Some("bia@example.test"));
    assert_eq!(rent.changed, None, "never changed since created");

    let old = session.entry_authorship(id(OLD)).unwrap();
    assert_eq!(old.created.by, None, "a row from before authorship");
    assert_eq!(
        old.changed.unwrap().by,
        None,
        "someone the household list does not hold"
    );

    // So the household is read again, and someone who joined since is named.
    assert!(session.is_busy());
    assert!(
        sent(&transport)
            .last()
            .unwrap()
            .url
            .contains("/rest/v1/households")
    );
    let mut household: Value = serde_json::from_str(&crate::support::households("owner")).unwrap();
    household[0]["household_members"]
        .as_array_mut()
        .unwrap()
        .push(
            json!({"user_id": "00000000-0000-0000-0000-0000000000ee", "role": "member",
                     "email": "edu@example.test", "created_at": "2026-12-02T11:00:00+00:00"}),
        );
    transport.answer(200, &household.to_string());
    assert_eq!(session.poll(), vec![]);
    assert!(!session.is_busy());
    let old = session.entry_authorship(id(OLD)).unwrap();
    assert_eq!(old.changed.unwrap().by.as_deref(), Some("edu@example.test"));

    assert_eq!(session.entry_authorship(id(CHECKING)), None);
    session.dispatch("auth.signOut", &Value::Null).unwrap();
    assert_eq!(session.entry_authorship(id(LIGHT)), None);
}
