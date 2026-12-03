//! Exercises the native transport against the local Supabase stack: sign up a synthetic user,
//! sign in, call RPC and PostgREST, read back a database error, refresh the session, sign out
//! and check the revoked refresh token is refused.
//!
//! ```sh
//! supabase start
//! eval "$(supabase status -o env | grep -E '^(API_URL|PUBLISHABLE_KEY)=')"
//! API_URL=$API_URL PUBLISHABLE_KEY=$PUBLISHABLE_KEY cargo run -p oeconomicae-storage --example local_stack
//! ```
//!
//! Refuses any URL that is not on this machine, so it never writes to a real project.

use std::env;
use std::error::Error;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oeconomicae_storage::{
    HttpRequest, Method, OnDone, StorageError, SupabaseClient, SupabaseConfig, platform_transport,
};
use serde_json::{Value, json};

/// Runs a call and waits for its callback.
fn wait<T: Send + 'static>(call: impl FnOnce(OnDone<T>)) -> Result<T, Box<dyn Error>> {
    let (tx, rx) = mpsc::channel();
    call(Box::new(move |result| {
        let _ = tx.send(result);
    }));
    Ok(rx.recv_timeout(Duration::from_secs(30))??)
}

fn main() -> Result<(), Box<dyn Error>> {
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

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let email = format!("smoke-{stamp}@example.test");
    let password = format!("pw-{stamp}-local");

    // Sign-up is not part of the app; it goes through the transport directly.
    let signup_body = serde_json::to_vec(&json!({"email": email, "password": password}))?;
    let signup = wait(|done| {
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
    println!("sign-up: HTTP {}", signup.status);

    let session = wait(|done| client.sign_in_with_password(&email, &password, done))?;
    println!("sign-in: user {}", session.user_id);
    let token = session.access_token.as_str();

    let household = wait(|done| {
        client.rpc(
            token,
            "create_household",
            &json!({"p_name": "Casa de teste"}),
            done,
        );
    })?;
    println!("rpc create_household: {household}");

    let inserted = wait(|done| {
        client.rest(
            token,
            Method::Post,
            "fiscal_years",
            &[("select", "id,label,state")],
            Some(&json!({"household_id": household, "label": 2027})),
            done,
        );
    })?;
    println!("rest insert fiscal_years: {inserted}");

    let rows = wait(|done| {
        client.rest(
            token,
            Method::Get,
            "fiscal_years",
            &[("select", "label,state"), ("label", "eq.2027")],
            None,
            done,
        );
    })?;
    println!("rest select fiscal_years: {rows}");

    let year = inserted
        .get(0)
        .and_then(|row| row.get("id"))
        .cloned()
        .unwrap_or(Value::Null);
    match wait(|done| client.rpc(token, "start_fiscal_year", &json!({"p_year": year}), done)) {
        Err(err) => {
            let err = err.downcast::<StorageError>()?;
            println!("rpc start_fiscal_year refused, as expected: {err:?}");
        }
        Ok(value) => return Err(format!("a year without cycles started: {value}").into()),
    }

    let refreshed = wait(|done| client.refresh_session(&session.refresh_token, done))?;
    println!(
        "refresh: new tokens {}, expires in {} s",
        refreshed.refresh_token != session.refresh_token,
        refreshed.expires_in
    );
    wait(|done| client.sign_out(&refreshed.access_token, done))?;
    println!("sign-out: done");
    match wait(|done| client.refresh_session(&refreshed.refresh_token, done)) {
        Err(err) => println!(
            "refresh after sign-out refused, as expected: {:?}",
            err.downcast::<StorageError>()?
        ),
        Ok(_) => return Err("a revoked refresh token still works".into()),
    }
    Ok(())
}
