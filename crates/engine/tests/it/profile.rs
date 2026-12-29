//! The display preferences (theme, font size) kept in the user's Auth profile.

use oeconomicae_engine::{EngineError, FontSize, SessionEvent, SupabaseSession};
use oeconomicae_storage::Method;
use serde_json::json;

use crate::support::{FakeTransport, PROJECT_URL, SESSION_JSON, configured};

fn session(dark_theme: Option<bool>) -> SupabaseSession {
    SupabaseSession {
        access_token: "tok".to_string(),
        refresh_token: "ref".to_string(),
        user_id: "uid".to_string(),
        email: "user@example.com".to_string(),
        display_name: None,
        dark_theme,
        font_size: None,
        expires_in: 3600,
    }
}

#[test]
fn the_profile_theme_comes_with_the_sign_in() {
    let with_theme = SESSION_JSON.replace(r#""name":"Ana""#, r#""name":"Ana","theme":"dark""#);
    let mut signed = configured(FakeTransport::replying(200, &with_theme));
    signed
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    assert!(signed.poll().contains(&SessionEvent::SignedIn));
    assert_eq!(signed.overview().dark_theme, Some(true));
}

#[test]
fn choosing_a_theme_writes_it_to_the_profile_and_applies_at_once() {
    let transport = FakeTransport::holding();
    let mut signed = configured(transport.clone());
    signed.set_supabase_session(session(None)).unwrap();

    signed
        .dispatch("profile.setTheme", &json!({"dark": true}))
        .unwrap();
    assert_eq!(signed.overview().dark_theme, Some(true));
    assert!(signed.is_busy());
    {
        let sent = transport.sent.lock().unwrap();
        let request = sent.last().unwrap();
        assert_eq!(request.method, Method::Put);
        assert_eq!(request.url, format!("{PROJECT_URL}/auth/v1/user"));
        assert!(
            request
                .headers
                .contains(&("Authorization".to_string(), "Bearer tok".to_string()))
        );
        let body: serde_json::Value =
            serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
        assert_eq!(body, json!({"data": {"theme": "dark"}}));
    }
    transport.answer(200, "{}");
    assert_eq!(signed.poll(), vec![]);
    assert!(!signed.is_busy());
}

#[test]
fn a_theme_the_server_refuses_is_reported() {
    let transport = FakeTransport::replying(401, r#"{"msg":"invalid JWT"}"#);
    let mut signed = configured(transport);
    signed.set_supabase_session(session(Some(true))).unwrap();
    signed
        .dispatch("profile.setTheme", &json!({"dark": false}))
        .unwrap();
    assert!(matches!(
        signed.poll().as_slice(),
        [SessionEvent::PreferenceNotSaved(_)]
    ));
    // It still applies on this device until sign-out.
    assert_eq!(signed.overview().dark_theme, Some(false));
}

#[test]
fn the_theme_needs_a_sign_in_and_a_boolean() {
    let transport = FakeTransport::holding();
    let mut session_ = configured(transport.clone());
    assert!(matches!(
        session_.dispatch("profile.setTheme", &json!({"dark": true})),
        Err(EngineError::CommandDisabled { .. })
    ));
    session_.set_supabase_session(session(None)).unwrap();
    for params in [
        json!({"dark": "sim"}),
        json!({}),
        json!({"dark": true, "x": 1}),
    ] {
        assert!(matches!(
            session_.dispatch("profile.setTheme", &params),
            Err(EngineError::InvalidParams(_))
        ));
    }
    assert!(transport.sent.lock().unwrap().is_empty());
}

#[test]
fn the_profile_font_size_comes_with_the_sign_in() {
    let with_size = SESSION_JSON.replace(r#""name":"Ana""#, r#""name":"Ana","font_size":"large""#);
    let mut signed = configured(FakeTransport::replying(200, &with_size));
    signed
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    assert!(signed.poll().contains(&SessionEvent::SignedIn));
    assert_eq!(signed.overview().font_size, Some(FontSize::Large));
}

#[test]
fn choosing_a_font_size_writes_only_it_to_the_profile() {
    let transport = FakeTransport::holding();
    let mut signed = configured(transport.clone());
    signed.set_supabase_session(session(Some(true))).unwrap();

    signed
        .dispatch("profile.setFontSize", &json!({"size": "extra_large"}))
        .unwrap();
    assert_eq!(signed.overview().font_size, Some(FontSize::ExtraLarge));
    // The theme already chosen stays: Auth merges the keys sent into the profile.
    assert_eq!(signed.overview().dark_theme, Some(true));
    {
        let sent = transport.sent.lock().unwrap();
        let request = sent.last().unwrap();
        assert_eq!(request.method, Method::Put);
        assert_eq!(request.url, format!("{PROJECT_URL}/auth/v1/user"));
        let body: serde_json::Value =
            serde_json::from_slice(request.body.as_deref().unwrap()).unwrap();
        assert_eq!(body, json!({"data": {"font_size": "extra_large"}}));
    }
    transport.answer(200, "{}");
    assert_eq!(signed.poll(), vec![]);
    assert!(!signed.is_busy());
}

#[test]
fn the_medium_font_size_is_saved_and_comes_back_with_the_sign_in() {
    let transport = FakeTransport::holding();
    let mut signed = configured(transport.clone());
    signed.set_supabase_session(session(None)).unwrap();
    signed
        .dispatch("profile.setFontSize", &json!({"size": "medium"}))
        .unwrap();
    let sent: serde_json::Value = {
        let requests = transport.sent.lock().unwrap();
        serde_json::from_slice(requests.last().unwrap().body.as_deref().unwrap()).unwrap()
    };
    let saved = sent["data"]["font_size"].as_str().unwrap();

    let profile = format!(r#""name":"Ana","font_size":"{saved}""#);
    let answer = SESSION_JSON.replace(r#""name":"Ana""#, &profile);
    let mut signed = configured(FakeTransport::replying(200, &answer));
    signed
        .dispatch(
            "auth.signIn",
            &json!({"email": "ana@example.test", "password": "segredo"}),
        )
        .unwrap();
    signed.poll();
    assert_eq!(signed.overview().font_size, Some(FontSize::Medium));
}

#[test]
fn the_theme_and_the_font_size_save_at_the_same_time() {
    let transport = FakeTransport::holding();
    let mut signed = configured(transport.clone());
    signed.set_supabase_session(session(None)).unwrap();
    signed
        .dispatch("profile.setTheme", &json!({"dark": true}))
        .unwrap();
    signed
        .dispatch("profile.setFontSize", &json!({"size": "small"}))
        .unwrap();
    transport.answer_first(200, "{}");
    signed.poll();
    // One answer is still on its way.
    assert!(signed.is_busy());
    transport.answer_first(200, "{}");
    signed.poll();
    assert!(!signed.is_busy());
}

#[test]
fn the_font_size_needs_a_sign_in_and_a_known_size() {
    let transport = FakeTransport::holding();
    let mut session_ = configured(transport.clone());
    assert!(matches!(
        session_.dispatch("profile.setFontSize", &json!({"size": "large"})),
        Err(EngineError::CommandDisabled { .. })
    ));
    session_.set_supabase_session(session(None)).unwrap();
    for params in [
        json!({"size": "huge"}),
        json!({"size": 2}),
        json!({}),
        json!({"size": "large", "x": 1}),
    ] {
        assert!(matches!(
            session_.dispatch("profile.setFontSize", &params),
            Err(EngineError::InvalidParams(_))
        ));
    }
    assert!(transport.sent.lock().unwrap().is_empty());
}
