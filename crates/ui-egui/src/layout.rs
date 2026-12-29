//! Which of the two layouts of `docs/ui-design.md` › Layout a window gets, and the bottom
//! navigation of the narrow one.

use crate::state::Screen;
use crate::theme::Tokens;

/// The screens one tap away in the bottom navigation; the others are listed under Mais.
pub const TABS: [Screen; 3] = [Screen::Cycle, Screen::Entry, Screen::Card];

/// The name of the last tab, which lists the screens not in [`TABS`].
pub const MORE: &str = "Mais";

/// The screens listed under Mais.
pub fn more_screens() -> impl Iterator<Item = Screen> {
    Screen::ALL
        .iter()
        .copied()
        .filter(|screen| !TABS.contains(screen))
}

/// Whether the window is a phone's. Its width is compared without the zoom of the chosen font
/// size, so a larger font does not turn a wide window's layout into the phone's.
pub fn is_narrow(ctx: &egui::Context, tokens: Tokens) -> bool {
    ctx.content_rect().width() * ctx.zoom_factor() < tokens.narrow_below
}

/// The least height of something touched, in points: the same on the screen at every font size.
pub fn touch_height(ui: &egui::Ui, tokens: Tokens) -> f32 {
    (tokens.touch_target / ui.ctx().zoom_factor()).max(ui.spacing().interact_size.y)
}

/// What was tapped in the bottom navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Screen(Screen),
    More,
}

/// Draws the bottom navigation with `current` selected; returns the tab tapped.
pub fn bottom_nav(ui: &mut egui::Ui, current: Tab, tokens: Tokens) -> Option<Tab> {
    let tabs = [
        Tab::Screen(TABS[0]),
        Tab::Screen(TABS[1]),
        Tab::Screen(TABS[2]),
        Tab::More,
    ];
    let label = |tab: Tab| match tab {
        Tab::Screen(screen) => screen.label(),
        Tab::More => MORE,
    };
    let height = touch_height(ui, tokens);
    let gap = ui.spacing().item_spacing.x;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let widest = tabs
        .iter()
        .map(|tab| {
            ui.painter()
                .layout_no_wrap(label(*tab).to_string(), font.clone(), tokens.text_primary)
                .size()
                .x
        })
        .fold(0.0, f32::max)
        + 2.0 * ui.spacing().button_padding.x;
    // With a large font four names do not fit side by side on a phone: two rows of two.
    let columns = if (widest + gap) * 4.0 - gap <= ui.available_width() {
        4
    } else {
        2
    };
    let width = (ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32;
    let mut tapped = None;
    for row in tabs.chunks(columns) {
        ui.horizontal(|ui| {
            for &tab in row {
                let button = egui::Button::selectable(tab == current, label(tab));
                if ui.add_sized([width, height], button).clicked() {
                    tapped = Some(tab);
                }
            }
        });
    }
    tapped
}
