//! The header of a supply page: name, maker and limits, connection, regulation and protection,
//! Refresh and Connect / Disconnect.

use eframe::egui::{
    Align, CornerRadius, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

use crate::app::HomeControlApp;
use crate::app::supplies::{Regulation, SupplyAction, SupplyKind, supply_limits};
use crate::core::types::ConnectionState;
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, MONO, UI, UI_SEMIBOLD, palette};
use crate::ui::console::widgets::{self, Chip, ChipKind, Dot, slot};

/// Space at both ends of the header.
const PADDING: f32 = 16.0;
/// Space between neighbours on the left.
const GAP: f32 = 10.0;
const NAME_SLOT: f32 = 64.0;
const SUB_SLOT: f32 = 136.0;
const BOX_WIDTH: f32 = 280.0;
const BOX_HEIGHT: f32 = 26.0;
/// Space inside the connection box at its ends, and between its parts.
const BOX_INSET: f32 = 9.0;
const BOX_GAP: f32 = 7.0;
const REFRESH_WIDTH: f32 = 70.0;
const CONNECT_WIDTH: f32 = 92.0;
const BUTTON_GAP: f32 = 8.0;

const PROVISIONAL: &str = "HM310T: OPP and protection decoding are provisional";
const NOT_CONNECTED: &str = "Not connected";

/// Everything the header shows.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderModel {
    pub name: &'static str,
    /// "Hanmatek, 30 V / 10 A"; "FNIRSI, 36 V / 8 A" with what the supply reports, "FNIRSI" before it did.
    pub sub: String,
    pub dot: Dot,
    /// "Connected", "Connecting...", "Not connected", "Error".
    pub state: &'static str,
    /// The saved port while connected; the error text after a failure; else empty.
    pub detail: String,
    /// IPS3608 with data: CV (`Ok`), "CC, current limited" (`Warn`), "mode 7" (`Neutral`).
    pub mode: Option<Chip>,
    /// With data: "Protection OK" (`Ok`) or the trip labels joined with " | " (`Bad`).
    pub protection: Option<Chip>,
    /// Deviation 23; HM310T only.
    pub provisional: Option<&'static str>,
    pub refresh_enabled: bool,
    pub connect_label: &'static str,
    pub connect_enabled: bool,
}

pub fn model(app: &HomeControlApp, kind: SupplyKind) -> HeaderModel {
    let connection = app.supply_connection(kind);
    let connected = *connection == ConnectionState::Connected;
    let data = app.supply_data(kind);
    let sub = match (kind, &data) {
        (SupplyKind::Fnirsi, None) => kind.maker().to_string(),
        (_, data) => {
            let limits = data
                .as_ref()
                .map_or_else(|| supply_limits(kind, None), |data| data.limits);
            format!(
                "{}, {} V / {} A",
                kind.maker(),
                limit_text(limits.voltage),
                limit_text(limits.current)
            )
        }
    };
    let (dot, state, detail) = match connection {
        ConnectionState::Connected => (Dot::Ok, "Connected", saved_port(app, kind)),
        ConnectionState::Connecting => (Dot::Busy, "Connecting...", String::new()),
        ConnectionState::Disconnected => (Dot::Off, NOT_CONNECTED, String::new()),
        ConnectionState::Error(error) => (Dot::Error, "Error", error.clone()),
    };
    // The chips only for data of this connection (deviation 31).
    let live = data.filter(|_| app.supply_live(kind));
    let mode = live
        .as_ref()
        .and_then(|data| data.regulation.as_ref())
        .map(|regulation| match regulation {
            Regulation::Cv => chip("CV", ChipKind::Ok),
            Regulation::Cc => chip("CC, current limited", ChipKind::Warn),
            Regulation::Unknown(text) => chip(text, ChipKind::Neutral),
        });
    let protection = live.as_ref().map(|data| {
        if data.trips.is_empty() {
            chip("Protection OK", ChipKind::Ok)
        } else {
            chip(&data.trips.join(" | "), ChipKind::Bad)
        }
    });
    HeaderModel {
        name: kind.name(),
        sub,
        dot,
        state,
        detail,
        mode,
        protection,
        provisional: (kind == SupplyKind::Hanmatek).then_some(PROVISIONAL),
        refresh_enabled: connected,
        connect_label: if connected { "Disconnect" } else { "Connect" },
        connect_enabled: *connection != ConnectionState::Connecting,
    }
}

fn chip(text: &str, kind: ChipKind) -> Chip {
    Chip {
        text: text.to_string(),
        kind,
    }
}

