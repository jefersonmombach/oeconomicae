use std::sync::{Arc, Mutex};

use oeconomicae_storage::*;
use serde_json::{Value, json};

/// Records each request and answers it at once with a canned response.
#[derive(Debug)]
struct Fake {
    sent: Mutex<Vec<HttpRequest>>,
    reply: Result<HttpResponse, StorageError>,
}

impl HttpTransport for Fake {
    fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>) {
        self.sent.lock().unwrap().push(request);
        on_done(self.reply.clone());
    }
}

fn fake(status: u16, body: &str) -> Arc<Fake> {
    Arc::new(Fake {
        sent: Mutex::new(Vec::new()),
        reply: Ok(HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
        }),
    })
}

fn client(transport: &Arc<Fake>) -> SupabaseClient {
    SupabaseClient::new(
        SupabaseConfig {
            url: "https://demo.supabase.test".to_string(),
            anon_key: "sb_publishable_test".to_string(),
        },
        transport.clone(),
    )
}

/// Runs a call and returns what its callback received.
fn outcome<T: Send + 'static>(call: impl FnOnce(OnDone<T>)) -> Result<T, StorageError> {
    let slot = Arc::new(Mutex::new(None));
    let writer = slot.clone();
    call(Box::new(move |result| {
        *writer.lock().unwrap() = Some(result)
    }));
    let result = slot.lock().unwrap().take();
    result.expect("the callback ran")
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

#[test]
fn sign_in_posts_the_password_grant_and_reads_the_session() {
    let transport = fake(
        200,
        r#"{"access_token":"tok","refresh_token":"ref","user":{"id":"u-1","email":"ana@example.test"}}"#,
    );
    let session = outcome(|done| {
        client(&transport).sign_in_with_password(" ana@example.test ", "segredo", done)
    })
    .unwrap();
    assert_eq!(session.access_token, "tok");
    assert_eq!(session.email, "ana@example.test");

    let sent = transport.sent.lock().unwrap();
    let request = &sent[0];
    assert_eq!(request.method, Method::Post);
    assert_eq!(
        request.url,
        "https://demo.supabase.test/auth/v1/token?grant_type=password"
    );
    assert_eq!(header(request, "apikey"), Some("sb_publishable_test"));
    // A publishable key is not a JWT, so it does not go as the bearer.
    assert_eq!(header(request, "Authorization"), None);
    let body: Value = serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"email": "ana@example.test", "password": "segredo"})
    );
}

#[test]
fn refresh_posts_the_refresh_grant_and_reads_the_new_session() {
    let transport = fake(
        200,
        r#"{"access_token":"tok-2","refresh_token":"ref-2","expires_in":3600,"user":{"id":"u-1","email":"ana@example.test"}}"#,
    );
    let session = outcome(|done| client(&transport).refresh_session("ref-1", done)).unwrap();
    assert_eq!(session.access_token, "tok-2");
    assert_eq!(session.refresh_token, "ref-2");
    assert_eq!(session.expires_in, 3600);

    let sent = transport.sent.lock().unwrap();
    let request = &sent[0];
    assert_eq!(request.method, Method::Post);
    assert_eq!(
        request.url,
        "https://demo.supabase.test/auth/v1/token?grant_type=refresh_token"
    );
    assert_eq!(header(request, "apikey"), Some("sb_publishable_test"));
    let body: Value = serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
    assert_eq!(body, json!({"refresh_token": "ref-1"}));
}

#[test]
fn a_bad_refresh_token_never_reaches_the_network() {
    let transport = fake(200, "{}");
    for token in ["", &*"r".repeat(5000)] {
        assert!(matches!(
            outcome(|done| client(&transport).refresh_session(token, done)),
            Err(StorageError::AuthFailed(_))
        ));
    }
    assert!(transport.sent.lock().unwrap().is_empty());
}

