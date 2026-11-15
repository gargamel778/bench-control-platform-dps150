//! The IPS3608 in demo mode: the values of the UI mockups
//! (`docs/research/ui-redesign-mockups.html`).

use super::model::{FnirsiSnapshot, MemoryPreset, PRESET_COUNT, ProtectionState, RegulationMode};
use super::supply::supply_data;
use crate::kinds::supply::demo::SupplyDemo;

const PORT: &str = "/dev/cu.usbmodem14201";
const PORT_WIDE: &str = "/dev/cu.usbmodem1420112345";
/// How the mixed demo's connect failed.
const ERROR: &str = "Failed to open /dev/cu.usbmodem14201: No such file or directory (os error 2)";

/// The IPS3608's demo: in constant current at 1.2 A with the output on; failed to connect in
/// the mixed demo.
pub fn demo() -> SupplyDemo {
    SupplyDemo {
        port: PORT,
        wide_port: PORT_WIDE,
        data: supply_data(&snapshot()),
        wide: supply_data(&wide_snapshot()),
        trip: vec![ProtectionState::new(2).to_string()],
        mixed: Some(ERROR.to_string()),
        curve,
    }
}

/// What the IPS3608 reports in the demo: in constant current, the load asks for more than the
/// 1.2 A limit.
pub(crate) fn snapshot() -> FnirsiSnapshot {
    let preset = |voltage, current| MemoryPreset { voltage, current };
    FnirsiSnapshot {
        model: "IPS3608".to_string(),
        input_voltage: 48.02,
        voltage_setpoint: 5.0,
        current_setpoint: 1.2,
        voltage_output: 4.862,
        current_output: 1.2,
        power_output: 5.834,
        temperature: 31.4,
        presets: [
            preset(3.3, 0.5),
            preset(5.0, 1.2),
            preset(9.0, 2.0),
            preset(12.0, 1.0),
            preset(19.5, 3.25),
            preset(24.0, 0.5),
        ],
        ovp: 6.0,
        ocp: 1.5,
        opp: 50.0,
        otp: 80.0,
        lvp: 10.0,
        brightness: 10,
        volume: 5,
        metering_enabled: true,
        capacity_ah: 0.4213,
        energy_wh: 2.1045,
        output_enabled: true,
        protection: ProtectionState::new(0),
        regulation_mode: RegulationMode::ConstantCurrent,
        max_voltage: 36.0,
        max_current: 8.0,
    }
}

/// `snapshot()` with everything at its limit, in constant voltage.
fn wide_snapshot() -> FnirsiSnapshot {
    let preset = MemoryPreset {
        voltage: 36.0,
        current: 8.2,
    };
    FnirsiSnapshot {
        regulation_mode: RegulationMode::ConstantVoltage,
        output_enabled: true,
        voltage_output: 36.0,
        current_output: 8.2,
        power_output: 295.2,
        voltage_setpoint: 36.0,
        current_setpoint: 8.2,
        ovp: 36.0,
        ocp: 8.2,
        opp: 295.2,
        otp: 100.0,
        lvp: 48.0,
        energy_wh: 1234.5678,
        capacity_ah: 1234.5678,
        temperature: 85.5,
        max_voltage: 36.0,
        max_current: 8.2,
        presets: [preset; PRESET_COUNT],
        ..snapshot()
    }
}

