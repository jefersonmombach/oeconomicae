//! The Saúde screen, over a transport that answers at once.

use std::sync::{Arc, Mutex};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{FixedClock, HttpTransport, SequentialIds, SupabaseConfig};
use oeconomicae_storage::{HttpRequest, HttpResponse, OnDone, StorageError};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::health::{
    Download, HealthState, PageHealth, PageProbe, browser_name, download_text, published_at,
};
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp, format};

/// Answers the site, and leaves Supabase out of reach.
#[derive(Debug, Default)]
struct SiteOnly {
    asked: Mutex<Vec<String>>,
}

impl HttpTransport for SiteOnly {
    fn fetch(&self, request: HttpRequest, on_done: OnDone<HttpResponse>) {
        let up = request.url.starts_with("./");
        self.asked.lock().unwrap().push(request.url);
        on_done(if up {
            Ok(HttpResponse {
                status: 200,
                body: Vec::new(),
            })
        } else {
            Err(StorageError::Network("fora do ar".to_string()))
        });
    }
}

#[derive(Debug)]
struct Page;

impl PageProbe for Page {
    fn read(&self) -> PageHealth {
        PageHealth {
            online: Some(true),
            ready_millis: Some(1_840),
            memory_bytes: Some(48 * 1024 * 1024),
            ..PageHealth::default()
        }
    }
}

fn click(harness: &mut Harness<'static, OeconomicaeApp>, label: &str) {
    harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().role() == Role::Button)
        .unwrap()
        .click();
    harness.run_steps(4);
}

/// The app at the login screen, in a window `width` wide.
fn at_login(server: Arc<SiteOnly>, width: f32) -> Harness<'static, OeconomicaeApp> {
    let mut launch = AppLaunchConfig::new(
        Arc::new(FixedClock(CivilDate::new(2027, 3, 10).unwrap())),
        Arc::new(SequentialIds::default()),
        server,
    );
    launch.supabase_config = Ok(Some(SupabaseConfig {
        url: "https://demo.supabase.test".to_string(),
        anon_key: "sb_publishable_test".to_string(),
    }));
    launch.site_url = Some("./".to_string());
    launch.page_probe = Some(Arc::new(Page));
    let mut harness = Harness::builder()
        .with_size(egui::vec2(width, 700.0))
        .build_ui_state(
            |ui, app: &mut OeconomicaeApp| app.show(ui),
            OeconomicaeApp::new(launch),
        );
    harness.run_steps(4);
    harness
}

#[test]
fn on_a_phone_the_checks_and_the_page_fit() {
    let mut harness = at_login(Arc::default(), 360.0);
    click(&mut harness, "Saúde do app");
    crate::narrow::assert_nothing_past_the_edge(&harness);
    for text in [
        "Disponibilidade 100% (1 de 1)",
        "Disponibilidade 0% (0 de 1)",
        "48,0 MB",
    ] {
        assert!(harness.query_all_by_label(text).next().is_some(), "{text}");
    }
}

#[test]
fn health_is_told_before_signing_in_and_says_what_fails() {
    let server = Arc::new(SiteOnly::default());
    let mut harness = at_login(server.clone(), 1200.0);
    // Nothing is asked until someone looks.
    assert!(server.asked.lock().unwrap().is_empty());

    click(&mut harness, "Saúde do app");
    for text in [
        "No ar",
        "100% (1 de 1)",
        "Com falha",
        "0% (0 de 1)",
        "Login (Supabase): sem resposta (fora do ar)",
        "verificado depois de entrar",
        "1,8 s",
        "48,0 MB",
    ] {
        assert!(harness.query_by_label(text).is_some(), "should show {text}");
    }
    // Drawn many times, asked once: the site and Auth.
    assert_eq!(server.asked.lock().unwrap().len(), 2);
    click(&mut harness, "Verificar agora");
    assert_eq!(server.asked.lock().unwrap().len(), 4);

    click(&mut harness, "Voltar");
    assert!(harness.query_by_label("Criar conta").is_some());
}

#[test]
fn drawing_times_forget_the_oldest_frames() {
    let mut state = HealthState::default();
    assert_eq!(state.frame_millis(), None);
    state.record_frame(1.0);
    state.record_frame(f32::NAN);
    for _ in 0..120 {
        state.record_frame(0.004);
    }
    let (average, longest) = state.frame_millis().unwrap();
    assert!((average - 4.0).abs() < 0.01 && (longest - 4.0).abs() < 0.01);
}

#[test]
fn the_browser_is_named_despite_what_it_also_claims_to_be() {
    let chrome = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
                  Chrome/143.0.0.0 Safari/537.36";
    let safari = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, \
                  like Gecko) Version/18.2 Safari/605.1.15";
    assert_eq!(browser_name(chrome).as_deref(), Some("Chrome 143"));
    assert_eq!(
        browser_name(&format!("{chrome} Edg/143.0.0.0")).as_deref(),
        Some("Edge 143")
    );
    assert_eq!(browser_name(safari).as_deref(), Some("Safari 18"));
    assert_eq!(browser_name("curl/8"), None);
    assert_eq!(browser_name("Chrome/"), None);
}

#[test]
fn the_publication_date_is_read_from_the_browsers_american_form() {
    assert_eq!(
        published_at("12/29/2026 16:24:11").as_deref(),
        Some("29/12/2026 16:24")
    );
    for bad in [
        "",
        "12/29/2026",
        "29/12/2026 16:24:11",
        "12/29/2026 25:00:00",
    ] {
        assert_eq!(published_at(bad), None, "{bad:?}");
    }
}

#[test]
fn a_program_from_the_cache_is_not_told_as_a_download() {
    let program = |transferred| Download {
        transferred,
        size: 4_404_019,
        millis: 850,
    };
    assert_eq!(download_text(program(4_404_319)), "4,1 MB em 850 ms");
    assert_eq!(download_text(program(300)), "4,1 MB, do cache do navegador");
}

#[test]
fn durations_and_sizes_read_in_portuguese() {
    assert_eq!(format::millis(999), "999 ms");
    assert_eq!(format::millis(1_250), "1,2 s");
    assert_eq!(format::fine_millis(4.25), "4,2 ms");
    assert_eq!(format::bytes(300), "1 KB");
    assert_eq!(format::bytes(u64::MAX), "17592186044415,9 MB");
}