#[test]
fn sign_out_revokes_the_session_on_the_server() {
    let transport = fake(204, "");
    assert_eq!(
        outcome(|done| client(&transport).sign_out("user-token", done)),
        Ok(())
    );
    let sent = transport.sent.lock().unwrap();
    assert_eq!(sent[0].method, Method::Post);
    assert_eq!(
        sent[0].url,
        "https://demo.supabase.test/auth/v1/logout?scope=local"
    );
    assert_eq!(header(&sent[0], "Authorization"), Some("Bearer user-token"));

    let expired = fake(401, r#"{"msg":"invalid JWT"}"#);
    assert!(matches!(
        outcome(|done| client(&expired).sign_out("old", done)),
        Err(StorageError::AuthFailed(_))
    ));
}

#[test]
fn sign_in_reports_the_servers_message() {
    let transport = fake(
        400,
        r#"{"error":"invalid_grant","error_description":"Invalid login credentials"}"#,
    );
    let err = outcome(|done| client(&transport).sign_in_with_password("a@b.test", "x", done))
        .unwrap_err();
    assert_eq!(
        err,
        StorageError::AuthFailed("Invalid login credentials".to_string())
    );
}

#[test]
fn bad_sign_in_input_never_reaches_the_network() {
    let transport = fake(200, "{}");
    for (email, password) in [
        ("", "x"),
        ("   ", "x"),
        ("a@b.test", ""),
        (&*"a".repeat(10_000), "x"),
        ("a@b.test", &*"p".repeat(10_000)),
    ] {
        let result =
            outcome(|done| client(&transport).sign_in_with_password(email, password, done));
        assert!(matches!(result, Err(StorageError::AuthFailed(_))));
    }
    assert!(transport.sent.lock().unwrap().is_empty());
}

#[test]
fn rest_reads_a_table_as_the_user_with_encoded_filters() {
    let transport = fake(200, r#"[{"id":"y-1","label":2027}]"#);
    let rows = outcome(|done| {
        client(&transport).rest(
            "user-token",
            Method::Get,
            "fiscal_years",
            &[
                ("select", "*"),
                ("label", "eq.2027"),
                ("or", "(a.eq.1,b.eq.2)"),
            ],
            None,
            done,
        )
    })
    .unwrap();
    assert_eq!(rows, json!([{"id": "y-1", "label": 2027}]));

    let sent = transport.sent.lock().unwrap();
    let request = &sent[0];
    assert_eq!(
        request.url,
        "https://demo.supabase.test/rest/v1/fiscal_years?select=%2A&label=eq.2027&or=%28a.eq.1%2Cb.eq.2%29"
    );
    assert_eq!(header(request, "Authorization"), Some("Bearer user-token"));
    assert_eq!(header(request, "apikey"), Some("sb_publishable_test"));
    assert_eq!(header(request, "Prefer"), None);
    assert_eq!(request.body, None);
}

#[test]
fn rest_writes_ask_for_the_affected_rows() {
    let transport = fake(201, r#"[{"id":"e-1"}]"#);
    let row = json!({"description": "Mercado", "planned": 234.5});
    let inserted = outcome(|done| {
        client(&transport).rest("t", Method::Post, "entries", &[], Some(&row), done)
    })
    .unwrap();
    assert_eq!(inserted, json!([{"id": "e-1"}]));
    let sent = transport.sent.lock().unwrap();
    assert_eq!(header(&sent[0], "Prefer"), Some("return=representation"));
    assert_eq!(header(&sent[0], "Content-Type"), Some("application/json"));
    assert_eq!(
        serde_json::from_slice::<Value>(sent[0].body.as_deref().unwrap()).unwrap(),
        row
    );
}

#[test]
fn rpc_posts_named_arguments_and_maps_database_errors() {
    let transport = fake(
        400,
        r#"{"code":"P0001","message":"the bank balance differs from the computed balance by -12.50","hint":"Give a reason to record the difference as an adjustment.","details":null}"#,
    );
    let args = json!({"p_cycle": "c-1", "p_account": "a-1", "p_bank_balance": 7253.0});
    let err = outcome(|done| client(&transport).rpc("t", "close_cycle", &args, done)).unwrap_err();
    assert_eq!(
        err,
        StorageError::Api {
            status: 400,
            code: Some("P0001".to_string()),
            message: "the bank balance differs from the computed balance by -12.50 \
                      (Give a reason to record the difference as an adjustment.)"
                .to_string(),
        }
    );
    let sent = transport.sent.lock().unwrap();
    assert_eq!(
        sent[0].url,
        "https://demo.supabase.test/rest/v1/rpc/close_cycle"
    );
    assert_eq!(sent[0].method, Method::Post);
}

#[test]
fn empty_and_malformed_responses() {
    let no_content = fake(204, "");
    assert_eq!(
        outcome(|done| client(&no_content).rpc("t", "start_fiscal_year", &json!({}), done)),
        Ok(Value::Null)
    );
    let garbage = fake(200, "<html>");
    assert!(matches!(
        outcome(|done| client(&garbage).rest("t", Method::Get, "entries", &[], None, done)),
        Err(StorageError::InvalidResponse(_))
    ));
    let gateway = fake(502, "Bad Gateway");
    assert!(matches!(
        outcome(|done| client(&gateway).rest("t", Method::Get, "entries", &[], None, done)),
        Err(StorageError::Api {
            status: 502,
            code: None,
            ..
        })
    ));
}

#[test]
fn transport_errors_reach_the_caller() {
    let transport = Arc::new(Fake {
        sent: Mutex::new(Vec::new()),
        reply: Err(StorageError::Network("offline".to_string())),
    });
    assert_eq!(
        outcome(|done| client(&transport).rpc("t", "close_cycle", &json!({}), done)),
        Err(StorageError::Network("offline".to_string()))
    );
}

#[test]
fn hostile_table_and_function_names_never_reach_the_network() {
    let transport = fake(200, "[]");
    for name in [
        "",
        "Entries",
        "entries;drop",
        "../auth/v1/admin",
        "entries?select=*",
        "rpc/close_cycle",
        "1entries",
        &"a".repeat(64),
    ] {
        assert!(matches!(
            outcome(|done| client(&transport).rest("t", Method::Get, name, &[], None, done)),
            Err(StorageError::InvalidRequest(_))
        ));
        assert!(matches!(
            outcome(|done| client(&transport).rpc("t", name, &json!({}), done)),
            Err(StorageError::InvalidRequest(_))
        ));
    }
    assert!(transport.sent.lock().unwrap().is_empty());
}

#[test]
fn request_debug_output_hides_secrets() {
    let request = HttpRequest {
        method: Method::Post,
        url: "https://demo.supabase.test/auth/v1/token".to_string(),
        headers: vec![(
            "Authorization".to_string(),
            "Bearer secret-token".to_string(),
        )],
        body: Some(br#"{"password":"segredo"}"#.to_vec()),
    };
    let printed = format!("{request:?}");
    assert!(printed.contains("Authorization"));
    assert!(!printed.contains("secret-token"));
    assert!(!printed.contains("segredo"));
}

#[test]
fn sign_up_reads_the_session_when_the_account_is_ready_and_none_when_it_must_be_confirmed() {
    let ready = fake(
        200,
        r#"{"access_token":"tok","refresh_token":"ref","user":{"id":"u-9","email":"bia@example.test"}}"#,
    );
    let session = outcome(|done| client(&ready).sign_up(" bia@example.test ", "segredo", done))
        .unwrap()
        .unwrap();
    assert_eq!(session.user_id, "u-9");
    let sent = ready.sent.lock().unwrap();
    assert_eq!(sent[0].url, "https://demo.supabase.test/auth/v1/signup");
    let body: Value = serde_json::from_slice(sent[0].body.as_deref().unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"email": "bia@example.test", "password": "segredo"})
    );

    let to_confirm = fake(
        200,
        r#"{"id":"u-9","email":"bia@example.test","confirmation_sent_at":"2026-12-04T10:00:00Z"}"#,
    );
    assert_eq!(
        outcome(|done| client(&to_confirm).sign_up("bia@example.test", "segredo", done)),
        Ok(None)
    );

    let refused = fake(
        422,
        r#"{"code":422,"msg":"Password should be at least 6 characters"}"#,
    );
    assert_eq!(
        outcome(|done| client(&refused).sign_up("bia@example.test", "123", done)),
        Err(StorageError::AuthFailed(
            "Password should be at least 6 characters".to_string()
        ))
    );
    assert!(matches!(
        outcome(|done| client(&refused).sign_up("bia@example.test", "", done)),
        Err(StorageError::AuthFailed(_))
    ));
    assert_eq!(
        refused.sent.lock().unwrap().len(),
        1,
        "an empty password is never sent"
    );
}

#[test]
fn the_household_lists_the_owner_first_then_members_and_invitations_by_date() {
    let transport = fake(
        200,
        &json!([{
            "id": "00000000-0000-0000-0000-0000000000a1",
            "name": "Casa",
            "household_members": [
                {"user_id": "u-3", "role": "member", "email": "caio@example.test",
                 "created_at": "2026-12-04T12:00:00+00:00"},
                {"user_id": "u-2", "role": "member", "email": "bia@example.test",
                 "created_at": "2026-12-04T11:00:00+00:00"},
                {"user_id": "u-1", "role": "owner", "email": "ana@example.test",
                 "created_at": "2026-12-04T13:00:00+00:00"}
            ],
            "household_invites": [
                {"id": "00000000-0000-0000-0000-0000000000b2", "email": "duda@example.test",
                 "created_at": "2026-12-04T15:00:00.5+00:00"},
                {"id": "00000000-0000-0000-0000-0000000000b1", "email": "edu@example.test",
                 "created_at": "2026-12-04T14:00:00+00:00"}
            ]
        }])
        .to_string(),
    );
    let households = outcome(|done| client(&transport).list_households("tok", done)).unwrap();
    let [household] = households.as_slice() else {
        panic!("one household");
    };
    assert_eq!(household.name, "Casa");
    let members: Vec<(&str, MemberRole)> = household
        .members
        .iter()
        .map(|m| (m.email.as_str(), m.role))
        .collect();
    assert_eq!(
        members,
        [
            ("ana@example.test", MemberRole::Owner),
            ("bia@example.test", MemberRole::Member),
            ("caio@example.test", MemberRole::Member)
        ]
    );
    let invites: Vec<&str> = household.invites.iter().map(|i| i.email.as_str()).collect();
    assert_eq!(invites, ["edu@example.test", "duda@example.test"]);
    let sent = transport.sent.lock().unwrap();
    assert!(sent[0].url.contains("household_members"), "{}", sent[0].url);

    let unknown_role = fake(
        200,
        r#"[{"id":"00000000-0000-0000-0000-0000000000a1","name":"Casa","household_invites":[],
            "household_members":[{"user_id":"u-1","role":"admin","email":null,
            "created_at":"2026-12-04T13:00:00+00:00"}]}]"#,
    );
    assert!(matches!(
        outcome(|done| client(&unknown_role).list_households("tok", done)),
        Err(StorageError::InvalidResponse(_))
    ));
}

#[test]
fn my_invites_calls_the_function_and_reads_who_invited() {
    let transport = fake(
        200,
        r#"[{"id":"00000000-0000-0000-0000-0000000000b1","household_name":"Casa",
             "invited_by":"ana@example.test","created_at":"2026-12-04T14:00:00+00:00"}]"#,
    );
    let invites = outcome(|done| client(&transport).my_invites("tok", done)).unwrap();
    assert_eq!(invites.len(), 1);
    assert_eq!(invites[0].household_name, "Casa");
    assert_eq!(invites[0].invited_by.as_deref(), Some("ana@example.test"));
    let sent = transport.sent.lock().unwrap();
    assert_eq!(
        sent[0].url,
        "https://demo.supabase.test/rest/v1/rpc/my_invites"
    );
}
