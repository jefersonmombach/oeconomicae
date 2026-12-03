use std::sync::mpsc;
use std::time::Duration;

use oeconomicae_storage::*;

#[test]
fn the_native_transport_reports_connection_errors_without_blocking_or_panicking() {
    // Regression: the TLS setup once panicked with "WebPki is disabled".
    let transport = platform_transport();
    let (tx, rx) = mpsc::channel();
    transport.fetch(
        HttpRequest {
            method: Method::Get,
            url: "https://127.0.0.1:1/".to_string(),
            headers: Vec::new(),
            body: None,
        },
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    );
    let result = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(matches!(result, Err(StorageError::Network(_))));
}
