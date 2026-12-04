use oeconomicae_storage::*;

fn served(status: u16, body: &str) -> HttpResponse {
    HttpResponse {
        status,
        body: body.as_bytes().to_vec(),
    }
}

#[test]
fn reads_the_served_properties_file() {
    let response = served(
        200,
        "# comentário\nsupabase.url=https://exemplo.supabase.co/\nsupabase.anon_key=chave-anon\n",
    );
    assert_eq!(
        SupabaseConfig::from_http_response(&response).unwrap(),
        Some(SupabaseConfig {
            url: "https://exemplo.supabase.co".to_string(),
            anon_key: "chave-anon".to_string(),
        })
    );
}

#[test]
fn a_missing_file_is_no_configuration() {
    assert_eq!(
        SupabaseConfig::from_http_response(&served(404, "not found")).unwrap(),
        None
    );
    // Servers that answer every path with the app's page.
    let page = "\n<!DOCTYPE html>\n<html lang=\"pt-BR\"><body><canvas></canvas></body></html>";
    assert_eq!(
        SupabaseConfig::from_http_response(&served(200, page)).unwrap(),
        None
    );
}

#[test]
fn a_server_error_or_a_broken_file_is_reported() {
    let err = SupabaseConfig::from_http_response(&served(500, "")).unwrap_err();
    assert!(err.to_string().contains("HTTP 500"), "{err}");

    let err = SupabaseConfig::from_http_response(&served(200, "supabase.url=https://x.co\n"))
        .unwrap_err();
    assert!(err.to_string().contains("anon_key"), "{err}");

    let not_text = HttpResponse {
        status: 200,
        body: vec![0xff, 0xfe, 0x00],
    };
    assert!(SupabaseConfig::from_http_response(&not_text).is_err());
}
