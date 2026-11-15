//! The header of a supply page: name, maker and limits, connection, regulation and protection,
//! Refresh and Connect / Disconnect.

use eframe::egui::{Align, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};

use super::values::plain;
use super::{NOT_CONNECTED, connect_or_disconnect, paint_from};
use crate::app::BenchControlApp;
use crate::app::supplies::{SupplyKind, supply_limits};
use crate::core::types::ConnectionState;
use crate::kinds::supply::{Regulation, SupplyAction};
use crate::ui::console::controls::{self, Look, tip};
use crate::ui::console::theme::{self, UI, UI_SEMIBOLD, palette};
use crate::ui::console::widgets::{self, Chip, ChipKind, Dot, slot};

/// Space at both ends of the header.
const PADDING: f32 = 16.0;
/// Space between neighbours on the left.
const GAP: f32 = 10.0;
const NAME_SLOT: f32 = 64.0;
const SUB_SLOT: f32 = 136.0;
const BOX_WIDTH: f32 = 280.0;
const BOX_HEIGHT: f32 = 26.0;
const REFRESH_WIDTH: f32 = 70.0;
const CONNECT_WIDTH: f32 = 92.0;
const BUTTON_GAP: f32 = 8.0;

const PROVISIONAL: &str = "HM310T: OPP and protection decoding are provisional";
/// The connection state's text while disconnected.
const STATE_DISCONNECTED: &str = "Not connected";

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

pub fn model(app: &BenchControlApp, kind: SupplyKind) -> HeaderModel {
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
                plain(limits.voltage, 2),
                plain(limits.current, 2)
            )
        }
    };
    let (dot, state, detail) = match connection {
        ConnectionState::Connected => (Dot::Ok, "Connected", saved_port(app, kind)),
        ConnectionState::Connecting => (Dot::Busy, "Connecting...", String::new()),
        ConnectionState::Disconnected => (Dot::Off, STATE_DISCONNECTED, String::new()),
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

fn saved_port(app: &BenchControlApp, kind: SupplyKind) -> String {
    match kind {
        SupplyKind::Hanmatek => app.settings.hanmatek_port.trim().to_string(),
        SupplyKind::Fnirsi => app.settings.fnirsi_port.trim().to_string(),
    }
}

/// The header in `ui.max_rect()`: from the left name, maker and limits, the connection box and the
/// chips; at the right Refresh and Connect / Disconnect.
pub fn show(app: &mut BenchControlApp, ui: &mut Ui, kind: SupplyKind) {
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
    let (dot, state, detail) = (model.dot, model.state, &model.detail);
    widgets::connection_box(ui, boxed, "supply.header.box", dot, state, detail);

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
            if clicked {
                connect_or_disconnect(app, kind);
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::capture::DemoState;
    use crate::ui::console::supply::tests::warnings;
    use crate::ui::console::testing::{
        Bench, Driver, HM, IPS, REAL_SUPPLIES, assert_region_fits, kind_of, supply_benches,
        supply_ids,
    };

    fn model_of(id: &str, states: &[DemoState]) -> HeaderModel {
        model(&Bench::supply(id, [1440.0, 900.0], states).app, kind_of(id))
    }

    fn chip(text: &str, kind: ChipKind) -> Option<Chip> {
        Some(Chip {
            text: text.into(),
            kind,
        })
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
        for id in supply_ids() {
            let off = model_of(id, &[DemoState::SupplyOff]);
            assert_eq!(off.state, "Not connected", "{id}");
            assert_eq!(off.dot, Dot::Off, "{id}");
            assert_eq!((off.mode, off.protection), (None, None), "{id}");
            assert!(!off.refresh_enabled, "{id}");
            assert_eq!(off.connect_label, "Connect", "{id}");
            assert!(off.connect_enabled, "{id}");
        }

        let mixed = Bench::supply_mixed(IPS, [1440.0, 900.0]);
        let failed = model(&mixed.app, kind_of(IPS));
        assert_eq!(failed.state, "Error");
        assert_eq!(failed.dot, Dot::Error);
        let ConnectionState::Error(error) = &mixed.app.fnirsi_connection else {
            panic!("the IPS3608 of the mixed demo has no error");
        };
        assert_eq!(&failed.detail, error);
        assert_eq!(failed.sub, "FNIRSI");
        assert!(failed.connect_enabled);

        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.deliver_connection(id, ConnectionState::Connecting);
            bench.frame();
            let connecting = model(&bench.app, kind_of(id));
            assert_eq!(connecting.state, "Connecting...", "{id}");
            assert_eq!(connecting.connect_label, "Connect", "{id}");
            assert!(!connecting.connect_enabled, "{id}");
        }
    }

    #[test]
    fn connected_with_only_the_snapshot_of_the_previous_connection_shows_no_chips() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            // The worker announces a connection and no snapshot follows (deviation 31).
            bench.deliver_connection(id, ConnectionState::Connected);
            bench.frames(2);
            let kind = kind_of(id);
            assert!(bench.app.supply_data(kind).is_some(), "{id}");
            assert!(!bench.app.supply_live(kind), "{id}");
            let header = model(&bench.app, kind);
            assert_eq!(header.state, "Connected", "{id}");
            assert_eq!((header.mode, header.protection), (None, None), "{id}");
            assert!(!bench.shown("supply.header.mode"), "{id}");
            assert!(!bench.shown("supply.header.protection"), "{id}");
        }
    }

    #[test]
    fn the_header_buttons_send_what_the_table_says() {
        for id in REAL_SUPPLIES {
            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.click("supply.refresh");
            assert_eq!(bench.sent_to(id), ["RefreshNow"], "{id}");
            bench.click("supply.connect");
            assert_eq!(bench.sent_to(id), ["Disconnect"], "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyOff]);
            bench.click("supply.connect");
            let sent = bench.sent_to(id);
            assert!(
                sent.len() == 1 && sent[0].starts_with("Connect("),
                "{id}: {sent:?}"
            );
            bench.click("supply.refresh");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[]);
            bench.deliver_connection(id, ConnectionState::Connecting);
            bench.frame();
            bench.click("supply.connect");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");

            let mut bench = Bench::supply(id, [1440.0, 900.0], &[DemoState::SupplyOff]);
            match id {
                HM => bench.app.settings.hanmatek_port = String::new(),
                IPS => bench.app.settings.fnirsi_port = String::new(),
                _ => unreachable!("{id}"),
            }
            bench.click("supply.connect");
            assert_eq!(bench.sent_to(id), Vec::<String>::new(), "{id}");
            let expected = match id {
                HM => "Choose a Hanmatek serial port first.",
                IPS => "Choose an IPS3608 serial port first.",
                _ => unreachable!("{id}"),
            };
            assert_eq!(warnings(&bench), [expected], "{id}");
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
        for id in supply_ids() {
            let mut bench = Bench::supply_mixed(id, [1200.0, 740.0]);
            let what = format!("{id} mixed");
            assert_region_fits(&mut bench, region, &names, &what);
            let right = last_item_right(&bench);
            assert!(right < bench.rect("supply.refresh").left(), "{what}");
        }
    }
}
