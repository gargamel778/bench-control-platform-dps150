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

    let options = NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: ViewportBuilder::default()
            .with_inner_size(window_size)
            // The fixed pages of the new interface need this much room.
            .with_min_inner_size([1200.0, 740.0]),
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
