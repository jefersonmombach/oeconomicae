//! Non-blocking HTTP. A request goes out and a callback receives the response later: on a
//! worker thread natively (desktop, Android), on the browser's event loop on the web. Nothing
//! here blocks the UI thread, and no async runtime is needed.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use crate::StorageError;

/// Largest response body accepted; larger ones are an error.
pub const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;

/// A request without an answer after this long fails: the UI is locked while it waits for one.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

/// Header values and the body may hold tokens and passwords, so they are not printed.
impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &names)
            .field("body_bytes", &self.body.as_ref().map(Vec::len))
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Receives the outcome of a request, exactly once.
pub type OnDone<T> = Box<dyn FnOnce(Result<T, StorageError>) + Send + 'static>;

/// Sends HTTP requests without blocking the caller.
pub trait HttpTransport: fmt::Debug + Send + Sync {
    /// Sends `request`; `on_done` runs once with the response (any status) or the error.
    fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>);
}

/// The transport for the platform this build runs on.
pub fn platform_transport() -> Arc<dyn HttpTransport> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Arc::new(native::UreqTransport::new())
    }
    #[cfg(target_arch = "wasm32")]
    {
        Arc::new(web::FetchTransport)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::UreqTransport;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::sync::{Arc, Mutex, PoisonError};
    use std::thread;

    use super::{
        HttpRequest, HttpResponse, HttpTransport, MAX_RESPONSE_BYTES, OnDone, REQUEST_TIMEOUT,
    };
    use crate::StorageError;

    /// `ureq` on one short-lived thread per request. TLS checks certificates with the
    /// platform's verifier.
    #[derive(Debug, Clone)]
    pub struct UreqTransport {
        agent: ureq::Agent,
    }

    impl UreqTransport {
        pub fn new() -> Self {
            let tls = ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build();
            let agent = ureq::Agent::config_builder()
                .tls_config(tls)
                .http_status_as_error(false)
                .timeout_global(Some(REQUEST_TIMEOUT))
                .build()
                .new_agent();
            Self { agent }
        }
    }

    impl Default for UreqTransport {
        fn default() -> Self {
            Self::new()
        }
    }

    impl HttpTransport for UreqTransport {
        fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>) {
            // Shared so the callback still runs if the thread cannot be started.
            let slot = Arc::new(Mutex::new(Some(on_done)));
            let worker_slot = Arc::clone(&slot);
            let agent = self.agent.clone();
            let spawned = thread::Builder::new()
                .name("oeconomicae-http".to_string())
                .spawn(move || finish(&worker_slot, send(&agent, request)));
            if let Err(err) = spawned {
                finish(
                    &slot,
                    Err(StorageError::Network(format!(
                        "não foi possível iniciar a requisição: {err}"
                    ))),
                );
            }
        }
    }

    fn finish(
        slot: &Mutex<Option<OnDone<HttpResponse>>>,
        result: Result<HttpResponse, StorageError>,
    ) {
        let on_done = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(on_done) = on_done {
            on_done(result);
        }
    }

    fn send(agent: &ureq::Agent, request: HttpRequest) -> Result<HttpResponse, StorageError> {
        let mut builder = ureq::http::Request::builder()
            .method(request.method.as_str())
            .uri(&request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let invalid = |err: ureq::http::Error| StorageError::InvalidRequest(err.to_string());
        let sent = match request.body {
            Some(body) => agent.run(builder.body(body).map_err(invalid)?),
            None => agent.run(builder.body(()).map_err(invalid)?),
        };
        let mut response = sent.map_err(|err| StorageError::Network(err.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_vec()
            .map_err(|err| StorageError::Network(err.to_string()))?;
        Ok(HttpResponse { status, body })
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    use super::{
        HttpRequest, HttpResponse, HttpTransport, MAX_RESPONSE_BYTES, OnDone, REQUEST_TIMEOUT,
    };
    use crate::StorageError;

    /// The browser's `fetch`.
    #[derive(Debug, Clone, Copy)]
    pub struct FetchTransport;

    impl HttpTransport for FetchTransport {
        fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>) {
            wasm_bindgen_futures::spawn_local(async move { on_done(send(request).await) });
        }
    }

    fn js_error(value: JsValue) -> StorageError {
        StorageError::Network(value.as_string().unwrap_or_else(|| format!("{value:?}")))
    }

    /// Sends `request`, given up after `REQUEST_TIMEOUT` (the browser's `fetch` has no limit
    /// of its own).
    async fn send(request: HttpRequest) -> Result<HttpResponse, StorageError> {
        let window = web_sys::window()
            .ok_or_else(|| StorageError::Network("sem janela do navegador".to_string()))?;
        let controller = web_sys::AbortController::new().map_err(js_error)?;
        let signal = controller.signal();
        // The timer is left to run out: aborting a finished request does nothing.
        let abort = Closure::once_into_js(move || controller.abort());
        window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                abort.unchecked_ref(),
                i32::try_from(REQUEST_TIMEOUT.as_millis()).unwrap_or(i32::MAX),
            )
            .map_err(js_error)?;
        let result = fetch(&window, &signal, request).await;
        if result.is_err() && signal.aborted() {
            return Err(StorageError::Network(format!(
                "o servidor não respondeu em {} segundos",
                REQUEST_TIMEOUT.as_secs()
            )));
        }
        result
    }

    async fn fetch(
        window: &web_sys::Window,
        signal: &web_sys::AbortSignal,
        request: HttpRequest,
    ) -> Result<HttpResponse, StorageError> {
        let init = web_sys::RequestInit::new();
        init.set_signal(Some(signal));
        init.set_method(request.method.as_str());
        let headers = web_sys::Headers::new().map_err(js_error)?;
        for (name, value) in &request.headers {
            headers.set(name, value).map_err(js_error)?;
        }
        init.set_headers(&headers);
        if let Some(body) = &request.body {
            init.set_body(&js_sys::Uint8Array::from(body.as_slice()));
        }
        let fetch_request = web_sys::Request::new_with_str_and_init(&request.url, &init)
            .map_err(|err| StorageError::InvalidRequest(format!("{err:?}")))?;
        let response: web_sys::Response = JsFuture::from(window.fetch_with_request(&fetch_request))
            .await
            .map_err(js_error)?
            .dyn_into()
            .map_err(js_error)?;
        let status = response.status();
        let buffer = JsFuture::from(response.array_buffer().map_err(js_error)?)
            .await
            .map_err(js_error)?;
        let bytes = js_sys::Uint8Array::new(&buffer);
        if u64::from(bytes.length()) > MAX_RESPONSE_BYTES {
            return Err(StorageError::InvalidResponse(
                "resposta grande demais".to_string(),
            ));
        }
        Ok(HttpResponse {
            status,
            body: bytes.to_vec(),
        })
    }
}
