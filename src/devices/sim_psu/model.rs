//! The Sim PSU itself: a supply in memory with setpoints, protection, an output and six presets,
//! driving a fixed 10 ohm load. A real supply's folder has its device's state here instead.

use crate::kinds::supply::{Limits, Regulation, SupplyField};

/// The resistance of the load on the output.
pub const LOAD_OHMS: f64 = 10.0;
/// The most the supply takes as a setpoint, a protection value or a preset.
pub const LIMITS: Limits = Limits {
    voltage: 30.0,
    current: 5.0,
    power: 150.0,
    ovp: None,
};
pub const PRESET_COUNT: usize = 6;

/// What the output measures.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub voltage: f64,
    pub current: f64,
    pub power: f64,
    pub regulation: Regulation,
}

/// The supply's state. The methods are the way to change it (the fields are public, so nothing
/// enforces that): each one that changes the reading trips a protection the reading is above.
#[derive(Debug, Clone, PartialEq)]
pub struct SimSupply {
    /// Voltage and current setpoint, OVP, OCP and OPP, by `SupplyField::index`.
    pub values: [f64; 5],
    pub output_on: bool,
    /// Voltage and current of the presets M1 to M6.
    pub presets: [(f64, f64); PRESET_COUNT],
    /// The protection that switched the output off, until the output is switched again.
    pub trip: Option<&'static str>,
}

impl Default for SimSupply {
    /// What a connect finds: 5 V and 1 A, the protections at the limits, the output off.
    fn default() -> Self {
        Self {
            values: [5.0, 1.0, LIMITS.voltage, LIMITS.current, LIMITS.power],
            output_on: false,
            presets: [
                (3.3, 0.5),
                (5.0, 1.0),
                (9.0, 1.0),
                (12.0, 1.5),
                (15.0, 2.0),
                (24.0, 3.0),
            ],
            trip: None,
        }
    }
}

impl SimSupply {
    /// With the output on, constant voltage while the load draws at most the current setpoint
    /// (`V / LOAD_OHMS <= I`); else constant current at the setpoint, with the voltage that drives
    /// it through the load. With the output off nothing is measured.
    pub fn reading(&self) -> Reading {
        let [voltage, current, ..] = self.values;
        let (voltage, current, regulation) = if !self.output_on {
            (0.0, 0.0, Regulation::Cv)
        } else if voltage / LOAD_OHMS <= current {
            (voltage, voltage / LOAD_OHMS, Regulation::Cv)
        } else {
            (current * LOAD_OHMS, current, Regulation::Cc)
        };
        Reading {
            voltage,
            current,
            power: voltage * current,
            regulation,
        }
    }

    /// Sets `field` to `value`, at most its limit, and returns the value kept.
    pub fn set(&mut self, field: SupplyField, value: f64) -> f64 {
        let limit = match field {
            SupplyField::Voltage | SupplyField::Ovp => LIMITS.voltage,
            SupplyField::Current | SupplyField::Ocp => LIMITS.current,
            SupplyField::Opp => LIMITS.power,
        };
        let kept = value.min(limit);
        self.values[field.index()] = kept;
        self.protect();
        kept
    }

    /// Switches the output and clears a trip.
    pub fn switch(&mut self, on: bool) {
        self.output_on = on;
        self.trip = None;
        self.protect();
    }

    /// Stores voltage and current, each at most its limit, into the preset `slot` (from 0) and
    /// returns what it kept; `None` for a slot the supply does not have.
    pub fn store(&mut self, slot: usize, voltage: f64, current: f64) -> Option<(f64, f64)> {
        let preset = self.presets.get_mut(slot)?;
        *preset = (voltage.min(LIMITS.voltage), current.min(LIMITS.current));
        Some(*preset)
    }

    /// Sets the voltage and current setpoints from the preset `slot` (from 0) and returns them;
    /// the protection values stay, and so does the output unless the new setpoints trip a
    /// protection. `None` for a slot the supply does not have.
    pub fn recall(&mut self, slot: usize) -> Option<(f64, f64)> {
        let (voltage, current) = *self.presets.get(slot)?;
        self.values[SupplyField::Voltage.index()] = voltage;
        self.values[SupplyField::Current.index()] = current;
        self.protect();
        Some((voltage, current))
    }

