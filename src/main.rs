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

/// The app's icon: `assets/icon.svg` at 512 x 512, the logo on its dark
/// tile. The margin around the tile is part of the picture, since macOS does
/// not mask an icon set at run time: a full-bleed picture would be a hard
/// square in the Dock.
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

/// The icon decoded from `png`, or `None` with a warning when it does not
/// decode; the window then shows eframe's own icon.
fn decode_icon(png: &[u8]) -> Option<egui::IconData> {
    match eframe::icon_data::from_png_bytes(png) {
        Ok(icon) => Some(icon),
        Err(error) => {
            tracing::warn!("the app's icon does not decode, eframe shows its own: {error}");
            None
        }
    }
}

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
    // Without an icon of its own the window shows eframe's.
    if let Some(icon) = decode_icon(ICON_PNG) {
        viewport = viewport.with_icon(icon);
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
    use super::{ICON_PNG, decode_icon};

    #[test]
    fn the_embedded_icon_is_the_512_pixel_tile() {
        let icon = decode_icon(ICON_PNG).expect("the embedded icon decodes");
        assert_eq!((icon.width, icon.height), (512, 512));
        assert_eq!(icon.rgba.len(), 512 * 512 * 4);
        // The tile has a margin: macOS does not mask an icon set at run time.
        assert_eq!(icon.rgba[3], 0, "the top left pixel is transparent");
        let center = (256 * 512 + 256) * 4;
        assert_eq!(icon.rgba[center + 3], 255, "the tile is opaque");
    }

    #[test]
    fn bytes_that_are_no_png_give_no_icon() {
        assert!(decode_icon(b"no png").is_none());
    }
}
