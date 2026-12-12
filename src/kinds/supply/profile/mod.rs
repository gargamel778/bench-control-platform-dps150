//! A supply profile: a file of the profile format (`format.rs`) that passed every check, the
//! `SupplyInfo` that follows from it and its mark, a checksum of its values. `profiles()` holds
//! the profiles of `profiles/`, which the build script found and checked.

mod demo;
pub mod engine;
pub mod format;

use std::sync::LazyLock;
use std::time::Duration;

use engine::ProfileSupply;
use format::{ProfileFile, Serial};

use super::demo::SupplyDemo;
use super::{
    ConnectionValues, FieldFormat, InfoRow, Limits, Param, ParamKind, SupplyDriver, SupplyError,
    SupplyField, SupplyInfo,
};
use crate::transport::serial::{SerialConfig, SerialTransport};

/// A checked profile and what follows from it, kept for the whole run.
#[derive(Debug)]
pub struct Profile {
    pub file: ProfileFile,
    info: SupplyInfo,
    mark: String,
}

// `FILES`, written by `build.rs`: the id and the text of each file of `profiles/`, each of which
// passed every check of `format.rs` at build time.
include!(concat!(env!("OUT_DIR"), "/profiles.rs"));

/// The profiles of `profiles/`, loaded at the first call, in the order of their ids.
pub fn profiles() -> &'static [&'static Profile] {
    static PROFILES: LazyLock<Vec<&'static Profile>> = LazyLock::new(|| {
        let mut profiles: Vec<&'static Profile> = FILES
            .iter()
            .map(|&(id, text)| {
                Profile::load(id, text).unwrap_or_else(|problems| {
                    // The build ran the same checks on the same text.
                    unreachable!("profiles/{id}.toml: {}", problems.join("; "))
                })
            })
            .collect();
        profiles.sort_by(|a, b| a.file.id.cmp(&b.file.id));
        profiles
    });
    &PROFILES
}

impl Profile {
    /// Reads the profile `id` (its file name without `.toml`) from `text`, checks it and derives
    /// its `SupplyInfo` and its mark; the profile stays for the rest of the run.
    pub fn load(id: &str, text: &str) -> Result<&'static Profile, Vec<String>> {
        let file = format::read(id, text)?;
        let mark = mark(text).map_err(|problem| vec![problem])?;
        let info = info(&file);
        Ok(Box::leak(Box::new(Profile { file, info, mark })))
    }

    pub fn info(&'static self) -> &'static SupplyInfo {
        &self.info
    }

    /// `profile ` and 16 hex digits: the checksum of the file's values. Comments, blank lines
    /// and the order of keys do not count; every value does.
    pub fn mark(&self) -> &str {
        &self.mark
    }

    /// Opens the serial port with `values` and connects the profile's supply on it
    /// (`ProfileSupply::connect`).
    pub fn open(
        &'static self,
        values: &ConnectionValues,
    ) -> Result<Box<dyn SupplyDriver>, SupplyError> {
        let baud = connection_number(values, "baud")?;
        let slave = connection_number(values, "slave")?;
        let timeout = Duration::from_millis(connection_number(values, "timeout_ms")?);
        let config = SerialConfig::new(values.port.clone(), baud, timeout);
        let transport = SerialTransport::open(config);
        let transport = transport.map_err(|error| SupplyError(error.to_string()))?;
        let supply = ProfileSupply::connect(self, transport, slave, timeout)?;
        Ok(Box::new(supply))
    }

    /// What the profile's supply shows in demo mode: its `[demo]` values through its registers.
    pub fn demo(&'static self) -> SupplyDemo {
        demo::demo(self)
    }
}

/// The number `key` of `values` as an `N`; an error if it is missing or does not fit.
fn connection_number<N: TryFrom<u64>>(
    values: &ConnectionValues,
    key: &str,
) -> Result<N, SupplyError> {
    let value = values
        .number(key)
        .ok_or_else(|| SupplyError(format!("no value for {key}")))?;
    N::try_from(value).map_err(|_| SupplyError(format!("{key} {value} is out of range")))
}

/// FNV-1a, 64 bits: std has no stable hash, this one is a few lines.
pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// FNV-1a 64 of the file parsed as a table and written out again: the table sorts its keys and
/// keeps neither comments nor blank lines.
fn mark(text: &str) -> Result<String, String> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| format!("mark: {}", error.message()))?;
    let values = toml::to_string(&table).map_err(|error| format!("mark: {error}"))?;
    Ok(format!("profile {:016x}", fnv1a64(values.as_bytes())))
}

/// The format of a field the profile lacks: never drawn or sent.
const LACKING: FieldFormat = FieldFormat {
    resolution: 1.0,
    step: 1.0,
    decimals: 0,
};

/// The decimals of a scale, a power of ten.
fn decimals(scale: u32) -> usize {
    scale.ilog10() as usize
}

/// `text` for the rest of the run.
fn keep(text: &str) -> &'static str {
    text.to_owned().leak()
}

