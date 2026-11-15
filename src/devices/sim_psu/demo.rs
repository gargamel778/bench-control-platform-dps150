//! The Sim PSU in demo mode: the model at 12 V into its 10 ohm load.

use super::driver::supply_data;
use super::model::{LIMITS, PRESET_COUNT, SimSupply};
use crate::kinds::supply::demo::{SupplyDemo, history};
use crate::kinds::supply::{SupplyData, SupplyField};

/// The Sim PSU's demo: 12 V at 1.2 A with the output on, in constant voltage; its trip is the
/// model's own; disconnected in the mixed demo. It has no port.
pub fn demo() -> SupplyDemo {
    let mut tripped = model();
    // Below the 1.2 A the load draws.
    tripped.set(SupplyField::Ocp, 1.0);
    SupplyDemo {
        port: "",
        wide_port: "",
        data: supply_data(&model()),
        wide: wide(),
        trip: supply_data(&tripped).trips,
        mixed: None,
        history: history(curve),
    }
}

/// The model of the demo: 12 V, 1.5 A, OVP 13 V, OCP 2 A, OPP 20 W, the output on.
fn model() -> SimSupply {
    let mut model = SimSupply::default();
    for (field, value) in [
        (SupplyField::Voltage, 12.0),
        (SupplyField::Current, 1.5),
        (SupplyField::Ovp, 13.0),
        (SupplyField::Ocp, 2.0),
        (SupplyField::Opp, 20.0),
    ] {
        model.set(field, value);
    }
    model.switch(true);
    model
}

/// Every value at its limit. The readings too, more than the 10 ohm load draws, so that each text
/// is as wide as it gets.
fn wide() -> SupplyData {
    let (volts, amps, watts) = (LIMITS.voltage, LIMITS.current, LIMITS.power);
    let mut model = SimSupply {
        values: [volts, amps, volts, amps, watts],
        presets: [(volts, amps); PRESET_COUNT],
        ..SimSupply::default()
    };
    model.switch(true);
    SupplyData {
        voltage: LIMITS.voltage,
        current: LIMITS.current,
        power: LIMITS.power,
        ..supply_data(&model)
    }
}

/// The 15 minutes of the trend, as the model measures them: the voltage setpoint at 5 V, at 9 V
/// from 40 % of the time on and at 12 V for the last 3 minutes, inside the 5-minute window.
fn curve(share: f64, _n: f64) -> (f64, f64) {
    let volts = if share < 0.4 {
        5.0
    } else if share < 0.8 {
        9.0
    } else {
        12.0
    };
    let mut model = model();
    model.set(SupplyField::Voltage, volts);
    let reading = model.reading();
    (reading.voltage, reading.current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::supply::demo::history;

    /// The curve of the trend as it was before the demo held its history, copied.
    fn todays_curve(share: f64, _n: f64) -> (f64, f64) {
        let volts = if share < 0.4 {
            5.0
        } else if share < 0.8 {
            9.0
        } else {
            12.0
        };
        let mut model = model();
        model.set(SupplyField::Voltage, volts);
        let reading = model.reading();
        (reading.voltage, reading.current)
    }

    #[test]
    fn the_demo_data_is_todays() {
        let demo = demo();
        assert_eq!(demo.history, history(todays_curve));
        assert_eq!((demo.port, demo.wide_port), ("", ""), "no port");
        assert_eq!(demo.mixed, None, "disconnected in the mixed demo");
    }
}
