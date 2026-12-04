//! The web app: the Supabase settings come from `supabase.properties` beside the page, the
//! sign-in is kept in the browser's local storage, and the app draws on the page's canvas.

use std::sync::Arc;

use eframe::wasm_bindgen::JsCast;
use eframe::web_sys;
use oeconomicae_engine::TokenStore;
use oeconomicae_storage::{
    BrowserTokenStore, HttpRequest, HttpResponse, HttpTransport, Method, StorageError,
    SupabaseConfig, platform_transport,
};
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

use crate::{LocalClock, RandomIds};

/// The settings file, fetched from beside the page.
const CONFIG_FILE: &str = "supabase.properties";
/// The `<canvas>` the app draws on (see `index.html`).
const CANVAS_ID: &str = "oeconomicae";
/// The text shown until the app starts (see `index.html`).
const LOADING_ID: &str = "loading";
/// The local-storage key of the saved sign-in.
const SESSION_KEY: &str = "oeconomicae.session";

/// Fetches the settings, then starts the app on the page's canvas.
pub fn start() {
    let transport = platform_transport();
    let for_app = Arc::clone(&transport);
    let request = HttpRequest {
        method: Method::Get,
        url: CONFIG_FILE.to_string(),
        headers: Vec::new(),
        body: None,
    };
    transport.fetch(
        request,
        Box::new(move |answer| {
            wasm_bindgen_futures::spawn_local(run(launch_config(for_app, answer)));
        }),
    );
}

fn launch_config(
    transport: Arc<dyn HttpTransport>,
    answer: Result<HttpResponse, StorageError>,
) -> AppLaunchConfig {
    let mut launch = AppLaunchConfig::new(Arc::new(LocalClock), Arc::new(RandomIds), transport);
    launch.config_source_label = CONFIG_FILE.to_string();
    launch.config_hint = format!(
        "Dica: publique o arquivo {CONFIG_FILE} ao lado desta página \
         (veja supabase.properties.example)."
    );
    launch.token_store = Some(Arc::new(BrowserTokenStore::new(SESSION_KEY)) as Arc<dyn TokenStore>);
    launch.supabase_config = answer
        .and_then(|response| SupabaseConfig::from_http_response(&response))
        .map_err(|err| format!("{CONFIG_FILE}: {err}"));
    launch
}

async fn run(launch: AppLaunchConfig) {
    let Some(canvas) = element(CANVAS_ID).and_then(|el| el.dyn_into().ok()) else {
        show_failure("a página não tem o quadro de desenho do app");
        return;
    };
    let started = eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(move |cc| Ok(Box::new(OeconomicaeApp::new(cc, launch)))),
        )
        .await;
    match started {
        Ok(()) => {
            if let Some(loading) = element(LOADING_ID) {
                loading.remove();
            }
        }
        Err(err) => show_failure(&format!("{err:?}")),
    }
}

fn element(id: &str) -> Option<web_sys::Element> {
    web_sys::window()?.document()?.get_element_by_id(id)
}

/// Replaces the loading text with why the app could not start (no WebGPU or WebGL, say).
fn show_failure(reason: &str) {
    if let Some(loading) = element(LOADING_ID) {
        loading.set_text_content(Some(&format!(
            "Não foi possível abrir o Oeconomicae: {reason}"
        )));
    }
}