    /// A reading above OVP, OCP or OPP switches the output off and keeps the trip's label.
    fn protect(&mut self) {
        let reading = self.reading();
        let [.., ovp, ocp, opp] = self.values;
        let trip = if reading.voltage > ovp {
            "OVP"
        } else if reading.current > ocp {
            "OCP"
        } else if reading.power > opp {
            "OPP"
        } else {
            return;
        };
        self.output_on = false;
        self.trip = Some(trip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Voltage, current and power of `reading` are `expected`, each within a billionth.
    fn reads(reading: &Reading, expected: (f64, f64, f64)) -> bool {
        let (voltage, current, power) = expected;
        let differences = [
            reading.voltage - voltage,
            reading.current - current,
            reading.power - power,
        ];
        differences.iter().all(|difference| difference.abs() < 1e-9)
    }

    /// The model at `volts` and `amps` with the output on and the protections at the limits.
    fn on_at(volts: f64, amps: f64) -> SimSupply {
        let mut model = SimSupply::default();
        model.set(SupplyField::Voltage, volts);
        model.set(SupplyField::Current, amps);
        model.switch(true);
        model
    }

    #[test]
    fn cv_and_cc_follow_the_load() {
        // 12 V into 10 ohm draws 1.2 A, below the 1.5 A setpoint: constant voltage.
        let mut model = on_at(12.0, 1.5);
        let reading = model.reading();
        assert_eq!(reading.regulation, Regulation::Cv);
        assert!(reads(&reading, (12.0, 1.2, 14.4)), "{reading:?}");
        // With the setpoint at exactly what the load draws, still constant voltage.
        model.set(SupplyField::Current, 1.2);
        assert_eq!(model.reading().regulation, Regulation::Cv);
        // Below it the setpoint flows, and the voltage is what it drives through the load.
        model.set(SupplyField::Current, 0.5);
        let reading = model.reading();
        assert_eq!(reading.regulation, Regulation::Cc);
        assert!(reads(&reading, (5.0, 0.5, 2.5)), "{reading:?}");
        // The output follows a new voltage setpoint at once: 3 V draws 0.3 A, constant voltage.
        model.set(SupplyField::Voltage, 3.0);
        let reading = model.reading();
        assert_eq!(reading.regulation, Regulation::Cv);
        assert!(reads(&reading, (3.0, 0.3, 0.9)), "{reading:?}");
        // With the output off nothing is measured.
        model.switch(false);
        let reading = model.reading();
        assert!(reads(&reading, (0.0, 0.0, 0.0)), "{reading:?}");
        assert_eq!(model.trip, None);
    }

    #[test]
    fn a_reading_above_a_protection_trips_and_switches_off() {
        // On at 12 V and 1.2 A, 14.4 W: each protection set just below the reading trips.
        for (field, value, label) in [
            (SupplyField::Ovp, 11.9, "OVP"),
            (SupplyField::Ocp, 1.1, "OCP"),
            (SupplyField::Opp, 14.0, "OPP"),
        ] {
            let mut model = on_at(12.0, 1.5);
            model.set(field, value);
            assert_eq!((model.output_on, model.trip), (false, Some(label)));
            assert!(reads(&model.reading(), (0.0, 0.0, 0.0)), "{label}");
            assert_eq!(model.values[field.index()], value, "{label}");
        }
        // A setpoint that takes the reading above a protection trips it too.
        let mut model = on_at(12.0, 1.5);
        model.set(SupplyField::Ovp, 13.0);
        model.set(SupplyField::Voltage, 13.5);
        assert_eq!((model.output_on, model.trip), (false, Some("OVP")));
        // A reading at a protection is not above it.
        let mut model = on_at(12.0, 1.5);
        model.set(SupplyField::Ovp, 12.0);
        model.set(SupplyField::Ocp, 1.2);
        assert_eq!((model.output_on, model.trip), (true, None));
        // With the output off nothing is measured, so nothing trips.
        let mut model = SimSupply::default();
        model.set(SupplyField::Ocp, 0.0);
        assert_eq!((model.output_on, model.trip), (false, None));
    }

    #[test]
    fn switching_on_clears_the_trip() {
        let mut model = on_at(12.0, 1.5);
        model.set(SupplyField::Ocp, 1.0);
        assert_eq!(model.trip, Some("OCP"));
        // While the load still draws more than the OCP, switching on trips again at once.
        model.switch(true);
        assert_eq!((model.output_on, model.trip), (false, Some("OCP")));
        // A setting leaves the trip; switching on after it clears it.
        model.set(SupplyField::Ocp, 2.0);
        assert_eq!(model.trip, Some("OCP"));
        model.switch(true);
        assert_eq!((model.output_on, model.trip), (true, None));
        // Switching off clears a trip too.
        model.set(SupplyField::Opp, 1.0);
        assert_eq!((model.output_on, model.trip), (false, Some("OPP")));
        model.switch(false);
        assert_eq!((model.output_on, model.trip), (false, None));
    }
}
