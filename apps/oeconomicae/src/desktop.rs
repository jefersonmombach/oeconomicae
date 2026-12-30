//! The desktop binary: the Supabase settings come from a `.properties` file, the sign-in is kept
//! in a file, and the window opens maximized.

use std::env;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use oeconomicae_engine::TokenStore;
use oeconomicae_storage::{FileTokenStore, SupabaseConfig, platform_transport};
use oeconomicae_ui_egui::health::FileSaver;
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

use crate::{LocalClock, RandomIds};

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

/// Where the desktop app remembers the sign-in: `$XDG_STATE_HOME/oeconomicae/session.json`,
/// else `~/.local/state/oeconomicae/session.json`, else `%LOCALAPPDATA%\oeconomicae\session.json`.
fn session_file() -> Option<PathBuf> {
    let non_empty = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
    let base = non_empty("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| non_empty("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .or_else(|| non_empty("LOCALAPPDATA").map(PathBuf::from))?;
    Some(base.join("oeconomicae").join("session.json"))
}

/// Saves files in the user's `Downloads`, or in the home folder when there is none; never over
/// an existing one.
#[derive(Debug)]
struct DownloadsFolder;

impl FileSaver for DownloadsFolder {
    fn save(&self, name: &str, contents: &str) -> Result<String, String> {
        let home = ["HOME", "USERPROFILE"]
            .into_iter()
            .find_map(|var| env::var_os(var).filter(|value| !value.is_empty()))
            .map(PathBuf::from)
            .ok_or("a pasta do usuário não foi encontrada")?;
        let downloads = home.join("Downloads");
        let folder = if downloads.is_dir() { downloads } else { home };
        let path = folder.join(name);
        fs::File::create_new(&path)
            .and_then(|mut file| file.write_all(contents.as_bytes()))
            .map_err(|err| format!("não foi possível gravar '{}': {err}", path.display()))?;
        Ok(format!("Backup exportado: {}", path.display()))
    }
}

fn load_launch_config() -> AppLaunchConfig {
    let mut launch = AppLaunchConfig::new(
        Arc::new(LocalClock),
        Arc::new(RandomIds),
        platform_transport(),
    );
    launch.config_hint =
        "Dica: execute com `--config supabase.properties` (veja supabase.properties.example)."
            .to_string();
    launch.demo = env::args().skip(1).any(|arg| arg == "--demo");
    launch.file_saver = Some(Arc::new(DownloadsFolder));
    launch.token_store =
        session_file().map(|path| Arc::new(FileTokenStore::new(path)) as Arc<dyn TokenStore>);
    let Some(path) = resolve_config_path() else {
        return launch;
    };

    launch.config_source_label = path.display().to_string();
    launch.supabase_config = SupabaseConfig::from_properties_file(&path)
        .map(Some)
        .map_err(|err| err.to_string());
    launch
}

/// How many frames, about 100 ms apart, the desktop app asks the window manager to maximize the
/// window before giving up.
const MAXIMIZE_ATTEMPTS: u8 = 20;

/// The desktop window: the app plus opening maximized.
///
/// eframe creates the window hidden and shows it after the first frame. On X11 the window
/// manager ignores a maximize request made while the window is still unmapped, so the
/// `with_maximized` hint alone leaves it at its default size there. Ask again once the window is
/// on screen, until the window reports it is maximized; after that the user may resize it freely.
struct DesktopApp {
    app: OeconomicaeApp,
    maximize_attempts: u8,
}

impl eframe::App for DesktopApp {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.maximize_attempts > 0 {
            if ctx.input(|input| input.viewport().maximized == Some(true)) {
                self.maximize_attempts = 0;
            } else if ctx.cumulative_frame_nr() == 0 {
                ctx.request_repaint();
            } else {
                self.maximize_attempts -= 1;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        self.app.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }
}

pub fn run() -> ExitCode {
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
        Box::new(move |_cc| {
            Ok(Box::new(DesktopApp {
                app: OeconomicaeApp::new(launch_config),
                maximize_attempts: MAXIMIZE_ATTEMPTS,
            }))
        }),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("failed to start Oeconomicae: {err}");
            ExitCode::FAILURE
        }
    }
}