/// A limit rounded to two decimals, without trailing zeros: `30`, `8.2`.
fn limit_text(value: f64) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn saved_port(app: &HomeControlApp, kind: SupplyKind) -> String {
    match kind {
        SupplyKind::Hanmatek => app.settings.hanmatek_port.trim().to_string(),
        SupplyKind::Fnirsi => app.settings.fnirsi_port.trim().to_string(),
    }
}

/// The header in `ui.max_rect()`: from the left name, maker and limits, the connection box and the
/// chips; at the right Refresh and Connect / Disconnect.
pub fn show(app: &mut HomeControlApp, ui: &mut Ui, kind: SupplyKind) {
    let model = model(app, kind);
    let p = palette();
    let area = ui.max_rect();
    let column =
        |x: f32, width: f32| Rect::from_min_size(pos2(x, area.top()), vec2(width, area.height()));

    let name = column(area.left() + PADDING, NAME_SLOT);
    let font = theme::font(UI_SEMIBOLD, 15.0);
    let galley = controls::fitted(ui, model.name, font, p.text, NAME_SLOT);
    paint_from(ui, name, galley);
    let sub = column(name.right() + GAP, SUB_SLOT);
    let galley = controls::fitted(ui, &model.sub, theme::font(UI, 12.0), p.text3, SUB_SLOT);
    paint_from(ui, sub, galley);

    let connect = Rect::from_center_size(
        pos2(
            area.right() - PADDING - CONNECT_WIDTH / 2.0,
            area.center().y,
        ),
        vec2(CONNECT_WIDTH, area.height()),
    );
    let refresh = Rect::from_center_size(
        pos2(
            connect.left() - BUTTON_GAP - REFRESH_WIDTH / 2.0,
            area.center().y,
        ),
        vec2(REFRESH_WIDTH, area.height()),
    );

    let boxed = Rect::from_min_size(
        pos2(sub.right() + GAP, area.center().y - BOX_HEIGHT / 2.0),
        vec2(BOX_WIDTH, BOX_HEIGHT),
    );
    connection_box(ui, boxed, &model);

    let mut x = boxed.right();
    let chips = [
        ("supply.header.mode", &model.mode),
        ("supply.header.protection", &model.protection),
    ];
    for (name, chip) in chips {
        let Some(chip) = chip else {
            continue;
        };
        let room = Rect::from_x_y_ranges(x + GAP..=refresh.left() - GAP, area.y_range());
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(name)
                .max_rect(room)
                .layout(Layout::left_to_right(Align::Center)),
        );
        widgets::chip(&mut child, chip);
        let rect = child.min_rect();
        ui.interact(rect, controls::id(name), Sense::hover());
        x = rect.right();
    }
    let protection = controls::id("supply.header.protection");
    tip(
        ui,
        &[protection],
        model.protection.as_ref().and(model.provisional),
    );

    slot(
        ui,
        refresh,
        "supply.header.refresh",
        model.refresh_enabled,
        |ui| {
            let clicked =
                controls::button(ui, "supply.refresh", "Refresh", REFRESH_WIDTH, Look::Plain)
                    .clicked();
            if clicked && model.refresh_enabled {
                app.supply_act(kind, SupplyAction::Refresh);
            }
        },
    );
    let off = (!model.refresh_enabled).then_some(NOT_CONNECTED);
    tip(ui, &[controls::id("supply.refresh")], off);

    slot(
        ui,
        connect,
        "supply.header.connect",
        model.connect_enabled,
        |ui| {
            let label = model.connect_label;
            let clicked =
                controls::button(ui, "supply.connect", label, CONNECT_WIDTH, Look::Plain).clicked();
            if clicked && model.connect_enabled {
                let action = if *app.supply_connection(kind) == ConnectionState::Connected {
                    SupplyAction::Disconnect
                } else {
                    SupplyAction::Connect
                };
                app.supply_act(kind, action);
            }
        },
    );
}

