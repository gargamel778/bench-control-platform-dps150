//! Test only: the HM310T as the device list runs it, from its profile
//! (`profiles/hanmatek-hm310t.toml`) through the profile engine, against what its hand-written
//! driver did before the profile replaced it, pinned here in constants and literal values: what
//! it is, every write byte for byte, the reads with the differences the profile accepts, the
//! pinned sequence through the supply worker, what the page gets, every value the page can send,
//! and the demo. The differences in what it does: OPP, which the profile has none of (at the bench
//! on 2026-11-18 an OPP of 2.00 W, written as the driver wrote it, did not trip the supply at a load
//! of 2.55 W, so the page no longer offers it and nothing reads or writes `0x0022` and `0x0023`);
//! the connect, which reads the model and refuses another than 3010, the one the HM310T showed at
//! the bench that day; and a recall, which reads the current setpoint and writes the current first
//! when the preset lowers it.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use crate::core::settings::AppSettings;
    use crate::devices::{Source, Status, SupplyEntry, find};
    use crate::kinds::supply::demo::history;
    use crate::kinds::supply::profile::Profile;
    use crate::kinds::supply::profile::engine::ProfileSupply;
    use crate::kinds::supply::worker::{
        Connector, SupplyCommand, SupplyEvent, SupplyHandle, until_data,
    };
    use crate::kinds::supply::{
        ConnectionValues, Depth, FieldFormat, InfoRow, Limits, Param, ParamKind, SupplyData,
        SupplyDriver, SupplyError, SupplyField, SupplyInfo, Write, Written,
    };
    use crate::protocol::modbus::{
        FakeModbusDevice, build_read_request, build_write_single_request,
    };

    /// The HM310T's id in the device list.
    const ID: &str = "hanmatek-hm310t";
    const SLAVE: u8 = 1;
    const TIMEOUT: Duration = Duration::from_millis(250);

    /// The demo of the hand-written driver as the contents of the HM310T's registers, as its
    /// register map had them.
    const DEMO_REGISTERS: &[(u16, u16)] = &[
        (0x0001, 1),    // output on
        (0x0002, 0),    // protection status OK
        (0x0003, 3010), // model
        (0x0010, 1200), // voltage display 12.00 V
        (0x0011, 482),  // current display 0.482 A
        (0x0012, 0),    // power display, high word
        (0x0013, 5784), // power display, low word: 5.784 W
        (0x0020, 1300), // OVP 13.00 V
        (0x0021, 250),  // OCP 2.50 A
        (0x0022, 0),    // OPP, high word
        (0x0023, 6000), // OPP, low word: 60.00 W
        (0x0030, 1200), // voltage setpoint 12.00 V
        (0x0031, 2000), // current setpoint 2.000 A
        (0x1000, 330),  // M1 3.30 V
        (0x1001, 1000), // M1 1.000 A
        (0x1010, 500),  // M2 5.00 V
        (0x1011, 2000), // M2 2.000 A
        (0x1020, 900),  // M3 9.00 V
        (0x1021, 1000), // M3 1.000 A
        (0x1030, 1200), // M4 12.00 V
        (0x1031, 2000), // M4 2.000 A
        (0x1040, 1500), // M5 15.00 V
        (0x1041, 1500), // M5 1.500 A
        (0x1050, 2400), // M6 24.00 V
        (0x1051, 1000), // M6 1.000 A
        (0x8804, 1),    // buzzer on
        (0x9999, 1),    // communication address
    ];

    /// The requests the hand-written driver sent for the sequence of `pinned_sequence`, with the
    /// probe of its connect first (pasted from its first run, checked against its register map).
    const HM310T_REQUESTS: &[&[u8]] = &[
        // Connect: the probe of `HanmatekHm310t::connect`
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        // The full read: model, buzzer, M1 to M6, then the snapshot
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // One poll: the snapshot
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SetVoltage(12.1), then the snapshot
        &[0x01, 0x06, 0x00, 0x30, 0x04, 0xBA, 0x0A, 0xB6], // write voltage setpoint = 1210
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SetOpp(61.0): high word, low word, then the snapshot
        &[0x01, 0x06, 0x00, 0x22, 0x00, 0x00, 0x29, 0xC0], // write OPP high word = 0
        &[0x01, 0x06, 0x00, 0x23, 0x17, 0xD4, 0x77, 0xAF], // write OPP low word = 6100
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SavePreset(M4, 12.0 V / 2.0 A), then the full read
        &[0x01, 0x06, 0x10, 0x30, 0x04, 0xB0, 0x8E, 0x71], // write M4 voltage = 1200
        &[0x01, 0x06, 0x10, 0x31, 0x07, 0xD0, 0xDF, 0x69], // write M4 current = 2000
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // RecallPreset(M3): read M3, set V and I, then the full read
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x06, 0x00, 0x30, 0x03, 0x84, 0x89, 0x56], // write voltage setpoint = 900
        &[0x01, 0x06, 0x00, 0x31, 0x03, 0xE8, 0xD8, 0xBB], // write current setpoint = 1000
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
        // SetBuzzer(false), then the full read
        &[0x01, 0x06, 0x88, 0x04, 0x00, 0x00, 0xE3, 0xAB], // write buzzer = 0
        &[0x01, 0x03, 0x00, 0x03, 0x00, 0x01, 0x74, 0x0A], // read model
        &[0x01, 0x03, 0x88, 0x04, 0x00, 0x01, 0xEE, 0x6B], // read buzzer
        &[0x01, 0x03, 0x10, 0x00, 0x00, 0x02, 0xC0, 0xCB], // read M1, 2 words
        &[0x01, 0x03, 0x10, 0x10, 0x00, 0x02, 0xC1, 0x0E], // read M2, 2 words
        &[0x01, 0x03, 0x10, 0x20, 0x00, 0x02, 0xC1, 0x01], // read M3, 2 words
        &[0x01, 0x03, 0x10, 0x30, 0x00, 0x02, 0xC0, 0xC4], // read M4, 2 words
        &[0x01, 0x03, 0x10, 0x40, 0x00, 0x02, 0xC1, 0x1F], // read M5, 2 words
        &[0x01, 0x03, 0x10, 0x50, 0x00, 0x02, 0xC0, 0xDA], // read M6, 2 words
        &[0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA], // read output
        &[0x01, 0x03, 0x00, 0x30, 0x00, 0x01, 0x84, 0x05], // read voltage setpoint
        &[0x01, 0x03, 0x00, 0x31, 0x00, 0x01, 0xD5, 0xC5], // read current setpoint
        &[0x01, 0x03, 0x00, 0x10, 0x00, 0x01, 0x85, 0xCF], // read voltage display
        &[0x01, 0x03, 0x00, 0x11, 0x00, 0x01, 0xD4, 0x0F], // read current display
        &[0x01, 0x03, 0x00, 0x12, 0x00, 0x02, 0x64, 0x0E], // read power display, 2 words
        &[0x01, 0x03, 0x00, 0x02, 0x00, 0x01, 0x25, 0xCA], // read protection status
        &[0x01, 0x03, 0x99, 0x99, 0x00, 0x01, 0x7A, 0xB9], // read comm address
        &[0x01, 0x03, 0x00, 0x20, 0x00, 0x01, 0x85, 0xC0], // read OVP
        &[0x01, 0x03, 0x00, 0x21, 0x00, 0x01, 0xD4, 0x00], // read OCP
        &[0x01, 0x03, 0x00, 0x22, 0x00, 0x02, 0x64, 0x01], // read OPP, 2 words
    ];

    /// The driver's requests for the five writes the pinned sequence leaves out: the output on
    /// and off, the current 1.234 A, OVP 14.5 V and OCP 2.75 A (pasted from their first run).
    const HM310T_WRITES: &[&[u8]] = &[
        &[0x01, 0x06, 0x00, 0x01, 0x00, 0x01, 0x19, 0xCA], // write output = 1
        &[0x01, 0x06, 0x00, 0x01, 0x00, 0x00, 0xD8, 0x0A], // write output = 0
        &[0x01, 0x06, 0x00, 0x31, 0x04, 0xD2, 0x5A, 0x98], // write current setpoint = 1234
        &[0x01, 0x06, 0x00, 0x20, 0x05, 0xAA, 0x0B, 0x2F], // write OVP = 1450
        &[0x01, 0x06, 0x00, 0x21, 0x01, 0x13, 0x99, 0x9D], // write OCP = 275
    ];

    const fn format(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
        FieldFormat {
            resolution,
            step,
            decimals,
        }
    }

    const fn number(
        default: u64,
        min: u64,
        max: u64,
        speed: f64,
        suffix: &'static str,
    ) -> ParamKind {
        ParamKind::Number {
            default,
            min,
            max,
            speed,
            suffix,
        }
    }

    /// The `INFO` of the hand-written driver, value by value.
    const HM310T_INFO: SupplyInfo = SupplyInfo {
        limits: Limits {
            voltage: 30.0,
            current: 10.0,
            power: 300.0,
            ovp: None,
        },
        limits_reported: false,
        fields: [
            format(0.01, 0.1, 2),
            format(0.001, 0.01, 3),
            format(0.01, 0.1, 2),
            format(0.01, 0.01, 2),
            format(0.01, 1.0, 2),
        ],
        missing: &[],
        readout_decimals: [2, 3, 3],
        slots: 6,
        has_regulation: false,
        has_totals: false,
        has_buzzer: true,
        has_trips: true,
        protection_rows: &[],
        device_rows: &[
            InfoRow {
                label: "Model",
                cut: false,
            },
            InfoRow {
                label: "Comm address",
                cut: false,
            },
        ],
        settings: &[],
        connection: &[
            Param {
                key: "port",
                label: "Port",
                kind: ParamKind::Port,
                beside: false,
            },
            Param {
                key: "baud",
                label: "Baud",
                kind: number(9_600, 1_200, 115_200, 1.0, ""),
                beside: false,
            },
            Param {
                key: "slave",
                label: "Slave",
                kind: number(1, 1, 247, 1.0, ""),
                beside: true,
            },
            Param {
                key: "timeout_ms",
                label: "Timeout",
                kind: number(400, 100, 5_000, 10.0, " ms"),
                beside: false,
            },
        ],
        usb_ids: None,
        connection_hint: None,
        note: Some("HM310T: OPP and protection decoding are provisional"),
    };

    /// `HM310T_INFO` as the profile has it: no OPP, so its field has the format of a lacking one
    /// and the note no longer names it.
    fn info_without_opp() -> SupplyInfo {
        let mut fields = HM310T_INFO.fields;
        fields[SupplyField::Opp.index()] = format(1.0, 1.0, 0);
        SupplyInfo {
            fields,
            missing: &[SupplyField::Opp],
            note: Some("HM310T: the decoding of the protection bits is provisional"),
            ..HM310T_INFO
        }
    }

    /// `data` as the profile reports it: a field the supply lacks reads 0, so OPP does.
    fn without_opp(data: SupplyData) -> SupplyData {
        let mut values = data.values;
        values[SupplyField::Opp.index()] = 0.0;
        SupplyData { values, ..data }
    }

    /// The refusal of a write of OPP: the profile has none, and nothing is sent.
    fn no_opp() -> SupplyError {
        SupplyError("HM310T has no OPP".to_string())
    }

    /// A copy of `clamp_and_encode` of the hand-written driver, with its `validate_and_clamp`:
    /// the register value it wrote for `value`, `None` where it refused the value.
    fn todays_encode(value: f32, limit: f32, scale: f32) -> Option<u16> {
        if !value.is_finite() || value.is_sign_negative() {
            return None;
        }
        let clamped = value.min(limit);
        let encoded = (clamped * scale).round();
        if encoded < 0.0 || encoded > u16::MAX as f32 {
            return None;
        }
        Some(encoded as u16)
    }

    /// What the page got from a read of `DEMO_REGISTERS` through the hand-written driver: its demo
    /// snapshot, as the `f32` the driver read.
    fn todays_page() -> SupplyData {
        let f = f64::from;
        let presets = [
            (3.3_f32, 1.0_f32),
            (5.0, 2.0),
            (9.0, 1.0),
            (12.0, 2.0),
            (15.0, 1.5),
            (24.0, 1.0),
        ];
        SupplyData {
            output_on: true,
            voltage: f(12.0_f32),
            current: f(0.482_f32),
            power: f(5.784_f32),
            values: [12.0_f32, 2.0, 13.0, 2.5, 60.0].map(f64::from),
            presets: presets.map(|(volts, amps)| (f(volts), f(amps))).to_vec(),
            trips: Vec::new(),
            regulation: None,
            limits: Limits {
                voltage: 30.0,
                current: 10.0,
                power: 300.0,
                ovp: None,
            },
            totals: None,
            buzzer: Some(true),
            protection_values: Vec::new(),
            device_values: vec!["3010".to_string(), "1".to_string()],
            settings: Vec::new(),
        }
    }

    type Log = Arc<Mutex<Vec<Vec<u8>>>>;

    /// The HM310T's entry in the device list.
    fn supply() -> &'static SupplyEntry {
        let supply = find(ID).and_then(|entry| entry.kind.supply());
        supply.unwrap_or_else(|| panic!("{ID} is no supply of the list"))
    }

    /// The profile the device list runs the HM310T from.
    fn profile() -> &'static Profile {
        match supply().source {
            Source::Profile(profile) => profile,
            source => panic!("{ID} runs from no profile: {source:?}"),
        }
    }

    /// What `log` holds since the last call, which empties it.
    fn taken(log: &Log) -> Vec<Vec<u8>> {
        std::mem::take(&mut *log.lock().unwrap())
    }

    /// The profile's supply over `device`, connected (which reads the model once: its info row
    /// has `expect`), and the log of its requests.
    fn by_profile(device: FakeModbusDevice) -> (Box<dyn SupplyDriver>, Log) {
        let log = Arc::clone(&device.log);
        let supply = ProfileSupply::connect(profile(), device, SLAVE, TIMEOUT).unwrap();
        (Box::new(supply), log)
    }

    /// `DEMO_REGISTERS` with `changes`.
    fn registers(changes: &[(u16, u16)]) -> Vec<(u16, u16)> {
        let mut registers: BTreeMap<u16, u16> = DEMO_REGISTERS.iter().copied().collect();
        registers.extend(changes.iter().copied());
        registers.into_iter().collect()
    }

    /// The sequence of `HM310T_REQUESTS` after the probe: the full read after connect, one poll,
    /// two values with a fast read back, then store, recall and buzzer with a full one. The
    /// second value, OPP, is refused now and sends nothing; the fast read after it stays.
    fn pinned_sequence(supply: &mut dyn SupplyDriver) {
        supply.read(Depth::Full).unwrap();
        supply.read(Depth::Fast).unwrap();
        supply
            .write(Write::Set(SupplyField::Voltage, 12.1))
            .unwrap();
        supply.read(Depth::Fast).unwrap();
        let opp = supply.write(Write::Set(SupplyField::Opp, 61.0));
        assert_eq!(opp, Err(no_opp()));
        supply.read(Depth::Fast).unwrap();
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        supply.write(store).unwrap();
        supply.read(Depth::Full).unwrap();
        supply.write(Write::Recall(2)).unwrap();
        supply.read(Depth::Full).unwrap();
        supply.write(Write::Buzzer(false)).unwrap();
        supply.read(Depth::Full).unwrap();
    }

    /// The requests of the profile's supply over `DEMO_REGISTERS` for the pinned sequence.
    fn profile_requests() -> Vec<Vec<u8>> {
        let (mut supply, log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        pinned_sequence(supply.as_mut());
        taken(&log)
    }

    /// The single-register writes (function code `0x06`) of `requests`, in order.
    fn writes<R: AsRef<[u8]>>(requests: &[R]) -> Vec<Vec<u8>> {
        let requests = requests.iter().map(AsRef::as_ref);
        let writes = requests.filter(|request| request[1] == 0x06);
        writes.map(<[u8]>::to_vec).collect()
    }

    /// The requests of single-register writes of each `(register, value)`, in order.
    fn write_requests(writes: &[(u16, u16)]) -> Vec<Vec<u8>> {
        let requests = writes
            .iter()
            .map(|&(register, value)| build_write_single_request(SLAVE, register, value));
        requests.collect()
    }

    /// `requests`, the driver's requests of the pinned sequence, as the profile sends them: with
    /// the read of the model in place of the first, the probe of the driver's connect (a read of
    /// the output); without the read of the comm address in each fast part; with that read right
    /// after each read of the model, the first info row of a full read; without every request
    /// that reaches OPP, its read in each fast part and the two words of its write, since the
    /// profile has no OPP; and in the recall of M3, whose 1.000 A is below the present 2.000 A,
    /// a read of the current setpoint, then the current written before the voltage.
    fn accepted(requests: &[&[u8]]) -> Vec<Vec<u8>> {
        let probe = build_read_request(SLAVE, 0x0001, 1);
        let model = build_read_request(SLAVE, 0x0003, 1);
        let comm_address = build_read_request(SLAVE, 0x9999, 1);
        let recall = write_requests(&[(0x0030, 900), (0x0031, 1_000)]);
        let (&first, rest) = requests.split_first().expect("no requests");
        assert_eq!(first, probe, "the first request is the probe");
        let mut accepted = vec![model.clone()];
        let mut rest = rest.iter().peekable();
        while let Some(&request) = rest.next() {
            if request == comm_address || reaches_the_opp_registers(request) {
                continue;
            }
            if request == recall[0] && rest.peek().is_some_and(|next| **next == recall[1]) {
                rest.next();
                accepted.push(build_read_request(SLAVE, 0x0031, 1));
                accepted.extend([recall[1].clone(), recall[0].clone()]);
                continue;
            }
            accepted.push(request.to_vec());
            if request == model {
                accepted.push(comm_address.clone());
            }
        }
        accepted
    }

    #[test]
    fn the_profile_describes_what_the_driver_was() {
        let entry = find(ID).unwrap();
        let texts = (entry.id, entry.name, entry.maker, entry.transport);
        assert_eq!(texts, (ID, "HM310T", "Hanmatek", "USB serial, Modbus RTU"));
        assert_eq!(entry.status, Status::Verified);
        assert_eq!(*profile().info(), info_without_opp());
        assert!(std::ptr::eq(supply().info, profile().info()));
        // What builds before the device list knew it by.
        let legacy = entry.legacy.expect("the HM310T's legacy");
        assert_eq!((legacy.tabs, legacy.alias), (&["Hanmatek"][..], "hanmatek"));
        assert_eq!(
            legacy.keys,
            [
                ("port", "hanmatek_port"),
                ("baud", "hanmatek_baud"),
                ("slave", "hanmatek_slave"),
                ("timeout_ms", "hanmatek_timeout_ms"),
            ]
        );
        // The defaults are those of today's settings.
        let settings = AppSettings::default();
        let defaults = profile().info().defaults();
        assert_eq!(defaults.port, settings.hanmatek_port);
        let numbers = [
            ("baud", u64::from(settings.hanmatek_baud)),
            ("slave", u64::from(settings.hanmatek_slave)),
            ("timeout_ms", settings.hanmatek_timeout_ms),
        ];
        for (key, value) in numbers {
            assert_eq!(defaults.number(key), Some(value), "{key}");
        }
    }

    /// Whether `request`, a read (`0x03`) or a single-register write (`0x06`), reaches `0x0022`
    /// or `0x0023`, the registers pyHM310T names as OPP.
    fn reaches_the_opp_registers(request: &[u8]) -> bool {
        let start = u16::from_be_bytes([request[2], request[3]]);
        let count = match request[1] {
            0x03 => u16::from_be_bytes([request[4], request[5]]),
            _ => 1,
        };
        let registers = u32::from(start)..u32::from(start) + u32::from(count);
        registers.contains(&0x0022) || registers.contains(&0x0023)
    }

    /// OPP was set to 2.00 W from the app at a load of 2.55 W, and the output stayed on: the
    /// HM310T offers no OPP, and nothing the page can send reads or writes `0x0022` or `0x0023`.
    #[test]
    fn the_hm310t_has_no_opp_and_nothing_reaches_its_registers() {
        let info = profile().info();
        assert!(!info.has(SupplyField::Opp));
        assert_eq!(info.missing, [SupplyField::Opp]);
        for field in [
            SupplyField::Voltage,
            SupplyField::Current,
            SupplyField::Ovp,
            SupplyField::Ocp,
        ] {
            assert!(info.has(field), "{field:?}");
        }
        let check = |request: &[u8]| {
            assert!(
                matches!(request[1], 0x03 | 0x06),
                "function {:02X}",
                request[1]
            );
            assert!(!reaches_the_opp_registers(request), "{request:02X?}");
        };
        // The check itself catches the driver's requests for OPP.
        let driver_opp = HM310T_REQUESTS
            .iter()
            .filter(|request| reaches_the_opp_registers(request))
            .count();
        // Seven reads and the two words of one write.
        assert_eq!(driver_opp, 7 + 2);

        let (mut supply, log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        supply.read(Depth::Full).unwrap();
        supply.read(Depth::Fast).unwrap();
        let mut writes = vec![Write::Output(true), Write::Output(false)];
        for field in SupplyField::ALL {
            writes.extend([0.0, 1.0, 2.0, 61.0, 300.0].map(|value| Write::Set(field, value)));
        }
        for slot in 0..6 {
            let store = Write::Store {
                slot,
                voltage: 5.0,
                current: 1.0,
            };
            writes.extend([store, Write::Recall(slot)]);
        }
        writes.extend([Write::Buzzer(false), Write::Buzzer(true)]);
        let mut requests = taken(&log);
        for write in writes {
            let answer = supply.write(write);
            if let Write::Set(SupplyField::Opp, _) = write {
                assert_eq!(answer, Err(no_opp()), "{write:?}");
                assert_eq!(taken(&log), Vec::<Vec<u8>>::new(), "{write:?}");
                continue;
            }
            answer.unwrap_or_else(|error| panic!("{write:?}: {error}"));
            supply.read(Depth::Full).unwrap();
            supply.read(Depth::Fast).unwrap();
            requests.extend(taken(&log));
        }
        assert!(requests.len() > 100, "{}", requests.len());
        for request in &requests {
            check(request);
        }
    }

    /// The HM310T at the bench on 2026-11-18 showed model 3010: connect reads the model once and
    /// refuses another, before any other request.
    #[test]
    fn connect_refuses_another_model_than_3010() {
        let (_, log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        assert_eq!(taken(&log), [build_read_request(SLAVE, 0x0003, 1)]);

        let device = FakeModbusDevice::new(SLAVE, &registers(&[(0x0003, 3011)]));
        let log = Arc::clone(&device.log);
        let refused = ProfileSupply::connect(profile(), device, SLAVE, TIMEOUT).err();
        let text = "HM310T: Model is 3011, the profile expects 3010";
        assert_eq!(refused, Some(SupplyError(text.to_string())));
        assert_eq!(taken(&log), [build_read_request(SLAVE, 0x0003, 1)]);
    }

    #[test]
    fn every_write_is_the_drivers_byte_for_byte() {
        let today = writes(HM310T_REQUESTS);
        assert_eq!(today.len(), 8);
        // But the two words of the OPP, which the profile refuses.
        let (opp, kept): (Vec<_>, Vec<_>) = today
            .into_iter()
            .partition(|request| reaches_the_opp_registers(request));
        assert_eq!(opp, write_requests(&[(0x0022, 0), (0x0023, 6_100)]));
        // The recall of M3 lowers the current from 2.000 A to 1.000 A: the profile writes it
        // before the voltage, the driver wrote it after.
        let recall = write_requests(&[(0x0030, 900), (0x0031, 1_000)]);
        let at = kept
            .iter()
            .position(|request| *request == recall[0])
            .unwrap();
        assert_eq!(kept[at + 1], recall[1]);
        let mut kept = kept;
        kept.swap(at, at + 1);
        assert_eq!(writes(&profile_requests()), kept);

        // The five writes the sequence leaves out.
        let (mut supply, log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        // The read of the model at connect.
        taken(&log);
        for write in [
            Write::Output(true),
            Write::Output(false),
            Write::Set(SupplyField::Current, 1.234),
            Write::Set(SupplyField::Ovp, 14.5),
            Write::Set(SupplyField::Ocp, 2.75),
        ] {
            supply.write(write).unwrap();
        }
        assert_eq!(taken(&log), HM310T_WRITES);
    }

    #[test]
    fn the_reads_differ_only_as_accepted() {
        let probe = build_read_request(SLAVE, 0x0001, 1);
        assert_eq!(probe, [0x01, 0x03, 0x00, 0x01, 0x00, 0x01, 0xD5, 0xCA]);
        // The driver's requests: the probe, then 7 fast parts (the 3 fast reads and the end of
        // the 4 full reads), each with one read of the comm address, and one read of the model
        // in each full read.
        let comm_address = build_read_request(SLAVE, 0x9999, 1);
        let model = build_read_request(SLAVE, 0x0003, 1);
        let count = |request: &[u8]| HM310T_REQUESTS.iter().filter(|&&r| r == request).count();
        assert_eq!(HM310T_REQUESTS.len(), 119);
        assert_eq!((count(&comm_address), count(&model)), (7, 4));
        // And in each fast part one read of the OPP's two words, which the profile lacks; its two
        // writes are in `every_write_is_the_drivers_byte_for_byte`.
        let opp = build_read_request(SLAVE, 0x0022, 2);
        assert_eq!(count(&opp), 7);

        let accepted = accepted(HM310T_REQUESTS);
        // The probe becomes the read of the model; the recall reads the current setpoint.
        assert_eq!(accepted.len(), 119 - 7 + 4 - 7 - 2 + 1);
        assert_eq!(profile_requests(), accepted);
    }

    /// The pinned sequence through the one supply worker, as the app runs the HM310T: Connect,
    /// one poll, then each write right after the last event of the command before it. A command
    /// restarts the 500 ms wait, so no other poll falls between them. The refused OPP reads
    /// nothing back: the poll 500 ms after it reads what the driver's read-back read.
    #[test]
    fn the_hm310t_sends_the_pinned_requests_through_the_worker() {
        let fake = FakeModbusDevice::new(SLAVE, DEMO_REGISTERS);
        let log = Arc::clone(&fake.log);
        let fake = Mutex::new(Some(fake));
        let connector: Connector = Box::new(move |_: &ConnectionValues| {
            let fake = fake.lock().unwrap().take().expect("one connect");
            let supply = ProfileSupply::connect(profile(), fake, SLAVE, TIMEOUT)?;
            Ok(Box::new(supply) as Box<dyn SupplyDriver>)
        });
        let info = profile().info();
        let handle = SupplyHandle::spawn("HM310T", info, connector, Arc::new(|| {}));

        handle.send(SupplyCommand::Connect(info.defaults()));
        let connected = until_data(&handle);
        assert_eq!(connected.len(), 3, "{connected:?}");
        // The poll.
        assert_eq!(until_data(&handle).len(), 1);
        let store = Write::Store {
            slot: 3,
            voltage: 12.0,
            current: 2.0,
        };
        let mut notices = Vec::new();
        for write in [
            Write::Set(SupplyField::Voltage, 12.1),
            Write::Set(SupplyField::Opp, 61.0),
            store,
            Write::Recall(2),
            Write::Buzzer(false),
        ] {
            handle.send(SupplyCommand::Write(write));
            notices.extend(until_data(&handle));
        }
        drop(handle);

        let requests = log.lock().unwrap().clone();
        assert_eq!(requests.len(), 108);
        assert_eq!(requests, accepted(HM310T_REQUESTS));
        let notice = |text: &str| SupplyEvent::Notice(text.to_string());
        let notices: Vec<_> = notices
            .into_iter()
            .filter(|event| matches!(event, SupplyEvent::Notice(_)))
            .collect();
        assert_eq!(
            notices,
            [
                notice("Voltage setpoint applied: 12.10 V"),
                notice("HM310T has no OPP"),
                notice("Preset M4 saved: 12.00 V / 2.000 A"),
                notice("Preset M3 recalled: 9.00 V / 1.000 A"),
                notice("Buzzer disabled"),
            ]
        );
    }

    #[test]
    fn the_page_gets_what_it_got_before() {
        // Every reading, set value and preset at its limit: 30 V, 10 A, 300 W.
        let mut at_limits = vec![
            (0x0010, 3_000),  // voltage display 30.00 V
            (0x0011, 10_000), // current display 10.000 A
            (0x0012, 0x0004), // power display, high word
            (0x0013, 0x93E0), // power display, low word: 300000, 300.000 W
            (0x0020, 3_000),  // OVP 30.00 V
            (0x0021, 1_000),  // OCP 10.00 A
            (0x0022, 0),      // OPP, high word
            (0x0023, 30_000), // OPP, low word: 300.00 W
            (0x0030, 3_000),  // voltage setpoint 30.00 V
            (0x0031, 10_000), // current setpoint 10.000 A
        ];
        for slot in 0..6 {
            let base = 0x1000 + 0x10 * slot;
            at_limits.extend([(base, 3_000), (base + 1, 10_000)]);
        }
        let page = without_opp(todays_page());
        let labels = |labels: &[&str]| labels.iter().map(|label| label.to_string()).collect();
        // Each case: its registers, the one the fake refuses, if any, and what the page got.
        let cases = [
            ("the demo", registers(&[]), None, page.clone()),
            (
                "the output off",
                registers(&[(0x0001, 0)]),
                None,
                SupplyData {
                    output_on: false,
                    ..page.clone()
                },
            ),
            (
                "every trip",
                registers(&[(0x0002, 0b1_1111)]),
                None,
                SupplyData {
                    trips: labels(&["OVP", "OCP", "OPP", "OTP", "SCP"]),
                    ..page.clone()
                },
            ),
            (
                "bit 5",
                registers(&[(0x0002, 0b10_0000)]),
                None,
                SupplyData {
                    trips: labels(&["UNKNOWN"]),
                    ..page.clone()
                },
            ),
            (
                "at the limits",
                registers(&at_limits),
                None,
                SupplyData {
                    voltage: 30.0,
                    current: 10.0,
                    power: 300.0,
                    values: [30.0, 10.0, 30.0, 10.0, 0.0],
                    presets: vec![(30.0, 10.0); 6],
                    ..page.clone()
                },
            ),
            (
                "the buzzer refused",
                registers(&[]),
                Some(0x8804),
                SupplyData {
                    buzzer: None,
                    ..page.clone()
                },
            ),
        ];
        let info = profile().info();
        for (case, registers, refused, expected) in cases {
            let device = FakeModbusDevice::new(SLAVE, &registers).refusing(refused.as_slice());
            let (mut supply, _) = by_profile(device);

            let full = supply.read(Depth::Full).unwrap();
            assert_eq!(full, expected, "{case}: full");
            let fast = supply.read(Depth::Fast).unwrap();
            assert_eq!(fast, expected, "{case}: fast");
            for field in SupplyField::ALL {
                let spec = info.field_spec(field, full.limits);
                let today = match field {
                    SupplyField::Opp => info_without_opp().field_spec(field, full.limits),
                    _ => HM310T_INFO.field_spec(field, full.limits),
                };
                assert_eq!(spec, today, "{case}: {field:?}");
            }
        }
    }

    #[test]
    fn the_comm_address_above_255_is_shown_now() {
        // The driver refused this read: "unsupported communication address value 300".
        let registers = registers(&[(0x9999, 300)]);
        let (mut supply, _) = by_profile(FakeModbusDevice::new(SLAVE, &registers));
        let data = supply.read(Depth::Full).unwrap();
        assert_eq!(data.device_values, ["3010", "300"]);
    }

    /// Every value from 0 to `limit` in steps of 1 / `scale` and in steps of `resolution`, then
    /// the limit plus half a resolution, 1.5 times the limit, -0, -0.01 and NaN.
    fn sweep(limit: f64, scale: u32, resolution: f64) -> Vec<f64> {
        let scale = f64::from(scale);
        let counts = (limit * scale).round() as u32;
        let mut values: Vec<f64> = (0..=counts).map(|k| f64::from(k) / scale).collect();
        let steps = (limit / resolution).round() as u32;
        values.extend((0..=steps).map(|k| f64::from(k) * resolution));
        values.extend([limit + resolution / 2.0, limit * 1.5, -0.0, -0.01, f64::NAN]);
        values
    }

    /// The refusal of `value` for the field `key`, as the driver worded it.
    fn refusal(key: &str, value: f64) -> SupplyError {
        let value = value as f32;
        SupplyError(format!(
            "invalid {key} value {value}: expected a finite, non-negative number"
        ))
    }

    #[test]
    fn every_value_the_page_can_send_encodes_as_before() {
        let (mut supply, log) = by_profile(FakeModbusDevice::new(SLAVE, DEMO_REGISTERS));
        // The read of the model at connect.
        taken(&log);

        // Each field: its register, the driver's limit and scale, the resolution the page steps
        // in, and the number of values swept.
        let fields = [
            (SupplyField::Voltage, 0x0030, 30.0_f32, 100, 0.01, 36_008),
            (SupplyField::Current, 0x0031, 10.0, 1_000, 0.001, 20_007),
            (SupplyField::Ovp, 0x0020, 30.0, 100, 0.01, 6_007),
            (SupplyField::Ocp, 0x0021, 10.0, 100, 0.01, 2_007),
        ];
        for (field, register, limit, scale, resolution, size) in fields {
            let mut values = sweep(f64::from(limit), scale, resolution);
            if field == SupplyField::Voltage {
                values.extend((0..=30_000).map(|k| f64::from(k) / 1_000.0));
            }
            assert_eq!(values.len(), size, "{field:?}");
            let mut refusals = 0;
            for value in values {
                let answer = supply.write(Write::Set(field, value));
                let sent = taken(&log);
                match todays_encode(value as f32, limit, scale as f32) {
                    Some(counts) => {
                        let writes = [(register, counts)];
                        assert_eq!(sent, write_requests(&writes), "{field:?} {value}");
                        // The value written, at most the limit.
                        let written = f64::from(value as f32).min(f64::from(limit));
                        let answer = answer.unwrap_or_else(|e| panic!("{field:?} {value}: {e}"));
                        assert_eq!(answer, Written::Value(written), "{field:?} {value}");
                    }
                    None => {
                        refusals += 1;
                        assert!(sent.is_empty(), "{field:?} {value}: {sent:02X?}");
                        let refused = refusal(field.key(), value);
                        assert_eq!(answer, Err(refused), "{field:?} {value}");
                    }
                }
            }
            // -0, -0.01 and NaN.
            assert_eq!(refusals, 3, "{field:?}");
        }

        // The driver's OPP, two words at 0x0022 in 0.01 W up to 300 W: each value it took is
        // refused now, and nothing is sent.
        let values = sweep(300.0, 100, 0.01);
        assert_eq!(values.len(), 60_007);
        for value in values {
            let answer = supply.write(Write::Set(SupplyField::Opp, value));
            assert_eq!(answer, Err(no_opp()), "OPP {value}");
            assert_eq!(taken(&log), Vec::<Vec<u8>>::new(), "OPP {value}");
        }

        // Each value of a preset: the driver's limit and scale, the resolution and the number of
        // values swept; each slot in turn, the slot's other value one within the limits.
        let presets = [
            (SupplyField::Voltage, 30.0_f32, 100, 0.01, 6_007),
            (SupplyField::Current, 10.0, 1_000, 0.001, 20_007),
        ];
        for (field, limit, scale, resolution, size) in presets {
            let values = sweep(f64::from(limit), scale, resolution);
            assert_eq!(values.len(), size, "preset {field:?}");
            let mut refusals = 0;
            for (index, value) in values.into_iter().enumerate() {
                let slot = u8::try_from(index % 6).unwrap();
                let (voltage, current, key) = match field {
                    SupplyField::Voltage => (value, 1.0, "preset_voltage"),
                    _ => (5.0, value, "preset_current"),
                };
                let store = Write::Store {
                    slot,
                    voltage,
                    current,
                };
                let answer = supply.write(store);
                let sent = taken(&log);
                let counts = (
                    todays_encode(voltage as f32, 30.0, 100.0),
                    todays_encode(current as f32, 10.0, 1_000.0),
                );
                match counts {
                    (Some(voltage), Some(current)) => {
                        let base = 0x1000 + 0x10 * u16::from(slot);
                        let writes = [(base, voltage), (base + 1, current)];
                        assert_eq!(sent, write_requests(&writes), "{store:?}");
                        assert_eq!(answer, Ok(Written::Done), "{store:?}");
                    }
                    _ => {
                        refusals += 1;
                        assert!(sent.is_empty(), "{store:?}: {sent:02X?}");
                        assert_eq!(answer, Err(refusal(key, value)), "{store:?}");
                    }
                }
            }
            assert_eq!(refusals, 3, "preset {field:?}");
        }
    }

    #[test]
    fn the_demo_is_todays() {
        let demo = supply().demo();
        assert_eq!(
            (demo.port, demo.wide_port),
            ("/dev/cu.usbserial-1420", "/dev/cu.usbserial-A50285BI")
        );
        let page = without_opp(todays_page());
        assert_eq!(demo.data, page);
        // Every reading, set value and preset at its limit; the trips as in the demo, none.
        let wide = SupplyData {
            voltage: 30.0,
            current: 10.0,
            power: 300.0,
            values: [30.0, 10.0, 30.0, 10.0, 0.0],
            presets: vec![(30.0, 10.0); 6],
            ..page
        };
        assert_eq!(demo.wide, wide);
        assert_eq!(demo.trip, ["OVP", "OCP", "OPP", "OTP", "SCP"]);
        assert_eq!(demo.mixed, None, "disconnected in the mixed demo");

        // The curve of the trend: 12 V; 0.3 A, then 0.482 A from 40 % of the 15 minutes on.
        let today = |share: f64, n: f64| {
            let load = if share < 0.4 { 0.300 } else { 0.482 };
            (
                12.0 + 0.002 * (n * 1.3).sin(),
                load + 0.003 * (n * 0.7).sin(),
            )
        };
        assert_eq!(demo.history.len(), 1_800);
        for n in [0.0_f64, 1.0, 718.0, 719.0, 720.0, 1799.0] {
            let sample = &demo.history[n as usize];
            let shown = (sample.voltage, sample.current);
            assert_eq!(shown, today(n / 1799.0, n), "{n}");
        }
        assert_eq!(demo.history, history(today));
    }
}
