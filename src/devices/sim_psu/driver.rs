//! The Sim PSU behind the supply contract: its `INFO`, `connect`, the contract on the model in
//! memory, and the one conversion of the model into `SupplyData`. A real supply's driver has the
//! same parts, with a port and its protocol where this one calls the model.

use crate::devices::sim_psu::model::{LIMITS, LOAD_OHMS, PRESET_COUNT, SimSupply};
use crate::kinds::supply::{
    ConnectionValues, Depth, FieldFormat, InfoRow, SupplyData, SupplyDriver, SupplyError,
    SupplyInfo, Write, Written,
};

const fn format(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
    FieldFormat {
        resolution,
        step,
        decimals,
    }
}

pub const INFO: SupplyInfo = SupplyInfo {
    limits: LIMITS,
    limits_reported: false,
    fields: [
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.1, 1.0, 1),
    ],
    missing: &[],
    readout_decimals: [2, 3, 2],
    slots: PRESET_COUNT,
    has_regulation: true,
    has_totals: false,
    has_buzzer: false,
    has_trips: true,
    protection_rows: &[],
    device_rows: &[InfoRow {
        label: "Load",
        cut: false,
    }],
    settings: &[],
    // No port and no number: Connect needs nothing.
    connection: &[],
    usb_ids: None,
    connection_hint: None,
    note: None,
};

/// A new supply in memory; there is nothing to open.
pub fn connect(_values: &ConnectionValues) -> Result<Box<dyn SupplyDriver>, SupplyError> {
    Ok(Box::new(SimSupply::default()))
}

/// The model answers at once and holds everything: both depths read all of it.
impl SupplyDriver for SimSupply {
    fn read(&mut self, _depth: Depth) -> Result<SupplyData, SupplyError> {
        Ok(supply_data(self))
    }

    fn write(&mut self, write: Write) -> Result<Written, SupplyError> {
        Ok(match write {
            Write::Output(on) => {
                self.switch(on);
                Written::Done
            }
            Write::Set(field, value) => {
                let value = accepted(field.label(), value)?;
                Written::Value(self.set(field, value))
            }
            Write::Store {
                slot,
                voltage,
                current,
            } => {
                let voltage = accepted("preset voltage", voltage)?;
                let current = accepted("preset current", current)?;
                let index = usize::from(slot);
                self.store(index, voltage, current)
                    .ok_or_else(|| no_slot(slot))?;
                Written::Done
            }
            Write::Recall(slot) => {
                let (voltage, current) = self
                    .recall(usize::from(slot))
                    .ok_or_else(|| no_slot(slot))?;
                Written::Preset { voltage, current }
            }
            Write::Buzzer(_) => {
                return Err(SupplyError("The Sim PSU has no buzzer".to_string()));
            }
            Write::Setting { .. } => {
                return Err(SupplyError("The Sim PSU has no settings".to_string()));
            }
        })
    }
}

/// `value` if a supply takes it: finite and not negative (`-0.0` included).
fn accepted(what: &str, value: f64) -> Result<f64, SupplyError> {
    if value.is_finite() && !value.is_sign_negative() {
        Ok(value)
    } else {
        Err(SupplyError(format!(
            "invalid {what} value {value}: expected a finite, non-negative number"
        )))
    }
}

fn no_slot(slot: u8) -> SupplyError {
    let number = u32::from(slot) + 1;
    SupplyError(format!("The Sim PSU has no preset M{number}"))
}

