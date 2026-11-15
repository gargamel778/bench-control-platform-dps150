//! The HM310T in demo mode: the values of the UI mockups
//! (`docs/research/ui-redesign-mockups.html`).

use super::model::{HanmatekSnapshot, MemoryPreset, PRESET_COUNT, ProtectionStatus};
use super::supply::supply_data;
use crate::kinds::supply::demo::SupplyDemo;

const PORT: &str = "/dev/cu.usbserial-1420";
const PORT_WIDE: &str = "/dev/cu.usbserial-A50285BI";

/// The HM310T's demo: 12 V at 0.482 A with the output on; disconnected in the mixed demo.
pub fn demo() -> SupplyDemo {
    // Every protection bit.
    let trip = ProtectionStatus::new(0b1_1111).active_labels();
    SupplyDemo {
        port: PORT,
        wide_port: PORT_WIDE,
        data: supply_data(&snapshot()),
        wide: supply_data(&wide_snapshot()),
        trip: trip.into_iter().map(str::to_string).collect(),
        mixed: None,
        curve,
    }
}

/// What the HM310T reports in the demo.
pub(crate) fn snapshot() -> HanmatekSnapshot {
    let preset = |voltage, current| MemoryPreset { voltage, current };
    HanmatekSnapshot {
        output_enabled: true,
        voltage_setpoint: 12.0,
        current_setpoint: 2.0,
        voltage_display: 12.0,
        current_display: 0.482,
        power_display: 5.784,
        protection_status: ProtectionStatus::new(0),
        communication_address: 1,
        ovp: 13.0,
        ocp: 2.5,
        opp: 60.0,
        model_id: 3010,
        buzzer_enabled: Some(true),
        presets: [
            preset(3.3, 1.0),
            preset(5.0, 2.0),
            preset(9.0, 1.0),
            preset(12.0, 2.0),
            preset(15.0, 1.5),
            preset(24.0, 1.0),
        ],
    }
}

/// `snapshot()` with everything at its limit.
fn wide_snapshot() -> HanmatekSnapshot {
    let preset = MemoryPreset {
        voltage: 30.0,
        current: 10.0,
    };
    HanmatekSnapshot {
        output_enabled: true,
        voltage_display: 30.0,
        current_display: 10.0,
        power_display: 300.0,
        voltage_setpoint: 30.0,
        current_setpoint: 10.0,
        ovp: 30.0,
        ocp: 10.0,
        opp: 300.0,
        presets: [preset; PRESET_COUNT],
        ..snapshot()
    }
}

/// The 15 minutes of the trend: 12 V, the load at 0.3 A and from 40 % of the time on at
/// 0.482 A (the mockup's `psuData`); a fixed ripple stands in for its noise.
fn curve(share: f64, n: f64) -> (f64, f64) {
    let load = if share < 0.4 { 0.300 } else { 0.482 };
    (
        12.0 + 0.002 * (n * 1.3).sin(),
        load + 0.003 * (n * 0.7).sin(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo snapshot as `hanmatek_snapshot` in `src/app/demo.rs` had it before the demo moved
    /// into the device folder, copied value by value.
    fn todays_snapshot() -> HanmatekSnapshot {
        let preset = |voltage, current| MemoryPreset { voltage, current };
        HanmatekSnapshot {
            output_enabled: true,
            voltage_setpoint: 12.0,
            current_setpoint: 2.0,
            voltage_display: 12.0,
            current_display: 0.482,
            power_display: 5.784,
            protection_status: ProtectionStatus::new(0),
            communication_address: 1,
            ovp: 13.0,
            ocp: 2.5,
            opp: 60.0,
            model_id: 3010,
            buzzer_enabled: Some(true),
            presets: [
                preset(3.3, 1.0),
                preset(5.0, 2.0),
                preset(9.0, 1.0),
                preset(12.0, 2.0),
                preset(15.0, 1.5),
                preset(24.0, 1.0),
            ],
        }
    }

    /// What `apply_supply_wide` of `src/app/demo.rs` made of it.
    fn todays_wide_snapshot() -> HanmatekSnapshot {
        let mut wide = todays_snapshot();
        let preset = MemoryPreset {
            voltage: 30.0,
            current: 10.0,
        };
        wide.output_enabled = true;
        wide.voltage_display = 30.0;
        wide.current_display = 10.0;
        wide.power_display = 300.0;
        wide.voltage_setpoint = 30.0;
        wide.current_setpoint = 10.0;
        wide.ovp = 30.0;
        wide.ocp = 10.0;
        wide.opp = 300.0;
        wide.presets = [preset; 6];
        wide
    }

    #[test]
    fn the_demo_data_is_todays() {
        let demo = demo();
        // The reference: today's snapshots through the driver's own conversion.
        assert_eq!(demo.data, supply_data(&todays_snapshot()));
        assert_eq!(demo.wide, supply_data(&todays_wide_snapshot()));
        assert!(demo.wide.trips.is_empty(), "the wide state keeps the trips");
        assert_eq!(demo.trip, ["OVP", "OCP", "OPP", "OTP", "SCP"]);
        assert_eq!(demo.mixed, None, "disconnected in the mixed demo");
        assert_eq!(
            (demo.port, demo.wide_port),
            ("/dev/cu.usbserial-1420", "/dev/cu.usbserial-A50285BI")
        );
        // The mockup's values.
        let readings = (demo.data.voltage, demo.data.current, demo.data.power);
        let f = f64::from;
        assert_eq!(readings, (12.0, f(0.482_f32), f(5.784_f32)));
        assert!(demo.data.output_on);

        // Today's curve of the trend: 0.3 A, then 0.482 A from 40 % of the 15 minutes on.
        for n in [0.0_f64, 1.0, 718.0, 719.0, 720.0, 1799.0] {
            let share = n / 1799.0;
            let load = if share < 0.4 { 0.300 } else { 0.482 };
            let today = (
                12.0 + 0.002 * (n * 1.3).sin(),
                load + 0.003 * (n * 0.7).sin(),
            );
            assert_eq!((demo.curve)(share, n), today, "{n}");
        }
    }
}
