//! The DPS-150 in demo mode: on a 20 V USB-PD input, 5 V into a load that draws more and more
//! current, in constant voltage.

use super::model::{
    Identity, Maxima, MemoryPreset, PRESET_COUNT, ProtectionState, RegulationMode, Snapshot,
};
use super::supply::supply_data;
use crate::kinds::supply::demo::{SupplyDemo, history};

/// A port name as macOS shows one, its serial number left out.
const PORT: &str = "/dev/cu.usbmodemXXXX";
/// As long as a port name gets.
const PORT_WIDE: &str = "/dev/cu.usbmodemXXXXXXXXXX";
/// How the mixed demo's connect failed: the port is the IPS3608's, which has the same USB id.
const ERROR: &str = "the supply on this port reports the model \"IPS3608\", not a DPS-150";

/// The DPS-150's demo: 5 V at 0.62 A with the output on; its trip an OCP; in the mixed demo a
/// connect refused for another model.
pub fn demo() -> SupplyDemo {
    let identity = identity();
    let tripped = Snapshot {
        protection: ProtectionState::new(2),
        ..snapshot()
    };
    SupplyDemo {
        port: PORT,
        wide_port: PORT_WIDE,
        data: supply_data(&identity, &snapshot()),
        wide: supply_data(&wide_identity(), &wide_snapshot()),
        trip: supply_data(&identity, &tripped).trips,
        mixed: Some(ERROR.to_string()),
        history: history(curve),
    }
}

/// What the supply says of itself in the demo: the versions a DPS-150 gave at the bench.
fn identity() -> Identity {
    Identity {
        model: "DPS-150".to_string(),
        hardware: Some("V1.0".to_string()),
        firmware: Some("V1.2".to_string()),
        address: Some(1),
    }
}

/// The identity with the widest versions.
fn wide_identity() -> Identity {
    Identity {
        hardware: Some("V10.10".to_string()),
        firmware: Some("V10.10".to_string()),
        address: Some(255),
        ..identity()
    }
}

/// What the DPS-150 reports in the demo: 5 V set, 1 A limit, the load draws 0.62 A.
pub(crate) fn snapshot() -> Snapshot {
    let preset = |voltage, current| MemoryPreset { voltage, current };
    Snapshot {
        input_voltage: 20.1,
        voltage_setpoint: 5.0,
        current_setpoint: 1.0,
        voltage_output: 4.998,
        current_output: 0.62,
        power_output: 3.099,
        temperature: 28.6,
        presets: [
            preset(3.3, 0.5),
            preset(5.0, 1.0),
            preset(9.0, 1.0),
            preset(12.0, 1.0),
            preset(15.0, 0.8),
            preset(19.5, 0.5),
        ],
        ovp: 6.0,
        ocp: 2.0,
        opp: 20.0,
        otp: 80.0,
        lvp: 15.0,
        brightness: 10,
        volume: 5,
        metering_enabled: true,
        charge_ah: 0.1873,
        energy_wh: 0.9361,
        output_enabled: true,
        protection: ProtectionState::new(0),
        regulation: RegulationMode::ConstantVoltage,
        max_voltage: 19.9,
        max_current: 5.1,
        maxima: Maxima {
            ovp: Some(31.0),
            ocp: Some(5.2),
            opp: Some(155.0),
            otp: Some(100.0),
            lvp: Some(30.0),
        },
    }
}

/// `snapshot()` with everything at its limit, in constant current.
fn wide_snapshot() -> Snapshot {
    let preset = MemoryPreset {
        voltage: 30.0,
        current: 5.1,
    };
    Snapshot {
        regulation: RegulationMode::ConstantCurrent,
        input_voltage: 30.2,
        voltage_output: 30.0,
        current_output: 5.1,
        power_output: 150.0,
        voltage_setpoint: 30.0,
        current_setpoint: 5.1,
        ovp: 30.0,
        ocp: 5.1,
        opp: 150.0,
        otp: 100.0,
        lvp: 30.0,
        energy_wh: 1234.5678,
        charge_ah: 1234.5678,
        temperature: 85.5,
        brightness: 15,
        volume: 15,
        max_voltage: 30.0,
        max_current: 5.1,
        presets: [preset; PRESET_COUNT],
        ..snapshot()
    }
}

/// The 15 minutes of the trend: 5 V into a load that draws 0.3 A, then 0.45 A, then rises to the
/// 0.62 A of the demo; the voltage sags a few millivolts with the current.
fn curve(share: f64, n: f64) -> (f64, f64) {
    let load = if share < 0.3 {
        0.3
    } else if share < 0.6 {
        0.45
    } else if share < 0.7 {
        0.45 + (share - 0.6) / 0.1 * 0.17
    } else {
        0.62
    };
    let current = load + 0.003 * (n * 0.7).sin();
    (5.0 - 0.003 * current + 0.001 * (n * 1.3).sin(), current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::supply::Regulation;

    #[test]
    fn the_demo_is_a_dps150_at_5_v_in_constant_voltage() {
        let demo = demo();
        assert_eq!(demo.data, supply_data(&identity(), &snapshot()));
        let readings = (demo.data.voltage, demo.data.current, demo.data.power);
        let f = f64::from;
        assert_eq!(readings, (f(4.998_f32), f(0.62_f32), f(3.099_f32)));
        assert_eq!(demo.data.regulation, Some(Regulation::Cv));
        assert!(demo.data.output_on && demo.data.trips.is_empty());
        assert!(demo.wide.trips.is_empty(), "the wide state keeps the trips");
        assert_eq!(demo.trip, ["OCP"]);
        assert_eq!(
            demo.mixed.as_deref(),
            Some(ERROR),
            "refused in the mixed demo"
        );
        assert_eq!(demo.history.len(), 1800);
        // The trend ends at the demo's reading.
        let last = demo.history.last().unwrap();
        assert!((last.current - 0.62).abs() < 0.01, "{last:?}");
        assert!((last.voltage - 5.0).abs() < 0.01, "{last:?}");
        // The wide state is at the rating.
        let limits = demo.wide.limits;
        assert_eq!((limits.voltage, limits.power), (30.0, 150.0));
    }
}
