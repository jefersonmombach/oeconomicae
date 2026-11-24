#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use oeconomicae_storage::SupabaseConfig;
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

fn resolve_config_path() -> Option<PathBuf> {
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(val) = arg.strip_prefix("--config=") {
            return Some(PathBuf::from(val));
        }
        if arg == "--config"
            && let Some(val) = args.next()
        {
            return Some(PathBuf::from(val));
        }
    }

    if let Ok(path) = env::var("OECONOMICAE_CONFIG")
        && !path.trim().is_empty()
    {
        return Some(PathBuf::from(path));
    }

    let default_path = PathBuf::from("supabase.properties");
    if default_path.exists() {
        return Some(default_path);
    }

    None
}

fn load_launch_config() -> AppLaunchConfig {
    let Some(path) = resolve_config_path() else {
        return AppLaunchConfig::default();
    };

    let label = path.display().to_string();
    match SupabaseConfig::from_properties_file(&path) {
        Ok(cfg) => AppLaunchConfig {
            supabase_config: Ok(Some(cfg)),
            config_source_label: label,
        },
        Err(err) => AppLaunchConfig {
            supabase_config: Err(err.to_string()),
            config_source_label: label,
        },
    }
}

fn main() -> ExitCode {
    let launch_config = load_launch_config();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Oeconomicae")
            .with_maximized(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    match eframe::run_native(
        "Oeconomicae",
        options,
        Box::new(move |cc| Ok(Box::new(OeconomicaeApp::new(cc, launch_config)))),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("failed to start Oeconomicae: {err}");
            ExitCode::FAILURE
        }
    }
}
