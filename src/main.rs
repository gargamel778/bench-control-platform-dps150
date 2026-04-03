mod app;
mod core;
mod devices;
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

    let options = NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: ViewportBuilder::default().with_inner_size([1440.0, 1080.0]),
        ..NativeOptions::default()
    };

    eframe::run_native(
        "homeControlPlatform",
        options,
        Box::new(|cc| {
            egui_material_icons::initialize(&cc.egui_ctx);
            Ok(Box::new(app::HomeControlApp::new(cc)))
        }),
    )
}
