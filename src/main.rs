mod app;
mod core;
mod devices;
#[cfg(test)]
mod frozen;
#[cfg(test)]
mod guards;
mod kinds;
mod protocol;
mod transport;
mod ui;

use eframe::{NativeOptions, egui::ViewportBuilder};
use tracing_subscriber::EnvFilter;

/// The app's icon, the window's and, on macOS, the Dock's: `assets/icon/app-icon.svg` rendered
/// at 512 pixels by `scripts/app-icon.sh`.
const APP_ICON: &[u8] = include_bytes!("../assets/icon/app-icon.png");

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    // Developer options from the environment (demo mode, window capture).
    let dev = match app::DevOptions::from_env() {
        Ok(dev) => dev,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let window_size = dev.window.unwrap_or([1440.0, 1080.0]);

    let mut viewport = ViewportBuilder::default()
        .with_inner_size(window_size)
        // The fixed pages of the new interface need this much room.
        .with_min_inner_size([1200.0, 740.0]);
    match eframe::icon_data::from_png_bytes(APP_ICON) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(error) => tracing::warn!(%error, "the app icon did not load"),
    }
    let options = NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport,
        ..NativeOptions::default()
    };

    eframe::run_native(
        "benchControlPlatform",
        options,
        Box::new(move |cc| {
            ui::console::theme::install_fonts(&cc.egui_ctx);
            Ok(Box::new(app::BenchControlApp::new(cc, dev)))
        }),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_app_icon_is_a_square_png_of_512_pixels() {
        let icon = eframe::icon_data::from_png_bytes(super::APP_ICON).expect("a PNG");
        assert_eq!((icon.width, icon.height), (512, 512));
        assert_eq!(icon.rgba.len(), 512 * 512 * 4);
    }
}