/// What the supply page and the worker need of the profile.
fn info(file: &ProfileFile) -> SupplyInfo {
    let set_value = |field: SupplyField| {
        let mut values = file.set.values().into_iter();
        values.find_map(|(key, value)| value.filter(|_| key == field.key()))
    };
    let fields = SupplyField::ALL.map(|field| match set_value(field) {
        Some(value) => FieldFormat {
            resolution: 1.0 / f64::from(value.scale),
            step: value.step(),
            decimals: decimals(value.scale),
        },
        None => LACKING,
    });
    let protection = [SupplyField::Ovp, SupplyField::Ocp, SupplyField::Opp];
    let missing: Vec<SupplyField> = protection
        .into_iter()
        .filter(|&field| set_value(field).is_none())
        .collect();
    let voltage = decimals(file.measured.voltage.scale);
    let current = decimals(file.measured.current.scale);
    let power = file.measured.power.as_ref();
    let power = power.map_or(voltage.max(current), |power| decimals(power.scale));
    let device_rows: Vec<InfoRow> = file
        .info
        .iter()
        .map(|row| InfoRow {
            label: keep(&row.label),
            cut: false,
        })
        .collect();
    SupplyInfo {
        limits: Limits {
            voltage: file.limits.voltage,
            current: file.limits.current,
            power: file.limits.power(),
            ovp: None,
        },
        limits_reported: false,
        fields,
        missing: missing.leak(),
        readout_decimals: [voltage, current, power],
        slots: file.presets.as_ref().map_or(0, |presets| presets.count),
        has_regulation: false,
        has_totals: false,
        has_buzzer: file.buzzer.is_some(),
        has_trips: file.protection.is_some(),
        protection_rows: &[],
        device_rows: device_rows.leak(),
        settings: &[],
        connection: connection(&file.serial).leak(),
        usb_ids: None,
        connection_hint: None,
        note: file.note.as_deref().map(keep),
    }
}

