pub mod app;
pub mod backend;
pub mod cli;
pub mod ebbtop_model;
pub mod model;
pub mod plugins;
pub mod profiles;
pub mod secrets;
pub mod settings;
pub mod terminal;
pub mod theme;
pub mod updater;
pub mod views;
pub mod webview;
pub mod widgets;

pub use app::CockpitApp;
pub use cli::{CliArgs, LaunchTarget, parse_target_uri};

const APP_ICON_DIM: u32 = 128;
const APP_ICON_RGBA: &[u8] = include_bytes!("../assets/cockpit360.rgba");

/// Returns the embedded Driftmark RGBA application icon for native window/Dock decoration.
pub fn window_icon_data() -> egui::IconData {
    egui::IconData {
        rgba: APP_ICON_RGBA.to_vec(),
        width: APP_ICON_DIM,
        height: APP_ICON_DIM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_window_icon_matches_rgba_dimensions() {
        let icon = window_icon_data();
        assert_eq!(icon.width, 128);
        assert_eq!(icon.height, 128);
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);
        assert_ne!(icon, egui::IconData::default());
        // Verify non-empty alpha pixels exist at the center mark.
        let center_alpha = icon.rgba[((64 * 128 + 64) * 4) + 3];
        assert!(center_alpha > 200);
    }
}
