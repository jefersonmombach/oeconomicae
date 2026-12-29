//! The visual check (gaps G16): draws the app offscreen and saves the login screen and every
//! screen of the sidebar with the synthetic demo household, in the light and the dark theme, as
//! PNG, at a laptop's and at a phone's size, and Preferências with the largest font size. (Configurações shows only the demo year,
//! read-only: the demo has no signed-in household.)
//!
//! ```sh
//! cargo run -p oeconomicae-ui-egui --example snapshots -- [output dir]   # default: target/snapshots
//! ```
//!
//! It draws with wgpu, so it needs a GPU adapter; a software one (Mesa's llvmpipe) is enough.
//! Today is fixed, so the pictures change only when the app does.

use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use oeconomicae_engine::{FixedClock, SequentialIds};
use oeconomicae_time::CivilDate;
use oeconomicae_ui_egui::{AppLaunchConfig, OeconomicaeApp};

/// The window sizes the pictures are drawn at, in points: what is added to the file name, width
/// and height of a laptop's browser window and of a phone.
const SIZES: [(&str, u32, u32); 2] = [("", 1280, 800), ("-celular", 360, 740)];

/// The empty border the test harness draws around the app, cut from the pictures.
const HARNESS_MARGIN: u32 = 8;

/// The pictures: file name and the sidebar entry that opens the screen.
/// `None` is the login screen, drawn without the demo household.
const SCREENS: [(&str, Option<&str>); 10] = [
    ("entrada", None),
    ("ciclo", Some("Ciclo")),
    ("lancar", Some("Lançar")),
    ("cartao", Some("Cartão")),
    ("contas", Some("Contas")),
    ("orcamentos", Some("Orçamentos")),
    ("relatorios", Some("Relatórios")),
    ("configuracoes", Some("Configurações")),
    ("preferencias", Some("Preferências")),
    ("saude", Some("Saúde")),
];

fn main() -> Result<(), Box<dyn Error>> {
    let out = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/snapshots"), PathBuf::from);
    std::fs::create_dir_all(&out)?;
    for (suffix, width, height) in SIZES {
        for dark in [false, true] {
            let theme = if dark { "escuro" } else { "claro" };
            for (name, label) in SCREENS {
                let mut harness = app(label.is_some(), width, height)?;
                if dark {
                    if label.is_some() {
                        open(&mut harness, "Preferências")?;
                        click(&mut harness, "Escuro")?;
                    } else {
                        click(&mut harness, "Tema: Claro")?;
                    }
                }
                if let Some(label) = label {
                    open(&mut harness, label)?;
                }
                save(&mut harness, &out, &format!("{name}-{theme}{suffix}"))?;
            }
        }
        let mut harness = app(true, width, height)?;
        open(&mut harness, "Preferências")?;
        click(&mut harness, "Muito grande")?;
        let name = format!("preferencias-fonte-muito-grande{suffix}");
        save(&mut harness, &out, &name)?;
    }
    Ok(())
}

/// Opens a screen from the sidebar or, on a phone, from the bottom navigation or Mais.
fn open(harness: &mut Harness<'_, OeconomicaeApp>, screen: &str) -> Result<(), Box<dyn Error>> {
    if click(harness, screen).is_ok() {
        return Ok(());
    }
    click(harness, "Mais")?;
    click(harness, screen)
}

/// Saves the app as drawn now in `out`, as `name`.png.
fn save(
    harness: &mut Harness<'_, OeconomicaeApp>,
    out: &std::path::Path,
    name: &str,
) -> Result<(), Box<dyn Error>> {
    // Without a pointer over it, nothing is hovered and no cursor is drawn.
    harness.event(egui::Event::PointerGone);
    harness.try_run().map_err(|err| err.to_string())?;
    let image = harness.render()?;
    let picture = image::imageops::crop_imm(
        &image,
        HARNESS_MARGIN,
        HARNESS_MARGIN,
        image.width().saturating_sub(2 * HARNESS_MARGIN),
        image.height().saturating_sub(2 * HARNESS_MARGIN),
    )
    .to_image();
    let path = out.join(format!("{name}.png"));
    picture.save(&path)?;
    println!("{}", path.display());
    Ok(())
}

/// The app on a fixed day, with the demo household or at the login screen, drawn once.
fn app(
    demo: bool,
    width: u32,
    height: u32,
) -> Result<Harness<'static, OeconomicaeApp>, Box<dyn Error>> {
    let today = CivilDate::new(2027, 3, 10)?;
    let mut launch = AppLaunchConfig::new(
        Arc::new(FixedClock(today)),
        Arc::new(SequentialIds::default()),
        oeconomicae_storage::platform_transport(),
    );
    launch.demo = demo;
    Ok(Harness::builder()
        .with_size(egui::vec2(
            (width + 2 * HARNESS_MARGIN) as f32,
            (height + 2 * HARNESS_MARGIN) as f32,
        ))
        .wgpu()
        .build_ui_state(
            |ui, app: &mut OeconomicaeApp| app.show(ui),
            OeconomicaeApp::new(launch),
        ))
}

/// Clicks the button or radio button labelled `label` and lets the app settle.
fn click(harness: &mut Harness<'_, OeconomicaeApp>, label: &str) -> Result<(), Box<dyn Error>> {
    let button = harness
        .query_all_by_label(label)
        .find(|node| {
            matches!(
                node.accesskit_node().role(),
                Role::Button | Role::RadioButton
            )
        })
        .ok_or_else(|| format!("no button labelled {label:?}"))?;
    // Through accesskit: a pointer click lands where the node would be without the UI's zoom.
    button.click_accesskit();
    harness.try_run().map_err(|err| err.to_string())?;
    Ok(())
}