/// The port and the three numbers of a Modbus RTU supply, with the profile's defaults.
fn connection(serial: &Serial) -> Vec<Param> {
    let number = |default: u32, range: std::ops::RangeInclusive<u32>, speed, suffix| {
        let (min, max) = range.into_inner();
        ParamKind::Number {
            default: u64::from(default),
            min: u64::from(min),
            max: u64::from(max),
            speed,
            suffix,
        }
    };
    vec![
        Param {
            key: "port",
            label: "Port",
            kind: ParamKind::Port,
            beside: false,
        },
        Param {
            key: "baud",
            label: "Baud",
            kind: number(serial.baud, format::BAUD, 1.0, ""),
            beside: false,
        },
        Param {
            key: "slave",
            label: "Slave",
            kind: number(serial.slave, format::SLAVE, 1.0, ""),
            beside: true,
        },
        Param {
            key: "timeout_ms",
            label: "Timeout",
            kind: number(serial.timeout_ms, format::TIMEOUT_MS, 10.0, " ms"),
            beside: false,
        },
    ]
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use super::engine::{decode, encode, encode_preset};
    use super::format::{Demo, read};
    use super::*;
    use crate::core::types::ConnectionState;
    use crate::kinds::supply::worker::{
        Connector, SupplyCommand, SupplyEvent, SupplyHandle, next_event, until_data, written,
    };
    use crate::kinds::supply::{Depth, MAX_SLOTS, Write};
    use crate::protocol::modbus::{FakeModbusDevice, ModbusClient, build_write_single_request};
    use crate::transport::serial::{SerialError, Transport};

    /// A made-up supply that uses every key of the format.
    pub(crate) const ACME_PS6010: &str = include_str!("testdata/acme-ps6010.toml");
    /// A made-up supply with only what the format requires.
    pub(crate) const ACME_PS3005: &str = include_str!("testdata/acme-ps3005.toml");
    /// A made-up 3 V supply with two slots and an OCP, without OVP, OPP, buzzer and demo values.
    pub(crate) const ACME_PS0305: &str = include_str!("testdata/acme-ps0305.toml");

    /// `ACME_PS6010` at the bounds of the format, as `acme-ps9999`: the longest name and maker,
    /// 99.99 V, 99.99 A (the currents at scale 100, so that it fits one register) and 6553.5 W,
    /// the most the OPP's one register holds at its scale 10.
    pub(crate) fn acme_at_the_bounds() -> String {
        ACME_PS6010
            .replacen("id = \"acme-ps6010\"", "id = \"acme-ps9999\"", 1)
            .replacen("name = \"PS6010\"", "name = \"PS9999-XYZ\"", 1)
            .replacen("maker = \"Acme\"", "maker = \"Acme Devices\"", 1)
            .replacen("voltage = 60.0", "voltage = 99.99", 1)
            .replacen("current = 10.0", "current = 99.99", 1)
            .replacen("power = 600.0", "power = 6553.5", 1)
            .replace("scale = 1000 }", "scale = 100 }")
    }

    /// `ACME_PS6010` with `from`, which it holds exactly once, replaced by `to`.
    pub(crate) fn edited(from: &str, to: &str) -> String {
        let count = ACME_PS6010.matches(from).count();
        assert_eq!(count, 1, "{from:?} is in the test profile {count} times");
        ACME_PS6010.replacen(from, to, 1)
    }

    #[test]
    fn the_test_profiles_read() {
        let full =
            read("acme-ps6010", ACME_PS6010).unwrap_or_else(|problems| panic!("{problems:#?}"));
        assert_eq!(full.measured.voltage.words, 2);
        assert_eq!(full.set.ovp.as_ref().and_then(|ovp| ovp.step), Some(0.5));
        assert_eq!(full.limits.power(), 600.0);
        assert_eq!(full.info.len(), 2);
        assert_eq!(full.info[0].expect, Some(6010));
        assert_eq!(full.demo.presets.as_ref().map(Vec::len), Some(4));

        let bare =
            read("acme-ps3005", ACME_PS3005).unwrap_or_else(|problems| panic!("{problems:#?}"));
        assert_eq!(bare.measured.voltage.words, 1);
        assert_eq!(bare.set.voltage.step(), 0.1);
        assert_eq!(bare.limits.power(), 150.0);
        assert!(bare.set.ovp.is_none() && bare.set.ocp.is_none() && bare.set.opp.is_none());
        assert!(bare.protection.is_none() && bare.presets.is_none() && bare.buzzer.is_none());
        assert!(bare.info.is_empty());
        assert_eq!(bare.demo, Demo::default());

        let partial =
            read("acme-ps0305", ACME_PS0305).unwrap_or_else(|problems| panic!("{problems:#?}"));
        assert_eq!(partial.limits.voltage, 3.0);
        assert!(
            partial.set.ovp.is_none() && partial.set.ocp.is_some() && partial.set.opp.is_none()
        );
        let slots = partial.presets.as_ref().map(|presets| presets.count);
        assert_eq!(slots, Some(2));
        assert!(partial.protection.is_some() && partial.buzzer.is_none());
        assert!(partial.note.is_some());
        assert_eq!(partial.info.len(), 1);
        assert_eq!(partial.demo, Demo::default());
    }

    /// `read` refuses `text` as the file `id`, with a problem that starts with `path`; every
    /// problem is one line.
    fn assert_refused(id: &str, text: &str, path: &str) {
        let problems = match read(id, text) {
            Ok(_) => panic!("{path}: no problem"),
            Err(problems) => problems,
        };
        let start = format!("{path}: ");
        let found = problems.iter().any(|problem| problem.starts_with(&start));
        assert!(found, "{path}: {problems:#?}");
        let one_line = problems.iter().all(|problem| !problem.contains('\n'));
        assert!(one_line, "{problems:#?}");
    }

    #[test]
    fn every_check_refuses_its_mistake() {
        const ID: &str = "acme-ps6010";
        let bits: Vec<String> = (0..17).map(|bit| format!("\"B{bit}\"")).collect();
        let bits = format!("bits = [{}]", bits.join(", "));
        let rows =
            (3..=7).map(|row| format!("[[info]]\nlabel = \"Row {row}\"\nregister = {row}\n\n"));
        let seven_rows = format!("{}[demo]", rows.collect::<String>());
        // Each an edit of the full test profile, `from` to `to`, and the path of its problem; one
        // case per line, which rustfmt would split.
        #[rustfmt::skip]
        let cases = [
            ("format = 1", "format = 2", "format"),
            ("id = \"acme-ps6010\"", "id = \"acme-ps6011\"", "id"),
            ("status = \"verified\"", "status = \"beta\"", "status"),
            ("protocol = \"modbus-rtu\"", "protocol = \"scpi\"", "protocol"),
            ("baud = 19200", "baud = 300", "serial.baud"),
            ("slave = 7", "slave = 0", "serial.slave"),
            ("timeout_ms = 300", "timeout_ms = 50", "serial.timeout_ms"),
            ("voltage = 60.0", "voltage = 0.0", "limits.voltage"),
            ("voltage = 60.0", "voltage = -1.0", "limits.voltage"),
            ("voltage = 60.0", "voltage = nan", "limits.voltage"),
            ("[limits]\nvoltage = 60.0\ncurrent = 10.0\npower = 600.0\n", "", "limits"),
            ("0x0120, scale = 100 }", "0x0120, scale = 3 }", "set.voltage.scale"),
            ("1000, words = 2 }", "1000, words = 3 }", "measured.voltage.words"),
            ("step = 0.5", "step = 0.0", "set.ovp.step"),
            ("step = 0.5", "step = 0.001", "set.ovp.step"),
            // The measured voltage fits its two words (700000), the set voltage's one word not.
            ("voltage = 60.0", "voltage = 700.0", "set.voltage"),
            ("register = 0x0122", "register = 0x0120", "set.ovp.register"),
            // Its second word 0x0112 is the register of the measured current.
            ("register = 0x0110", "register = 0x0111", "measured.current.register"),
            ("count = 4", "count = 7", "presets.count"),
            ("count = 4", "count = 0", "presets.count"),
            ("stride = 4", "stride = 2", "presets.stride"),
            ("offset = 2", "offset = 0", "presets.current.offset"),
            // The voltage of the first slot on the output register.
            ("base = 0x0200", "base = 0x0100", "presets.voltage"),
            ("bits = [\"OVP\", \"OCP\", \"OTP\"]", &bits, "protection.bits"),
            ("\"OCP\"", "\"\"", "protection.bits"),
            ("[demo]", &seven_rows, "info"),
            ("register = 0x0001", "register = 0x0001\nexpect = 112", "info"),
            ("set = { voltage = 24.0", "set = { voltage = 70.0", "demo.set.voltage"),
            (", [48.0, 1.0]]", "]", "demo.presets"),
            ("info = [6010, 112]", "info = [6010]", "demo.info"),
            ("at = 0.25", "at = 1.5", "demo.trend.at"),
        ];
        // The other checks of the format.
        #[rustfmt::skip]
        let more = [
            ("name = \"PS6010\"", "name = \"PS6010-ABCD\"", "name"),
            ("maker = \"Acme\"", "maker = \"\"", "maker"),
            ("transport = \"USB serial, Modbus RTU\"", "transport = \"\"", "transport"),
            ("note = \"A made-up supply for the tests\"", "note = \"\"", "note"),
            ("power = 600.0", "power = 0.0", "limits.power"),
            ("register = 0x0113", "register = 0xFFFF", "measured.power.register"),
            ("base = 0x0200", "base = 0xFFF8", "presets.base"),
            ("offset = 0, scale = 100 }", "offset = 4, scale = 100 }", "presets.voltage.offset"),
            ("offset = 0, scale = 100 }", "offset = 0, scale = 50 }", "presets.voltage.scale"),
            // 60 V times 10000 does not fit the one register of a slot.
            ("offset = 0, scale = 100 }", "offset = 0, scale = 10000 }", "presets.voltage.scale"),
            // Nor do 10 A times 10000.
            ("offset = 2, scale = 1000 }", "offset = 2, scale = 10000 }", "presets.current.scale"),
            ("port = \"/dev/cu.usbserial-AC01\"", "port = \"\"", "demo.port"),
            ("measured = { voltage = 24.0", "measured = { voltage = -1.0", "demo.measured.voltage"),
            ("ovp = { register = 0x0122, scale = 100, step = 0.5 }\n", "", "demo.set.ovp"),
            ("[48.0, 1.0]]", "[48.0, 1.0, 9.0]]", "demo.presets"),
            ("current_before = 0.5", "current_before = 11.0", "demo.trend.current_before"),
            // The memory tiles show two digits before the point: "99.99 V", "99.999 A".
            ("voltage = 60.0", "voltage = 120.0", "limits.voltage"),
            // 99.995 V shows as 100.00 V in a slot of scale 100.
            ("voltage = 60.0", "voltage = 99.995", "limits.voltage"),
            ("current = 10.0", "current = 120.0", "limits.current"),
            // The OPP's field, scale 10, would show 100000.0: eight characters.
            ("power = 600.0", "power = 100000.0", "limits.power"),
        ];
        for (from, to, path) in cases.into_iter().chain(more) {
            assert_refused(ID, &edited(from, to), path);
        }
        // An id that is the file name but not kebab case.
        assert_refused(
            "Acme",
            &edited("id = \"acme-ps6010\"", "id = \"Acme\""),
            "id",
        );
        // A slot is one read: its two offsets span at most 125 registers.
        assert_refused(ID, &slot_span(126), "presets.current.offset");
        read(ID, &slot_span(125)).unwrap_or_else(|problems| panic!("{problems:#?}"));

        // A key the format does not know: the parse fails, and its one problem names the key.
        let problems = read(ID, &edited("[set]\nvoltage =", "[set]\nvoltge =")).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(problems[0].contains("voltge"), "{problems:#?}");
    }

    /// `ACME_PS6010` with the current of each slot at the offset `span - 1` and the stride `span`:
    /// its two offsets span `span` registers.
    fn slot_span(span: u16) -> String {
        let current = format!("offset = {}, scale = 1000 }}", span - 1);
        edited("stride = 4", &format!("stride = {span}")).replacen(
            "offset = 2, scale = 1000 }",
            &current,
            1,
        )
    }

    #[test]
    fn a_limit_the_page_cannot_show_is_refused_with_why() {
        let problems = |text: &str| read("acme-ps6010", text).unwrap_err();
        let rule = "the page's value slots show at most two digits before the point";
        assert_eq!(
            problems(&edited("voltage = 60.0", "voltage = 120.0")),
            [format!("limits.voltage: 120 is not below 100: {rule}")]
        );
        assert_eq!(
            problems(&edited("voltage = 60.0", "voltage = 99.995")),
            [format!(
                "limits.voltage: 99.995 shows as 100.00 at the scale 100 of presets.voltage, not \
                 below 100: {rule}"
            )]
        );
        // The tiles write a current with three decimals; 99.995 A fits no register of scale 1000.
        let text = edited("current = 10.0", "current = 99.995").replacen(
            "offset = 2, scale = 1000 }",
            "offset = 2, scale = 100 }",
            1,
        );
        let problems_of_current: Vec<String> = problems(&text)
            .into_iter()
            .filter(|problem| problem.starts_with("limits."))
            .collect();
        assert_eq!(
            problems_of_current,
            [format!(
                "limits.current: 99.995 shows as 100.000 at the scale 100 of presets.current, not \
                 below 100: {rule}"
            )]
        );
        // A set value has one register, which cannot hold eight characters either.
        assert_eq!(
            problems(&edited("power = 600.0", "power = 100000.0")),
            [
                "limits.power: 100000 shows as 100000.0 at the scale 10 of set.opp, 8 characters: \
                 the page's value slots show at most 7",
                "set.opp: the limit 100000 times the scale 10 does not fit one register (65535)"
            ]
        );
        // Without a power limit, voltage times current.
        let text = edited("power = 600.0\n", "").replacen(
            "scale = 10, step = 10.0 }",
            "scale = 10000, step = 10.0 }",
            1,
        );
        assert_eq!(
            problems(&text),
            [
                "limits.power: 600 (voltage times current) shows as 600.0000 at the scale 10000 of \
                 set.opp, 8 characters: the page's value slots show at most 7",
                "set.opp: the limit 600 times the scale 10000 does not fit one register (65535)"
            ]
        );
        assert_eq!(
            problems(&slot_span(126)),
            [
                "presets.current.offset: the two offsets span 126 registers, at most 125: a slot is \
              read in one request"
            ]
        );

        // Every set field shows its limit with the decimals of its scale in seven characters;
        // without slots, so that no memory tile rounds the limit first.
        let seven = "8 characters: the page's value slots show at most 7";
        let voltage = ("voltage = 60.0", "voltage = 99.99999");
        let current = [
            ("current = 10.0", "current = 99.99999"),
            ("0x0112, scale = 1000 }", "0x0112, scale = 100 }"),
            ("0x0121, scale = 1000 }", "0x0121, scale = 100 }"),
            ("0x0123, scale = 1000 }", "0x0123, scale = 100 }"),
        ];
        let fine = "register = 0x0130, scale = 10000";
        for (edits, path, field) in [
            (
                vec![voltage, ("0x0122, scale = 100,", "0x0130, scale = 10000,")],
                "limits.voltage",
                "set.ovp",
            ),
            (
                vec![voltage, ("register = 0x0120, scale = 100", fine)],
                "limits.voltage",
                "set.voltage",
            ),
            (
                [&current[..], &[("register = 0x0121, scale = 100", fine)]].concat(),
                "limits.current",
                "set.current",
            ),
            (
                [&current[..], &[("register = 0x0123, scale = 100", fine)]].concat(),
                "limits.current",
                "set.ocp",
            ),
        ] {
            let line = format!(
                "{path}: 99.99999 shows as 100.0000 at the scale 10000 of {field}, {seven}"
            );
            // Nor does the one register of a set value hold it.
            let register = format!(
                "{field}: the limit 99.99999 times the scale 10000 does not fit one register (65535)"
            );
            assert_eq!(problems(&without_slots(&edits)), [line, register]);
        }
    }

    /// `ACME_PS6010` without its slots and their demo values, with each edit `from` to `to`,
    /// each of which it holds once.
    fn without_slots(edits: &[(&str, &str)]) -> String {
        let slots = "[presets]\ncount = 4\nbase = 0x0200\nstride = 4\n\
                     voltage = { offset = 0, scale = 100 }\ncurrent = { offset = 2, scale = 1000 }\n";
        let demo = "presets = [[5.0, 1.0], [12.0, 2.0], [24.0, 2.0], [48.0, 1.0]]\n";
        let mut text = edited(slots, "").replacen(demo, "", 1);
        for (from, to) in edits {
            assert_eq!(text.matches(from).count(), 1, "{from:?}");
            text = text.replacen(from, to, 1);
        }
        text
    }

    /// Two single-register writes would leave the supply between them with a mix of the old and
    /// the new value, which can lie above the profile's limit: a set value has one register, a
    /// measured value may have two.
    #[test]
    fn a_set_value_in_two_registers_is_refused() {
        let one = "opp = { register = 0x0124, scale = 10, step";
        let two = "opp = { register = 0x0124, scale = 10, words = 2, step";
        let why = "a set value in two registers would be written in two requests, and between them \
                   the supply would hold a mix of the old and the new value";
        let problems = read("acme-ps6010", &edited(one, two)).unwrap_err();
        assert_eq!(problems, [format!("set.opp.words: 2 is not 1: {why}")]);
        // The full test profile reads its measured voltage and power in two registers each.
        let full = read("acme-ps6010", ACME_PS6010).unwrap();
        assert_eq!(
            (full.measured.voltage.words, full.set.voltage.words),
            (2, 1)
        );
    }

    #[test]
    fn all_problems_of_a_file_are_listed() {
        let text = edited("format = 1", "format = 2").replacen("slave = 7", "slave = 0", 1);
        let problems = read("acme-ps6010", &text).unwrap_err();
        assert_eq!(problems.len(), 2, "{problems:#?}");
        assert!(problems[0].starts_with("format: "), "{problems:#?}");
        assert!(problems[1].starts_with("serial.slave: "), "{problems:#?}");

        // What is checked against a limit that fails its own check is not listed again.
        let problems = read("acme-ps6010", &edited("voltage = 60.0", "voltage = nan")).unwrap_err();
        assert_eq!(
            problems,
            ["limits.voltage: NaN is not a finite number above 0"]
        );
    }

    #[test]
    fn a_parse_error_starts_with_the_key_path_of_its_place() {
        let problem = |from: &str, to: &str| {
            let problems = read("acme-ps6010", &edited(from, to)).unwrap_err();
            assert_eq!(problems.len(), 1, "{problems:#?}");
            problems[0].clone()
        };
        assert_eq!(
            problem("scale = 1000, words = 2 }", "scale = 1000, wrds = 2 }"),
            "measured.voltage: unknown field `wrds`, expected one of `register`, `scale`, `words` \
             (line 25)"
        );
        assert_eq!(
            problem("ovp = 26.0", "ovp = \"26\""),
            "demo.set: invalid type: string \"26\", expected f64 (line 64)"
        );
        assert_eq!(
            problem("label = \"Firmware\"\n", ""),
            "info.label: missing field `label` (line 55)"
        );
        assert_eq!(
            problem("slave = 7\n", ""),
            "serial.slave: missing field `slave` (line 11)"
        );
    }

    const fn field(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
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

    #[test]
    fn the_info_follows_the_profile() {
        const EXPECTED: SupplyInfo = SupplyInfo {
            limits: Limits {
                voltage: 60.0,
                current: 10.0,
                power: 600.0,
                ovp: None,
            },
            limits_reported: false,
            fields: [
                field(0.01, 0.1, 2),
                field(0.001, 0.01, 3),
                field(0.01, 0.5, 2),
                field(0.001, 0.01, 3),
                field(0.1, 10.0, 1),
            ],
            missing: &[],
            readout_decimals: [3, 3, 2],
            slots: 4,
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
                    label: "Firmware",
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
                    kind: number(19_200, 1_200, 115_200, 1.0, ""),
                    beside: false,
                },
                Param {
                    key: "slave",
                    label: "Slave",
                    kind: number(7, 1, 247, 1.0, ""),
                    beside: true,
                },
                Param {
                    key: "timeout_ms",
                    label: "Timeout",
                    kind: number(300, 100, 5_000, 10.0, " ms"),
                    beside: false,
                },
            ],
            usb_ids: None,
            connection_hint: None,
            note: Some("A made-up supply for the tests"),
        };
        let profile = Profile::load("acme-ps6010", ACME_PS6010).unwrap();
        assert_eq!(*profile.info(), EXPECTED);
        assert_eq!(profile.file.id, "acme-ps6010");
    }

    #[test]
    fn a_bare_profile_lacks_what_it_does_not_name() {
        use SupplyField::*;
        let info = Profile::load("acme-ps3005", ACME_PS3005).unwrap().info();
        assert_eq!(info.missing, [Ovp, Ocp, Opp]);
        for lacking in [Ovp, Ocp, Opp] {
            assert_eq!(
                info.fields[lacking.index()],
                field(1.0, 1.0, 0),
                "{lacking:?}"
            );
        }
        assert_eq!(info.fields[Voltage.index()], field(0.01, 0.1, 2));
        assert_eq!(info.fields[Current.index()], field(0.001, 0.01, 3));
        assert_eq!(info.slots, 0);
        assert!(!info.has_buzzer && !info.has_trips);
        assert!(info.device_rows.is_empty());
        assert_eq!(info.limits.power, 150.0);
        assert_eq!(info.readout_decimals, [2, 3, 3]);
        assert_eq!(info.note, None);
        let defaults = info.defaults().numbers.into_iter().collect::<Vec<_>>();
        assert_eq!(
            defaults,
            [("baud", 9_600), ("slave", 1), ("timeout_ms", 500)]
        );
    }

    /// Only values that fail before the port is opened: no test opens a port.
    #[test]
    fn open_refuses_a_missing_or_wrong_number() {
        let profile = Profile::load("acme-ps6010", ACME_PS6010).unwrap();
        let refused = |numbers: &[(&'static str, u64)]| {
            let values = ConnectionValues {
                port: "/dev/cu.usbserial-AC01".to_string(),
                numbers: numbers.iter().copied().collect(),
            };
            profile.open(&values).err().map(|error| error.to_string())
        };
        let text = |text: &str| Some(text.to_string());
        assert_eq!(refused(&[]), text("no value for baud"));
        let baud = ("baud", 19_200);
        assert_eq!(refused(&[baud]), text("no value for slave"));
        assert_eq!(
            refused(&[baud, ("slave", 300)]),
            text("slave 300 is out of range")
        );
        assert_eq!(
            refused(&[("baud", 5_000_000_000), ("slave", 7)]),
            text("baud 5000000000 is out of range")
        );
        assert_eq!(
            refused(&[baud, ("slave", 7)]),
            text("no value for timeout_ms")
        );
    }

    #[test]
    fn the_format_allows_the_slots_the_page_shows() {
        assert_eq!(format::MAX_SLOTS, MAX_SLOTS);
    }

    #[test]
    fn the_mark_is_a_checksum_of_the_values() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);

        let mark = |text: &str| {
            let profile = Profile::load("acme-ps6010", text);
            let profile = profile.unwrap_or_else(|problems| panic!("{problems:#?}"));
            profile.mark().to_string()
        };
        let base = mark(ACME_PS6010);
        let hex = base
            .strip_prefix("profile ")
            .unwrap_or_else(|| panic!("{base}"));
        let lower_hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        assert!(hex.len() == 16 && hex.bytes().all(lower_hex), "{base}");
        // Pinned: an update of the toml crate that wrote a table otherwise would change the mark
        // of every profile.
        assert_eq!(base, "profile 9cfcd432778a2270");

        // Comments, blank lines and the order of keys do not count.
        assert_eq!(mark(&format!("# Another comment.\n{ACME_PS6010}")), base);
        assert_eq!(mark(&ACME_PS6010.replace("\n\n", "\n\n\n")), base);
        let swapped = edited(
            "name = \"PS6010\"\nmaker = \"Acme\"",
            "maker = \"Acme\"\nname = \"PS6010\"",
        );
        assert_eq!(mark(&swapped), base);
        // Every value does.
        assert_ne!(
            mark(&edited("name = \"PS6010\"", "name = \"PS6011\"")),
            base
        );
    }

    /// A `FakeModbusDevice` the test still reaches while the worker's driver owns it.
    #[derive(Clone)]
    struct Shared(Arc<Mutex<FakeModbusDevice>>);

    impl Transport for Shared {
        fn send_and_receive(
            &mut self,
            request: &[u8],
            minimum_response_len: usize,
            timeout: Duration,
        ) -> Result<Vec<u8>, SerialError> {
            let mut device = self.0.lock().unwrap();
            device.send_and_receive(request, minimum_response_len, timeout)
        }
    }

    /// `profile` through the one supply worker, as the app starts it, over a fake that holds the
    /// registers of its demo: Connect reads the demo's data. Each write the profile allows, once,
    /// gives its notice and the data read back, and the fake then holds what the engine encodes:
    /// the output on and off, each set field at half its limit, store and recall of slot 0, the
    /// buzzer off and on. A setting, which the format has none of, is refused with its notice.
    /// Then Disconnect; the fake got those writes, in order, and no other.
    pub(crate) fn run_through_the_worker(profile: &'static Profile) {
        let (file, info) = (&profile.file, profile.info());
        let id = file.id.as_str();
        let slave = u8::try_from(file.serial.slave).unwrap();
        let timeout = Duration::from_millis(u64::from(file.serial.timeout_ms));
        let registers = demo::registers(profile).unwrap_or_else(|error| panic!("{id}: {error}"));
        let registers: Vec<(u16, u16)> = registers.into_iter().collect();
        let fake = FakeModbusDevice::new(slave, &registers);
        let log = Arc::clone(&fake.log);
        let device = Shared(Arc::new(Mutex::new(fake)));
        let held = || device.0.lock().unwrap().registers.clone();
        let opened = device.clone();
        let connector: Connector = Box::new(move |_: &ConnectionValues| {
            let supply = ProfileSupply::connect(profile, opened.clone(), slave, timeout)?;
            Ok(Box::new(supply) as Box<dyn SupplyDriver>)
        });
        let handle = SupplyHandle::spawn(file.name.as_str(), info, connector, Arc::new(|| {}));
        let state = SupplyEvent::ConnectionStateChanged;

        handle.send(SupplyCommand::Connect(info.defaults()));
        let connected = until_data(&handle);
        let states = [
            state(ConnectionState::Connecting),
            state(ConnectionState::Connected),
        ];
        assert_eq!(connected[..2], states, "{id}");
        let SupplyEvent::DataUpdated(data) = &connected[2] else {
            panic!("{id}: {connected:?}");
        };
        assert_eq!(
            **data,
            profile.demo().data,
            "{id}: the demo is what a read shows"
        );

        // Each write: its notice, then the data read back, which is what the fake holds, and the
        // fake holds `writes`.
        let mut sent = Vec::new();
        let mut write = |write: Write, notice: &str, writes: Vec<(u16, u16)>| {
            handle.send(SupplyCommand::Write(write));
            let (shown, data) = written(&handle);
            assert_eq!(shown, notice, "{id}: {write:?}");
            let held = held();
            assert_eq!(data, decode(profile, &held), "{id}: {write:?}");
            for (register, value) in &writes {
                assert_eq!(held.get(register), Some(value), "{id}: {write:?}");
            }
            sent.extend(writes);
            data
        };
        let output = file.output.register;
        let data = write(Write::Output(true), "Output set ON", vec![(output, 1)]);
        assert!(data.output_on, "{id}");
        let data = write(Write::Output(false), "Output set OFF", vec![(output, 0)]);
        assert!(!data.output_on, "{id}");

        let fields = SupplyField::ALL
            .into_iter()
            .filter(|&field| info.has(field));
        for field in fields {
            let format = info.fields[field.index()];
            let value = info.field_spec(field, info.limits).max / 2.0;
            let decimals = format.decimals;
            let shown = f64::from(value as f32);
            let (name, unit) = (field.notice(), field.unit());
            let notice = format!("{name} applied: {shown:.decimals$} {unit}");
            let writes = encode(profile, field, value).unwrap();
            let data = write(Write::Set(field, value), &notice, writes);
            let off = (data.value(field) - value).abs();
            assert!(
                off <= format.resolution,
                "{id}: {field:?} {}",
                data.value(field)
            );
        }

        if info.slots > 0 {
            let (voltage, current) = (info.limits.voltage / 4.0, info.limits.current / 4.0);
            let store = Write::Store {
                slot: 0,
                voltage,
                current,
            };
            let notice = format!("Preset M1 saved: {voltage:.2} V / {current:.3} A");
            let writes = encode_preset(profile, 0, voltage, current).unwrap();
            let data = write(store, &notice, writes);

            // The recall sets the voltage and the current of slot 0, as the slot holds them: a
            // quarter of the current limit, below the half set above, so the current first.
            let (voltage, current) = data.presets[0];
            assert!(current < data.value(SupplyField::Current), "{id}");
            let notice = format!("Preset M1 recalled: {voltage:.2} V / {current:.3} A");
            let mut writes = encode(profile, SupplyField::Current, current).unwrap();
            writes.extend(encode(profile, SupplyField::Voltage, voltage).unwrap());
            write(Write::Recall(0), &notice, writes);
        }

        if let Some(buzzer) = &file.buzzer {
            for (on, notice) in [(false, "Buzzer disabled"), (true, "Buzzer enabled")] {
                let data = write(
                    Write::Buzzer(on),
                    notice,
                    vec![(buzzer.register, on.into())],
                );
                assert_eq!(data.buzzer, Some(on), "{id}");
            }
        }

        assert!(info.settings.is_empty(), "{id}");
        let setting = Write::Setting {
            index: 0,
            value: 1.0,
        };
        handle.send(SupplyCommand::Write(setting));
        let refused = loop {
            match next_event(&handle) {
                SupplyEvent::Notice(text) => break text,
                SupplyEvent::DataUpdated(_) => {}
                event => panic!("{id}: {event:?} before the refusal"),
            }
        };
        assert_eq!(refused, format!("{} has no settings", file.name), "{id}");

        handle.send(SupplyCommand::Disconnect);
        loop {
            match next_event(&handle) {
                SupplyEvent::DataUpdated(_) => {}
                event => {
                    assert_eq!(event, state(ConnectionState::Disconnected), "{id}");
                    break;
                }
            }
        }
        let requests = log.lock().unwrap().clone();
        let writes: Vec<Vec<u8>> = requests
            .into_iter()
            .filter(|request| request[1] == 0x06)
            .collect();
        let sent: Vec<Vec<u8>> = sent
            .iter()
            .map(|&(register, value)| build_write_single_request(slave, register, value))
            .collect();
        assert_eq!(writes, sent, "{id}: the writes, in order");
    }

    #[test]
    fn the_test_profiles_run_through_the_worker() {
        for (id, text) in [
            ("acme-ps6010", ACME_PS6010),
            ("acme-ps3005", ACME_PS3005),
            ("acme-ps0305", ACME_PS0305),
        ] {
            run_through_the_worker(Profile::load(id, text).unwrap());
        }
    }

    /// The widest slot the format allows is the most registers a Modbus read gets, and a profile
    /// with it reads each slot in one request through the worker.
    #[test]
    fn a_slot_of_the_widest_span_is_one_read() {
        let device = FakeModbusDevice::new(1, &[]);
        let mut client = ModbusClient::new(device, 1, Duration::from_millis(100));
        let most = u16::try_from(format::MAX_READ).unwrap();
        assert!(client.read_holding_registers(0, most).is_ok());
        assert!(client.read_holding_registers(0, most + 1).is_err());

        let profile = Profile::load("acme-ps6010", &slot_span(most)).unwrap();
        let full = engine::requests(profile, Depth::Full);
        assert!(full.contains(&(0x0200, most)), "{full:?}");
        run_through_the_worker(profile);
    }

    #[test]
    fn the_profiles_of_the_tree_are_found_and_load() {
        let ids: Vec<&str> = profiles()
            .iter()
            .map(|profile| profile.file.id.as_str())
            .collect();
        assert!(ids.contains(&"hanmatek-hm310t"), "{ids:?}");
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(ids, sorted, "in the order of the ids, each once");

        // The files of `profiles/` as the disk holds them now: the ones the build found, with the
        // same text, and each loads.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("profiles");
        let entries = std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{dir:?}: {e}"));
        let mut on_disk = Vec::new();
        for entry in entries {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let id = name.strip_suffix(".toml");
            let id = id.unwrap_or_else(|| panic!("profiles/{name} is no .toml file"));
            let text = std::fs::read_to_string(dir.join(&name));
            let text = text.unwrap_or_else(|e| panic!("profiles/{name}: {e}"));
            on_disk.push((id.to_string(), text));
        }
        on_disk.sort();
        let mut found: Vec<(String, String)> = FILES
            .iter()
            .map(|&(id, text)| (id.to_string(), text.to_string()))
            .collect();
        found.sort();
        assert_eq!(found, on_disk);
        for &(id, text) in FILES {
            Profile::load(id, text).unwrap_or_else(|problems| panic!("{id}: {problems:#?}"));
        }
        assert_eq!(profiles().len(), FILES.len());
    }

    #[test]
    fn every_profile_runs_through_the_worker() {
        assert!(!profiles().is_empty(), "no profile");
        for &profile in profiles() {
            run_through_the_worker(profile);
        }
    }
}
