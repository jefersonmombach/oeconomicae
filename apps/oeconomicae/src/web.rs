//! The web app: the Supabase settings come from `supabase.properties` beside the page, the
//! sign-in is kept in the browser's local storage, and the app draws on the page's canvas.

use std::sync::{Arc, OnceLock};

use eframe::wasm_bindgen::{self, JsCast, JsValue, closure::Closure};
use oeconomicae_engine::TokenStore;
use oeconomicae_storage::{
    BrowserTokenStore, HttpRequest, HttpResponse, HttpTransport, Method, StorageError,
    SupabaseConfig, platform_transport,
};
use oeconomicae_ui_egui::health::{Download, FileSaver, PageHealth, PageProbe};
use oeconomicae_ui_egui::paste::{ClipboardReader, OnRead};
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

/// The site's address as the page sees it: the folder the page is in.
const SITE_URL: &str = "./";
/// How the name of the app's program ends, among what the page downloaded.
const PROGRAM_SUFFIX: &str = ".wasm";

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
    launch.site_url = Some(SITE_URL.to_string());
    launch.file_saver = Some(Arc::new(BrowserDownload));
    launch.clipboard = Some(Arc::new(BrowserClipboard));
    launch.supabase_config = answer
        .and_then(|response| SupabaseConfig::from_http_response(&response))
        .map_err(|err| format!("{CONFIG_FILE}: {err}"));
    launch
}

async fn run(mut launch: AppLaunchConfig) {
    let Some(canvas) = element(CANVAS_ID).and_then(|el| el.dyn_into().ok()) else {
        show_failure("a página não tem o quadro de desenho do app");
        return;
    };
    let probe = Arc::new(BrowserProbe::default());
    launch.page_probe = Some(Arc::clone(&probe) as Arc<dyn PageProbe>);
    let for_creation = Arc::clone(&probe);
    let started = eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(move |cc| {
                if let Some(render) = &cc.wgpu_render_state {
                    let backend = render.adapter.get_info().backend;
                    let _ = for_creation.graphics.set(graphics_name(backend));
                }
                Ok(Box::new(OeconomicaeApp::new(launch)))
            }),
        )
        .await;
    match started {
        Ok(()) => {
            if let Some(now) = web_sys::window().and_then(|w| w.performance()) {
                let _ = probe.ready_millis.set(whole(now.now()));
            }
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

/// The browser's clipboard. The browser may ask the user before giving its text.
#[derive(Debug)]
struct BrowserClipboard;

impl ClipboardReader for BrowserClipboard {
    fn read(&self, on_read: OnRead) {
        let clipboard = web_sys::window().map(|window| window.navigator().clipboard());
        // Missing outside https and in older browsers, where calling it would throw.
        let Some(clipboard) = clipboard.filter(|clipboard| {
            js_sys::Reflect::get(clipboard, &"readText".into())
                .is_ok_and(|read_text| read_text.is_function())
        }) else {
            on_read(Err(
                "Este navegador não permite colar por aqui; use a opção de colar do teclado."
                    .to_string(),
            ));
            return;
        };
        // Asked for now, while the browser still counts this as the answer to the user's tap.
        let text = wasm_bindgen_futures::JsFuture::from(clipboard.read_text());
        wasm_bindgen_futures::spawn_local(async move {
            on_read(match text.await {
                Ok(text) => Ok(text.as_string().unwrap_or_default()),
                Err(_) => Err("O navegador não deixou colar: permita o acesso à área de \
                     transferência para este site e tente de novo."
                    .to_string()),
            });
        });
    }
}

/// Hands a file to the browser as a download, so it goes where the user's downloads go.
#[derive(Debug)]
struct BrowserDownload;

impl FileSaver for BrowserDownload {
    fn save(&self, name: &str, contents: &str) -> Result<String, String> {
        download(name, contents)
            .map(|()| format!("Backup exportado: {name}, nos downloads do navegador."))
            .map_err(|err| format!("o navegador não baixou o arquivo ({err:?})"))
    }
}

/// How long the browser has to read a download before its memory is let go.
const DOWNLOAD_MILLIS: i32 = 60_000;

fn download(name: &str, contents: &str) -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("sem janela")?;
    let document = window.document().ok_or("sem página")?;
    let body = document.body().ok_or("sem página")?;
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/sql");
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(contents.as_bytes()));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let link: web_sys::HtmlAnchorElement = document.create_element("a")?.dyn_into()?;
    link.set_href(&url);
    link.set_download(name);
    // Some browsers only follow a link that is in the page.
    body.append_child(&link)?;
    link.click();
    link.remove();
    let release = Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    window.set_timeout_with_callback_and_timeout_and_arguments_0(
        release.unchecked_ref(),
        DOWNLOAD_MILLIS,
    )?;
    Ok(())
}

/// Reads the page's health from the browser's own measurements.
#[derive(Debug, Default)]
struct BrowserProbe {
    /// From opening the page to the app being ready, set once it is.
    ready_millis: OnceLock<u64>,
    graphics: OnceLock<String>,
}

impl PageProbe for BrowserProbe {
    fn read(&self) -> PageHealth {
        let Some(window) = web_sys::window() else {
            return PageHealth::default();
        };
        let navigator = window.navigator();
        let performance = window.performance();
        let entries = |kind: &str| {
            performance
                .as_ref()
                .map(|p| p.get_entries_by_type(kind))
                .unwrap_or_default()
        };
        PageHealth {
            online: Some(navigator.on_line()),
            first_byte_millis: entries("navigation")
                .iter()
                .find_map(|entry| {
                    entry
                        .dyn_into::<web_sys::PerformanceNavigationTiming>()
                        .ok()
                })
                .map(|page| whole(page.response_start())),
            ready_millis: self.ready_millis.get().copied(),
            program: entries("resource")
                .iter()
                .filter_map(|entry| entry.dyn_into::<web_sys::PerformanceResourceTiming>().ok())
                .find(|file| file.name().ends_with(PROGRAM_SUFFIX))
                .map(|file| Download {
                    transferred: whole(file.transfer_size()),
                    size: whole(file.encoded_body_size()),
                    millis: whole(file.duration()),
                }),
            memory_bytes: memory_bytes(),
            last_modified: window.document().map(|document| document.last_modified()),
            user_agent: navigator.user_agent().ok(),
            graphics: self.graphics.get().cloned(),
        }
    }
}

/// The memory the program holds: WebAssembly's never shrinks, so also the most it ever needed.
fn memory_bytes() -> Option<u64> {
    let memory: js_sys::WebAssembly::Memory = wasm_bindgen::memory().dyn_into().ok()?;
    let buffer: js_sys::ArrayBuffer = memory.buffer().dyn_into().ok()?;
    Some(u64::from(buffer.byte_length()))
}

fn graphics_name(backend: eframe::wgpu::Backend) -> String {
    match backend {
        eframe::wgpu::Backend::BrowserWebGpu => "WebGPU".to_string(),
        eframe::wgpu::Backend::Gl => "WebGL".to_string(),
        other => format!("{other:?}"),
    }
}

/// A number of the browser (milliseconds, bytes) as a whole one.
fn whole(value: f64) -> u64 {
    // A cast saturates, and takes NaN and negatives to 0.
    value.round() as u64
}