/// The model in the shape of the supply kind.
pub(crate) fn supply_data(model: &SimSupply) -> SupplyData {
    let reading = model.reading();
    SupplyData {
        output_on: model.output_on,
        voltage: reading.voltage,
        current: reading.current,
        power: reading.power,
        values: model.values,
        presets: model.presets.to_vec(),
        trips: model.trip.iter().map(|label| label.to_string()).collect(),
        regulation: Some(reading.regulation),
        limits: LIMITS,
        totals: None,
        buzzer: None,
        protection_values: Vec::new(),
        device_values: vec![format!("{LOAD_OHMS:.0} ohm")],
        settings: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{INFO, supply_data};
    use crate::devices::sim_psu::demo;
    use crate::devices::sim_psu::model::SimSupply;
    use crate::kinds::supply::{
        Depth, InfoRow, Limits, MAX_SLOTS, Regulation, SupplyDriver, SupplyField, Write, Written,
    };

    #[test]
    fn writes_are_clamped_and_reported() {
        let mut supply = SimSupply::default();
        for (field, asked, kept) in [
            (SupplyField::Voltage, 12.5, 12.5),
            (SupplyField::Voltage, 31.0, 30.0),
            (SupplyField::Current, 6.0, 5.0),
            (SupplyField::Ovp, 40.0, 30.0),
            (SupplyField::Ocp, 5.5, 5.0),
            (SupplyField::Opp, 200.0, 150.0),
            (SupplyField::Opp, 0.0, 0.0),
        ] {
            let what = format!("{field:?} {asked}");
            let written = supply.write(Write::Set(field, asked)).unwrap();
            assert_eq!(written, Written::Value(kept), "{what}");
            let data = supply.read(Depth::Fast).unwrap();
            assert_eq!(data.value(field), kept, "{what}");
        }

        // A value no supply takes is refused and changes nothing.
        let before = supply.read(Depth::Full).unwrap();
        for bad in [-0.1, -0.0, f64::NAN, f64::INFINITY] {
            let set = Write::Set(SupplyField::Voltage, bad);
            assert!(supply.write(set).is_err(), "{bad}");
            let store = Write::Store {
                slot: 0,
                voltage: 5.0,
                current: bad,
            };
            assert!(supply.write(store).is_err(), "{bad}");
            let store = Write::Store {
                slot: 0,
                voltage: bad,
                current: 1.0,
            };
            assert!(supply.write(store).is_err(), "{bad} V");
        }
        assert_eq!(supply.read(Depth::Full).unwrap(), before);

        // A preset is clamped as well; a slot the supply does not have is refused.
        let store = Write::Store {
            slot: 5,
            voltage: 35.0,
            current: 2.0,
        };
        assert_eq!(supply.write(store).unwrap(), Written::Done);
        assert_eq!(supply.read(Depth::Full).unwrap().presets[5], (30.0, 2.0));
        let store = Write::Store {
            slot: 6,
            voltage: 1.0,
            current: 1.0,
        };
        assert!(supply.write(store).is_err());
        assert!(supply.write(Write::Recall(6)).is_err());
        // No buzzer and no settings.
        let before = supply.read(Depth::Full).unwrap();
        assert!(supply.write(Write::Buzzer(true)).is_err());
        let setting = Write::Setting {
            index: 0,
            value: 1.0,
        };
        assert!(supply.write(setting).is_err());
        assert_eq!(supply.read(Depth::Full).unwrap(), before);
    }

    #[test]
    fn a_recall_sets_voltage_and_current_only() {
        let mut supply = SimSupply::default();
        for (field, value) in [
            (SupplyField::Voltage, 12.0),
            (SupplyField::Current, 1.5),
            (SupplyField::Ovp, 13.0),
            (SupplyField::Ocp, 2.0),
            (SupplyField::Opp, 20.0),
        ] {
            supply.write(Write::Set(field, value)).unwrap();
        }
        supply.write(Write::Output(true)).unwrap();
        let store = Write::Store {
            slot: 2,
            voltage: 9.0,
            current: 1.0,
        };
        supply.write(store).unwrap();
        let before = supply.read(Depth::Full).unwrap();

        let recalled = supply.write(Write::Recall(2)).unwrap();
        let preset = Written::Preset {
            voltage: 9.0,
            current: 1.0,
        };
        assert_eq!(recalled, preset);
        let after = supply.read(Depth::Full).unwrap();
        assert_eq!(after.values, [9.0, 1.0, 13.0, 2.0, 20.0]);
        assert!(after.output_on && after.trips.is_empty());
        assert_eq!(after.presets, before.presets);
        // The output follows: 9 V into 10 ohm.
        let reading = (after.voltage, after.current, after.regulation);
        assert_eq!(reading, (9.0, 0.9, Some(Regulation::Cv)));

        // With the output off, a recall leaves it off.
        supply.write(Write::Output(false)).unwrap();
        let recalled = supply.write(Write::Recall(0)).unwrap();
        let Written::Preset { voltage, current } = recalled else {
            panic!("{recalled:?}");
        };
        let off = supply.read(Depth::Full).unwrap();
        assert!(!off.output_on && off.trips.is_empty());
        assert_eq!(off.values, [voltage, current, 13.0, 2.0, 20.0]);
        assert_eq!(off.presets[0], (voltage, current));
    }

    #[test]
    fn the_data_fits_the_info() {
        let demo = demo::demo();
        for (what, data) in [
            ("connected", supply_data(&SimSupply::default())),
            ("demo", demo.data),
            ("wide", demo.wide),
        ] {
            assert_eq!(data.presets.len(), INFO.slots, "{what}");
            let protection = data.protection_values.len();
            assert_eq!(protection, INFO.protection_rows.len(), "{what}");
            let device = data.device_values.len();
            assert_eq!(device, INFO.device_rows.len(), "{what}");
            assert_eq!(data.regulation.is_some(), INFO.has_regulation, "{what}");
            assert_eq!(data.totals.is_some(), INFO.has_totals, "{what}");
            assert_eq!(data.buzzer.is_some(), INFO.has_buzzer, "{what}");
            assert_eq!(data.settings.len(), INFO.settings.len(), "{what}");
            assert_eq!(data.limits, INFO.limits, "{what}");
        }
        // The simulated supply: 30 V, 5 A, 150 W, six slots, CV and CC, no totals, no buzzer, no
        // port, the Device row Load; it runs the paths a contributor copies, without a port to
        // scan.
        let limits = Limits {
            voltage: 30.0,
            current: 5.0,
            power: 150.0,
            ovp: None,
        };
        assert_eq!(INFO.limits, limits);
        assert_eq!((INFO.slots, MAX_SLOTS), (6, 6));
        let flags = (INFO.has_regulation, INFO.has_totals, INFO.has_buzzer);
        assert_eq!(flags, (true, false, false));
        let load = InfoRow {
            label: "Load",
            cut: false,
        };
        assert_eq!(INFO.device_rows, [load]);
        assert!(INFO.protection_rows.is_empty());
        assert!(INFO.connection.is_empty() && !INFO.has_port());
        assert_eq!(INFO.usb_ids, None);
    }
}