/// The 15 minutes of the trend: the load asks for more and more current until the 1.2 A limit
/// holds it and the voltage drops.
fn curve(share: f64, n: f64) -> (f64, f64) {
    const LIMIT: f64 = 1.2;
    let demand = if share < 0.22 {
        0.35
    } else if share < 0.5 {
        0.8
    } else if share < 0.62 {
        0.8 + (share - 0.5) / 0.12 * 0.55
    } else {
        1.35
    };
    if demand > LIMIT {
        let voltage = 5.0 - (demand - LIMIT) * 0.92 + 0.002 * (n * 1.3).sin();
        (voltage, LIMIT + 0.001 * (n * 0.7).sin())
    } else {
        (
            5.0 + 0.0015 * (n * 1.3).sin(),
            demand + 0.004 * (n * 0.7).sin(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::supply::Regulation;

    /// The demo snapshot as `fnirsi_snapshot` in `src/app/demo.rs` had it before the demo moved
    /// into the device folder, copied value by value.
    fn todays_snapshot() -> FnirsiSnapshot {
        let preset = |voltage, current| MemoryPreset { voltage, current };
        FnirsiSnapshot {
            model: "IPS3608".to_string(),
            input_voltage: 48.02,
            voltage_setpoint: 5.0,
            current_setpoint: 1.2,
            voltage_output: 4.862,
            current_output: 1.2,
            power_output: 5.834,
            temperature: 31.4,
            presets: [
                preset(3.3, 0.5),
                preset(5.0, 1.2),
                preset(9.0, 2.0),
                preset(12.0, 1.0),
                preset(19.5, 3.25),
                preset(24.0, 0.5),
            ],
            ovp: 6.0,
            ocp: 1.5,
            opp: 50.0,
            otp: 80.0,
            lvp: 10.0,
            brightness: 10,
            volume: 5,
            metering_enabled: true,
            capacity_ah: 0.4213,
            energy_wh: 2.1045,
            output_enabled: true,
            protection: ProtectionState::new(0),
            regulation_mode: RegulationMode::ConstantCurrent,
            max_voltage: 36.0,
            max_current: 8.0,
        }
    }

    /// What `apply_supply_wide` of `src/app/demo.rs` made of it.
    fn todays_wide_snapshot() -> FnirsiSnapshot {
        let mut wide = todays_snapshot();
        let preset = MemoryPreset {
            voltage: 36.0,
            current: 8.2,
        };
        wide.regulation_mode = RegulationMode::ConstantVoltage;
        wide.output_enabled = true;
        wide.voltage_output = 36.0;
        wide.current_output = 8.2;
        wide.power_output = 295.2;
        wide.voltage_setpoint = 36.0;
        wide.current_setpoint = 8.2;
        wide.ovp = 36.0;
        wide.ocp = 8.2;
        wide.opp = 295.2;
        wide.otp = 100.0;
        wide.lvp = 48.0;
        wide.energy_wh = 1234.5678;
        wide.capacity_ah = 1234.5678;
        wide.temperature = 85.5;
        wide.max_voltage = 36.0;
        wide.max_current = 8.2;
        wide.presets = [preset; 6];
        wide
    }

    /// `ips_reading` of `src/app/demo.rs`.
    fn todays_curve(share: f64, n: f64) -> (f64, f64) {
        const LIMIT: f64 = 1.2;
        let demand = if share < 0.22 {
            0.35
        } else if share < 0.5 {
            0.8
        } else if share < 0.62 {
            0.8 + (share - 0.5) / 0.12 * 0.55
        } else {
            1.35
        };
        if demand > LIMIT {
            let voltage = 5.0 - (demand - LIMIT) * 0.92 + 0.002 * (n * 1.3).sin();
            (voltage, LIMIT + 0.001 * (n * 0.7).sin())
        } else {
            (
                5.0 + 0.0015 * (n * 1.3).sin(),
                demand + 0.004 * (n * 0.7).sin(),
            )
        }
    }

    #[test]
    fn the_demo_data_is_todays() {
        let demo = demo();
        // The reference: today's snapshots through the driver's own conversion.
        assert_eq!(demo.data, supply_data(&todays_snapshot()));
        assert_eq!(demo.wide, supply_data(&todays_wide_snapshot()));
        assert!(demo.wide.trips.is_empty(), "the wide state keeps the trips");
        assert_eq!(demo.trip, ["OCP"]);
        let error = "Failed to open /dev/cu.usbmodem14201: No such file or directory (os error 2)";
        assert_eq!(
            demo.mixed.as_deref(),
            Some(error),
            "failed in the mixed demo"
        );
        assert_eq!(
            (demo.port, demo.wide_port),
            ("/dev/cu.usbmodem14201", "/dev/cu.usbmodem1420112345")
        );
        // The mockup's values: in constant current, the load asks for more than 1.2 A.
        let readings = (demo.data.voltage, demo.data.current, demo.data.power);
        let f = f64::from;
        assert_eq!(readings, (f(4.862_f32), f(1.2_f32), f(5.834_f32)));
        assert_eq!(demo.data.regulation, Some(Regulation::Cc));

        for n in (0..1800).step_by(7).chain([1799]) {
            let n = f64::from(n);
            let share = n / 1799.0;
            assert_eq!((demo.curve)(share, n), todays_curve(share, n), "{n}");
        }
    }
}