/// The connection box: a dot, the state and the port or the error text, which may be cut and
/// shows in full on hover.
fn connection_box(ui: &mut Ui, rect: Rect, model: &HeaderModel) {
    let p = palette();
    let name = "supply.header.box";
    ui.interact(rect, controls::id(name), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        p.bg2,
        Stroke::new(1.0, p.line),
        StrokeKind::Inside,
    );
    let mut inner = ui.new_child(
        UiBuilder::new()
            .id_salt(name)
            .max_rect(rect.shrink2(vec2(BOX_INSET, 0.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    inner.spacing_mut().item_spacing.x = 0.0;
    widgets::dot(&mut inner, model.dot);
    inner.add_space(BOX_GAP);
    let font = theme::font(UI, 12.0);
    let state = controls::fitted(&inner, model.state, font, p.text, inner.available_width());
    place(&mut inner, state);
    if !model.detail.is_empty() {
        inner.add_space(BOX_GAP);
        let font = theme::font(MONO, 11.5);
        let width = inner.available_width();
        let detail = controls::cut(&inner, &model.detail, font, p.text2, width);
        place(&mut inner, detail);
        tip(ui, &[controls::id(name)], Some(&model.detail));
    }
}

/// `galley` as the next item of `ui`.
fn place(ui: &mut Ui, galley: std::sync::Arc<eframe::egui::Galley>) {
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, palette().text);
}

/// `galley` vertically centred in `rect`, from its left edge.
fn paint_from(ui: &Ui, rect: Rect, galley: std::sync::Arc<eframe::egui::Galley>) {
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, palette().text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::ui::console::supply::tests::warnings;
    use crate::ui::console::testing::{Bench, Driver, assert_region_fits, supply_benches};

    const HM: SupplyKind = SupplyKind::Hanmatek;
    const IPS: SupplyKind = SupplyKind::Fnirsi;

    fn model_of(kind: SupplyKind, states: &[DemoState]) -> HeaderModel {
        model(&Bench::supply(kind, [1440.0, 900.0], states).app, kind)
    }

    fn chip(text: &str, kind: ChipKind) -> Option<Chip> {
        Some(Chip {
            text: text.into(),
            kind,
        })
    }

    fn set_connection(bench: &mut Bench, kind: SupplyKind, state: ConnectionState) {
        match kind {
            SupplyKind::Hanmatek => bench.app.hanmatek_connection = state,
            SupplyKind::Fnirsi => bench.app.fnirsi_connection = state,
        }
    }

    #[test]
    fn the_header_says_who_and_how_connected() {
        let hm = model_of(HM, &[]);
        assert_eq!(hm.name, "HM310T");
        assert_eq!(hm.sub, "Hanmatek, 30 V / 10 A");
        assert_eq!(hm.dot, Dot::Ok);
        assert_eq!(hm.state, "Connected");
        assert_eq!(hm.detail, "/dev/cu.usbserial-1420");
        assert_eq!(hm.mode, None);
        assert_eq!(hm.protection, chip("Protection OK", ChipKind::Ok));
        assert!(hm.provisional.is_some());
        assert_eq!(hm.connect_label, "Disconnect");
        assert!(hm.refresh_enabled && hm.connect_enabled);

        let ips = model_of(IPS, &[]);
        assert_eq!(ips.name, "IPS3608");
        assert_eq!(ips.sub, "FNIRSI, 36 V / 8 A");
        assert_eq!(ips.mode, chip("CC, current limited", ChipKind::Warn));
        assert_eq!(ips.provisional, None);

        let wide = model_of(IPS, &[DemoState::SupplyWide]);
        assert_eq!(wide.sub, "FNIRSI, 36 V / 8.2 A");
        assert_eq!(wide.mode, chip("CV", ChipKind::Ok));

        let trip = model_of(HM, &[DemoState::SupplyTrip]);
        assert_eq!(
            trip.protection,
            chip("OVP | OCP | OPP | OTP | SCP", ChipKind::Bad)
        );
        let trip = model_of(IPS, &[DemoState::SupplyTrip]);
        assert_eq!(trip.protection, chip("OCP", ChipKind::Bad));
    }

    #[test]
    fn a_supply_that_is_not_connected_has_no_chips_and_offers_connect() {
        for kind in SupplyKind::ALL {
            let off = model_of(kind, &[DemoState::SupplyOff]);
            assert_eq!(off.state, "Not connected", "{kind:?}");
            assert_eq!(off.dot, Dot::Off, "{kind:?}");
            assert_eq!((off.mode, off.protection), (None, None), "{kind:?}");
            assert!(!off.refresh_enabled, "{kind:?}");
            assert_eq!(off.connect_label, "Connect", "{kind:?}");
            assert!(off.connect_enabled, "{kind:?}");
        }

        let mixed = Bench::supply_mixed(IPS, [1440.0, 900.0]);
        let failed = model(&mixed.app, IPS);
        assert_eq!(failed.state, "Error");
        assert_eq!(failed.dot, Dot::Error);
        let ConnectionState::Error(error) = &mixed.app.fnirsi_connection else {
            panic!("the IPS3608 of the mixed demo has no error");
        };
        assert_eq!(&failed.detail, error);
        assert_eq!(failed.sub, "FNIRSI");
        assert!(failed.connect_enabled);

        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            set_connection(&mut bench, kind, ConnectionState::Connecting);
            let connecting = model(&bench.app, kind);
            assert_eq!(connecting.state, "Connecting...", "{kind:?}");
            assert_eq!(connecting.connect_label, "Connect", "{kind:?}");
            assert!(!connecting.connect_enabled, "{kind:?}");
        }
    }

    #[test]
    fn connected_with_only_the_snapshot_of_the_previous_connection_shows_no_chips() {
        use crate::devices::fnirsi::runtime::FnirsiEvent;
        use crate::devices::hanmatek::runtime::HanmatekEvent;
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            // The worker announces a connection and no snapshot follows (deviation 31).
            let connected = ConnectionState::Connected;
            match kind {
                SupplyKind::Hanmatek => bench
                    .hanmatek_events
                    .send(HanmatekEvent::ConnectionStateChanged(connected))
                    .unwrap(),
                SupplyKind::Fnirsi => bench
                    .fnirsi_events
                    .send(FnirsiEvent::ConnectionStateChanged(connected))
                    .unwrap(),
            }
            bench.frames(2);
            assert!(bench.app.supply_data(kind).is_some(), "{kind:?}");
            assert!(!bench.app.supply_live(kind), "{kind:?}");
            let header = model(&bench.app, kind);
            assert_eq!(header.state, "Connected", "{kind:?}");
            assert_eq!((header.mode, header.protection), (None, None), "{kind:?}");
            assert!(!bench.shown("supply.header.mode"), "{kind:?}");
            assert!(!bench.shown("supply.header.protection"), "{kind:?}");
        }
    }

    #[test]
    fn the_header_buttons_send_what_the_table_says() {
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            bench.click("supply.refresh");
            assert_eq!(bench.sent_to(kind), ["RefreshNow"], "{kind:?}");
            bench.click("supply.connect");
            assert_eq!(bench.sent_to(kind), ["Disconnect"], "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyOff]);
            bench.click("supply.connect");
            let sent = bench.sent_to(kind);
            assert!(
                sent.len() == 1 && sent[0].starts_with("Connect("),
                "{kind:?}: {sent:?}"
            );
            bench.click("supply.refresh");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[]);
            set_connection(&mut bench, kind, ConnectionState::Connecting);
            bench.frame();
            bench.click("supply.connect");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");

            let mut bench = Bench::supply(kind, [1440.0, 900.0], &[DemoState::SupplyOff]);
            match kind {
                SupplyKind::Hanmatek => bench.app.settings.hanmatek_port = String::new(),
                SupplyKind::Fnirsi => bench.app.settings.fnirsi_port = String::new(),
            }
            bench.click("supply.connect");
            assert_eq!(bench.sent_to(kind), Vec::<String>::new(), "{kind:?}");
            let expected = match kind {
                SupplyKind::Hanmatek => "Choose a Hanmatek serial port first.",
                SupplyKind::Fnirsi => "Choose an IPS3608 serial port first.",
            };
            assert_eq!(warnings(&bench), [expected], "{kind:?}");
        }
    }

    /// The right edge of the last of the connection box and the chips that was drawn.
    fn last_item_right(bench: &Bench) -> f32 {
        [
            "supply.header.box",
            "supply.header.mode",
            "supply.header.protection",
        ]
        .into_iter()
        .filter(|name| bench.shown(name))
        .map(|name| bench.rect(name).right())
        .fold(f32::MIN, f32::max)
    }

    #[test]
    fn the_header_fits_at_every_size_and_scale() {
        let names = ["supply.refresh", "supply.connect"];
        let region = "supply.region.header";
        for states in [
            &[][..],
            &[DemoState::SupplyWide][..],
            &[DemoState::SupplyTrip][..],
            &[DemoState::SupplyOff][..],
        ] {
            for (label, _, mut bench) in supply_benches(states) {
                let what = format!("{label} {states:?}");
                assert_region_fits(&mut bench, region, &names, &what);
                let right = last_item_right(&bench);
                assert!(
                    right < bench.rect("supply.refresh").left(),
                    "{what}: the chips reach {right}"
                );
            }
        }
        for kind in SupplyKind::ALL {
            let mut bench = Bench::supply_mixed(kind, [1200.0, 740.0]);
            let what = format!("{} mixed", kind.name());
            assert_region_fits(&mut bench, region, &names, &what);
            let right = last_item_right(&bench);
            assert!(right < bench.rect("supply.refresh").left(), "{what}");
        }
    }
}
