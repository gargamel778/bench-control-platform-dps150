use eframe::egui::{RichText, Ui};

use crate::app::HomeControlApp;
use crate::devices::{CapabilityTag, TransportKind, supported_devices};

pub fn show(app: &mut HomeControlApp, ui: &mut Ui) {
    ui.heading("Overview");
    ui.add_space(10.0);

    ui.columns(2, |columns| {
        crate::ui::theme::section(&mut columns[0], "Connected Tools", |ui| {
            ui.label(RichText::new("Rigol DHO924S").strong());
            ui.horizontal(|ui| {
                crate::ui::theme::status_badge(ui, &app.rigol_connection);
                if ui.button("Connect").clicked() {
                    app.connect_rigol();
                }
                if ui.button("Disconnect").clicked() {
                    app.disconnect_rigol();
                }
                if ui.button("Refresh").clicked() {
                    app.refresh_rigol();
                }
            });
            crate::ui::theme::kv_row(
                ui,
                "Target",
                format!("{}:{}", app.settings.rigol_host, app.settings.rigol_port),
            );
            if let Some(snapshot) = &app.rigol_snapshot {
                if let Some(identity) = &snapshot.identity {
                    crate::ui::theme::kv_row(ui, "Identity", identity.to_string());
                }
            }

            ui.add_space(14.0);
            ui.label(RichText::new("Hanmatek HM310T").strong());
            ui.horizontal(|ui| {
                crate::ui::theme::status_badge(ui, &app.hanmatek_connection);
                if ui.button("Connect").clicked() {
                    app.connect_hanmatek();
                }
                if ui.button("Disconnect").clicked() {
                    app.disconnect_hanmatek();
                }
                if ui.button("Refresh").clicked() {
                    app.refresh_hanmatek();
                }
            });
            crate::ui::theme::kv_row(ui, "Serial Port", app.settings.hanmatek_port.clone());
            if let Some(snapshot) = &app.hanmatek_snapshot {
                crate::ui::theme::kv_row(
                    ui,
                    "Output",
                    if snapshot.output_enabled { "ON" } else { "OFF" },
                );
                crate::ui::theme::kv_row(
                    ui,
                    "Display",
                    format!(
                        "{:.2} V / {:.3} A / {:.3} W",
                        snapshot.voltage_display, snapshot.current_display, snapshot.power_display
                    ),
                );
            }
        });

        crate::ui::theme::section(&mut columns[1], "Supported Devices", |ui| {
            for descriptor in supported_devices() {
                ui.label(RichText::new(descriptor.display_name).strong());
                crate::ui::theme::kv_row(ui, "ID", descriptor.id);
                crate::ui::theme::kv_row(
                    ui,
                    "Transport",
                    match descriptor.transport_kind {
                        TransportKind::LanScpi => "LAN / SCPI",
                        TransportKind::SerialModbus => "Serial / Modbus RTU",
                    },
                );
                crate::ui::theme::kv_row(
                    ui,
                    "Capabilities",
                    descriptor
                        .capabilities
                        .iter()
                        .map(capability_label)
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                ui.add_space(12.0);
            }
        });
    });

    ui.add_space(10.0);
    crate::ui::theme::section(ui, "Session Notes", |ui| {
        crate::ui::theme::muted(
            ui,
            "This v1 app stays focused on the Rigol DHO924S and Hanmatek HM310T while keeping the codebase ready for future devices, transports, and platforms.",
        );
    });
}

fn capability_label(capability: &CapabilityTag) -> &'static str {
    match capability {
        CapabilityTag::Connect => "Connect",
        CapabilityTag::Identity => "Identity",
        CapabilityTag::Status => "Status",
        CapabilityTag::Console => "SCPI Console",
        CapabilityTag::Screenshot => "Screenshot",
        CapabilityTag::WaveformExport => "Waveform Export",
        CapabilityTag::LiveTelemetry => "Live Telemetry",
        CapabilityTag::OutputControl => "Output Control",
        CapabilityTag::SetpointControl => "Setpoints",
        CapabilityTag::ProtectionControl => "Protections",
    }
}
