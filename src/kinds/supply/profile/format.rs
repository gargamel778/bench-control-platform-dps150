//! The profile format, version 1: one TOML file per supply that names its registers, and the
//! checks a file has to pass (`read`). Each problem is one line that starts with the key path it
//! is about. Only `std`, `serde` and `toml`: the build script (`build.rs`) compiles this file as
//! well and runs `read` on each file of `profiles/`, so that a profile that fails a check fails
//! the build.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::ops::RangeInclusive;

use serde::Deserialize;

/// The version of the format this file reads.
pub const FORMAT: i64 = 1;
/// The scales of a value: the register holds the value times its scale.
pub const SCALES: [u32; 5] = [1, 10, 100, 1_000, 10_000];
/// The most preset slots: the tiles of the supply page's memory strip.
pub const MAX_SLOTS: usize = 6;
/// The most registers one read gets (`ModbusClient::read_holding_registers`): a preset slot is
/// one read, from the lower of its two registers to the higher.
pub const MAX_READ: u32 = 125;
/// The ranges of the connection numbers, as the supply page offers them.
pub const BAUD: RangeInclusive<u32> = 1_200..=115_200;
pub const SLAVE: RangeInclusive<u32> = 1..=247;
pub const TIMEOUT_MS: RangeInclusive<u32> = 100..=5_000;

const MAX_BITS: usize = 16;
const MAX_INFO_ROWS: usize = 6;
/// What the voltage and current limits stay below: the memory tiles of the supply page show two
/// digits before the point ("99.99 V", "99.999 A").
const LIMIT_BELOW: f64 = 100.0;
/// Why a limit stays below `LIMIT_BELOW`.
const TWO_DIGITS: &str = "the page's value slots show at most two digits before the point";
/// The characters, the point included, that a set field of the supply page shows of its value:
/// the set voltage and current, OVP, OCP and OPP ("9999.99" at scale 100).
const FIELD_CHARACTERS: usize = 7;

/// A profile as its file says it: one struct per table, each refusing keys it does not know.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileFile {
    pub format: i64,
    pub id: String,
    pub name: String,
    pub maker: String,
    pub status: String,
    pub protocol: String,
    pub transport: String,
    pub note: Option<String>,
    pub serial: Serial,
    pub limits: Limits,
    pub output: Register,
    pub measured: Measured,
    pub set: Set,
    pub protection: Option<Protection>,
    pub presets: Option<Presets>,
    pub buzzer: Option<Register>,
    #[serde(default)]
    pub info: Vec<Info>,
    #[serde(default)]
    pub demo: Demo,
}

/// The defaults of the connection numbers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Serial {
    pub baud: u32,
    pub slave: u32,
    pub timeout_ms: u32,
}

/// The highest setpoints and the highest OPP.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub voltage: f64,
    pub current: f64,
    pub power: Option<f64>,
}

impl Limits {
    /// The power limit: the file's, else voltage times current.
    pub fn power(&self) -> f64 {
        self.power.unwrap_or(self.voltage * self.current)
    }

    /// The limit of the value `key`: voltage for voltage and OVP, current for current and OCP,
    /// power for power and OPP.
    fn of(&self, key: &str) -> f64 {
        match quantity(key) {
            "voltage" => self.voltage,
            "current" => self.current,
            _ => self.power(),
        }
    }
}

/// A table of one register: `[output]` and `[buzzer]`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Register {
    pub register: u16,
}

/// What the supply measures.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measured {
    pub voltage: Value,
    pub current: Value,
    pub power: Option<Value>,
}

impl Measured {
    /// Every measured value by its key: voltage, current and power.
    pub fn values(&self) -> [(&'static str, Option<&Value>); 3] {
        [
            ("voltage", Some(&self.voltage)),
            ("current", Some(&self.current)),
            ("power", self.power.as_ref()),
        ]
    }
}

/// A value the app reads: `words` registers from `register`, the high word first, holding the
/// value times `scale`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Value {
    pub register: u16,
    pub scale: u32,
    #[serde(default = "one_word")]
    pub words: u8,
}

/// What the app sets; a protection value the file leaves out is one the supply lacks.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Set {
    pub voltage: SetValue,
    pub current: SetValue,
    pub ovp: Option<SetValue>,
    pub ocp: Option<SetValue>,
    pub opp: Option<SetValue>,
}

impl Set {
    /// Every set value by its key: voltage, current, OVP, OCP and OPP.
    pub fn values(&self) -> [(&'static str, Option<&SetValue>); 5] {
        [
            ("voltage", Some(&self.voltage)),
            ("current", Some(&self.current)),
            ("ovp", self.ovp.as_ref()),
            ("ocp", self.ocp.as_ref()),
            ("opp", self.opp.as_ref()),
        ]
    }
}

/// A value the app reads and writes, and the step of its stepper.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetValue {
    pub register: u16,
    pub scale: u32,
    #[serde(default = "one_word")]
    pub words: u8,
    pub step: Option<f64>,
}

impl SetValue {
    /// The file's step, else 10 / scale.
    pub fn step(&self) -> f64 {
        self.step.unwrap_or(10.0 / f64::from(self.scale))
    }
}

fn one_word() -> u8 {
    1
}

/// The trip register: bit n set shows label n.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Protection {
    pub register: u16,
    pub bits: Vec<String>,
}

/// The preset slots: slot n holds its voltage at `base + n * stride + voltage.offset`, its
/// current at the current's offset.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presets {
    pub count: usize,
    pub base: u16,
    pub stride: u16,
    pub voltage: PresetValue,
    pub current: PresetValue,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresetValue {
    pub offset: u16,
    pub scale: u32,
}

/// A row of the page's Device section: a register shown as a number; `expect` is the value the
/// supply has to report.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Info {
    pub label: String,
    pub register: u16,
    pub expect: Option<u16>,
}

/// What demo mode shows; each key left out has a default.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Demo {
    pub port: Option<String>,
    pub wide_port: Option<String>,
    pub output: Option<bool>,
    pub buzzer: Option<bool>,
    pub measured: DemoMeasured,
    pub set: DemoSet,
    /// Each `[voltage, current]`; a list of lists, since toml would read a longer array into a
    /// pair without a word: the checks count them.
    pub presets: Option<Vec<Vec<f64>>>,
    pub info: Option<Vec<u16>>,
    pub trend: Option<Trend>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DemoMeasured {
    pub voltage: Option<f64>,
    pub current: Option<f64>,
    pub power: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DemoSet {
    pub voltage: Option<f64>,
    pub current: Option<f64>,
    pub ovp: Option<f64>,
    pub ocp: Option<f64>,
    pub opp: Option<f64>,
}

impl DemoSet {
    /// Every demo set value by its key, in the order of `Set::values`.
    pub fn values(&self) -> [(&'static str, Option<f64>); 5] {
        [
            ("voltage", self.voltage),
            ("current", self.current),
            ("ovp", self.ovp),
            ("ocp", self.ocp),
            ("opp", self.opp),
        ]
    }
}

/// A step of the demo trend: the current before it, and where it is, as a part of the trend.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trend {
    pub current_before: f64,
    pub at: f64,
}

/// Reads the profile `id` (its file name without `.toml`) from `text`: the file parsed, then
/// every check. A file that does not parse has one problem; one that parses, every problem the
/// checks find.
pub fn read(id: &str, text: &str) -> Result<ProfileFile, Vec<String>> {
    let file: ProfileFile =
        toml::from_str(text).map_err(|error| vec![parse_problem(text, &error)])?;
    let mut problems = Problems::default();
    problems.check(id, &file);
    if problems.0.is_empty() {
        Ok(file)
    } else {
        Err(problems.0)
    }
}

/// The parse error as one line: the key path of its place as far as the lines of the file tell
/// (the table header above it and the key of its line), toml's message and the line.
///
/// A guess from the lines, not from toml's tables, so the path is wrong where the lines mislead
/// it: a line inside a multi-line array that looks like a header, such as `[48.0]`, counts as
/// one (`48.0.buzzer2` for `demo.buzzer2`); in a file that starts with a table header, a missing
/// top-level key gets that table's path (`serial.format` for `format`); and a quoted table name,
/// such as `["serial"]`, is no header to it, so its keys get the table above (`baud` for
/// `serial.baud`). The message and the line stay right.
fn parse_problem(text: &str, error: &toml::de::Error) -> String {
    let message = error.message().trim().replace('\n', "; ");
    let Some(span) = error.span() else {
        return message;
    };
    let at = span.start.min(text.len());
    let line_start = text[..at].rfind('\n').map_or(0, |end| end + 1);
    let line_number = text[..at].matches('\n').count() + 1;
    let line = text[line_start..].lines().next().unwrap_or("");
    let table = text[..line_start]
        .lines()
        .chain([line])
        .rev()
        .find_map(header);
    let mut path: Vec<String> = table.into_iter().collect();
    let line_key = line.split_once('=').map(|(key, _)| key.trim().to_string());
    let line_key = line_key.filter(|key| !key.is_empty() && !key.starts_with('['));
    let missing = message.strip_prefix("missing field `");
    let missing = missing.and_then(|rest| rest.strip_suffix('`'));
    match missing {
        // The place of a missing key is its table: a header, an inline table, or the top.
        Some(field) => {
            let place = &text[at..];
            if place.starts_with('{') {
                path.extend(line_key);
            } else if !place.starts_with('[') {
                path.clear();
            }
            path.push(field.to_string());
        }
        None => path.extend(line_key),
    }
    if path.is_empty() {
        format!("line {line_number}: {message}")
    } else {
        format!("{}: {message} (line {line_number})", path.join("."))
    }
}

/// The table of a header line, `[a.b]` or `[[a]]`; `None` for every other line.
fn header(line: &str) -> Option<String> {
    let line = line.split('#').next().unwrap_or("").trim();
    let inner = line
        .strip_prefix("[[")
        .and_then(|rest| rest.strip_suffix("]]"));
    let inner = inner.or_else(|| {
        line.strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
    });
    let bare = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ' ');
    let inner = inner.filter(|inner| !inner.trim().is_empty() && inner.chars().all(bare))?;
    Some(inner.replace(' ', ""))
}

/// A limit that passes its own check: finite and above 0. The checks against a limit skip one
/// that does not, whose own problem says enough.
fn usable(limit: f64) -> bool {
    limit.is_finite() && limit > 0.0
}

/// The quantity of the value `key`, whose limit it has: `voltage` for the voltage and OVP,
/// `current` for the current and OCP, `power` for the power and OPP.
fn quantity(key: &str) -> &'static str {
    match key {
        "voltage" | "ovp" => "voltage",
        "current" | "ocp" => "current",
        _ => "power",
    }
}

/// `limit` as the page shows a value of `scale` at that limit: rounded to the scale in `f32`, as
/// the engine writes it and reads it back, then written with `decimals` decimals.
fn shown(limit: f64, scale: u32, decimals: usize) -> String {
    let scale = scale as f32;
    let counts = (limit as f32 * scale).round();
    format!("{:.decimals$}", f64::from(counts / scale))
}

/// Lower-case letters and digits in parts joined by single `-`: `^[a-z0-9]+(-[a-z0-9]+)*$`.
fn is_kebab_case(id: &str) -> bool {
    id.split('-').all(|part| {
        let lower = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        !part.is_empty() && part.bytes().all(lower)
    })
}

/// A register a key of the file uses, for the check that no two keys share one.
struct Use {
    register: u32,
    /// The key path a problem about it starts with.
    path: String,
    /// The register as that problem names it.
    here: String,
    /// The key as another key's problem names it.
    name: String,
}

impl Use {
    fn plain(path: String, register: u32) -> Self {
        Self {
            register,
            here: format!("0x{register:04X}"),
            name: path.clone(),
            path,
        }
    }
}

/// What the checks found, one line each.
#[derive(Default)]
struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, path: &str, what: impl Display) {
        self.0.push(format!("{path}: {what}"));
    }

    fn within<T: PartialOrd + Display>(&mut self, path: &str, value: T, range: RangeInclusive<T>) {
        if !range.contains(&value) {
            let (low, high) = range.into_inner();
            self.add(path, format!("{value} is not in {low} to {high}"));
        }
    }

    fn text(&mut self, path: &str, value: &str, most: usize) {
        if !(1..=most).contains(&value.chars().count()) {
            self.add(path, format!("{value:?} is not 1 to {most} characters"));
        }
    }

    fn positive(&mut self, path: &str, value: f64) {
        if !usable(value) {
            self.add(path, format!("{value} is not a finite number above 0"));
        }
    }

    /// `value` from 0 to `limit`; nothing against a limit that failed its own check.
    fn amount(&mut self, path: &str, value: f64, limit: f64) {
        if usable(limit) && !(0.0..=limit).contains(&value) {
            self.add(path, format!("{value} is not from 0 to the limit {limit}"));
        }
    }

    fn scale(&mut self, path: &str, scale: u32) -> bool {
        let known = SCALES.contains(&scale);
        if !known {
            self.add(
                path,
                format!("{scale} is not one of 1, 10, 100, 1000, 10000"),
            );
        }
        known
    }

    fn check(&mut self, id: &str, file: &ProfileFile) {
        if file.format != FORMAT {
            self.add("format", format!("{} is not {FORMAT}", file.format));
        }
        if !is_kebab_case(&file.id) {
            let rule = "lower-case letters and digits in parts joined by single \"-\"";
            self.add("id", format!("{:?} is not kebab case: {rule}", file.id));
        }
        if file.id != id {
            self.add("id", format!("{:?} is not the file name {id:?}", file.id));
        }
        self.text("name", &file.name, 10);
        self.text("maker", &file.maker, 12);
        if !matches!(file.status.as_str(), "verified" | "experimental") {
            let what = format!("{:?} is not \"verified\" or \"experimental\"", file.status);
            self.add("status", what);
        }
        if file.protocol != "modbus-rtu" {
            self.add(
                "protocol",
                format!("{:?} is not \"modbus-rtu\"", file.protocol),
            );
        }
        self.text("transport", &file.transport, 60);
        if let Some(note) = &file.note {
            self.text("note", note, 80);
        }
        self.within("serial.baud", file.serial.baud, BAUD);
        self.within("serial.slave", file.serial.slave, SLAVE);
        self.within("serial.timeout_ms", file.serial.timeout_ms, TIMEOUT_MS);
        self.positive("limits.voltage", file.limits.voltage);
        self.positive("limits.current", file.limits.current);
        if let Some(power) = file.limits.power {
            self.positive("limits.power", power);
        }
        self.shown_limits(file);
        self.values(file);
        if let Some(protection) = &file.protection {
            let labels = protection.bits.len();
            if !(1..=MAX_BITS).contains(&labels) {
                self.add(
                    "protection.bits",
                    format!("{labels} labels, not 1 to {MAX_BITS}"),
                );
            }
            for label in &protection.bits {
                self.text("protection.bits", label, 8);
            }
        }
        if let Some(presets) = &file.presets {
            self.presets(presets, &file.limits);
        }
        if file.info.len() > MAX_INFO_ROWS {
            let rows = file.info.len();
            self.add("info", format!("{rows} rows, at most {MAX_INFO_ROWS}"));
        }
        let expects = file.info.iter().filter(|row| row.expect.is_some()).count();
        if expects > 1 {
            self.add("info", format!("{expects} rows have expect, at most one"));
        }
        for row in &file.info {
            self.text("info.label", &row.label, 14);
        }
        self.registers(file);
        self.demo(file);
    }

    /// That the page can show the limits, one problem each: the voltage and the current below
    /// 100, also as the memory tiles show them, rounded to the scale of the presets and written
    /// with two and three decimals; and each limit in at most `FIELD_CHARACTERS` as each of its
    /// set fields shows it, rounded to the field's scale and written with its decimals.
    fn shown_limits(&mut self, file: &ProfileFile) {
        let presets = file.presets.as_ref();
        let tiles = [
            ("voltage", 2, presets.map(|presets| presets.voltage.scale)),
            ("current", 3, presets.map(|presets| presets.current.scale)),
        ];
        let mut refused = Vec::new();
        for (key, decimals, scale) in tiles {
            let limit = file.limits.of(key);
            if !usable(limit) {
                continue;
            }
            let path = format!("limits.{key}");
            if limit >= LIMIT_BELOW {
                let what = format!("{limit} is not below {LIMIT_BELOW}");
                self.add(&path, format!("{what}: {TWO_DIGITS}"));
                refused.push(key);
                continue;
            }
            let Some(scale) = scale.filter(|scale| SCALES.contains(scale)) else {
                continue;
            };
            let text = shown(limit, scale, decimals);
            if text.parse::<f64>().is_ok_and(|shown| shown >= LIMIT_BELOW) {
                let what = format!("{limit} shows as {text} at the scale {scale} of presets.{key}");
                self.add(
                    &path,
                    format!("{what}, not below {LIMIT_BELOW}: {TWO_DIGITS}"),
                );
                refused.push(key);
            }
        }
        for (key, value) in file.set.values() {
            let Some(scale) = value.map(|value| value.scale) else {
                continue;
            };
            let (of, limit) = (quantity(key), file.limits.of(key));
            if !SCALES.contains(&scale) || !usable(limit) || refused.contains(&of) {
                continue;
            }
            let text = shown(limit, scale, scale.ilog10() as usize);
            let count = text.chars().count();
            if count > FIELD_CHARACTERS {
                let default = match (of, file.limits.power) {
                    ("power", None) => " (voltage times current)",
                    _ => "",
                };
                let what =
                    format!("{limit}{default} shows as {text} at the scale {scale} of set.{key}");
                let most = format!("the page's value slots show at most {FIELD_CHARACTERS}");
                self.add(
                    &format!("limits.{of}"),
                    format!("{what}, {count} characters: {most}"),
                );
                refused.push(of);
            }
        }
    }

    /// The scale and words of every value and set value (a set value one word), that its limit
    /// times its scale fits its words, and the step of every set value.
    fn values(&mut self, file: &ProfileFile) {
        let measured = file.measured.values().into_iter();
        let measured = measured.filter_map(|(key, value)| {
            value.map(|value| {
                (
                    format!("measured.{key}"),
                    key,
                    value.scale,
                    value.words,
                    None,
                )
            })
        });
        let set = file.set.values().into_iter().filter_map(|(key, value)| {
            value.map(|value| {
                (
                    format!("set.{key}"),
                    key,
                    value.scale,
                    value.words,
                    Some(value),
                )
            })
        });
        for (path, key, scale, words, set_value) in measured.chain(set) {
            let limit = file.limits.of(key);
            let scale_known = self.scale(&format!("{path}.scale"), scale);
            if !matches!(words, 1 | 2) {
                self.add(&format!("{path}.words"), format!("{words} is not 1 or 2"));
            } else if words == 2 && set_value.is_some() {
                // Format 1 writes a register at a time: two writes would leave the supply between
                // them with a mix of the old and the new value.
                let why = "a set value in two registers would be written in two requests, and \
                           between them the supply would hold a mix of the old and the new value";
                self.add(&format!("{path}.words"), format!("2 is not 1: {why}"));
            } else if scale_known && usable(limit) {
                let (most, holds) = match words {
                    1 => (f64::from(u16::MAX), "one register (65535)"),
                    _ => (f64::from(u32::MAX), "two registers (4294967295)"),
                };
                if (limit * f64::from(scale)).round() > most {
                    let what = format!("the limit {limit} times the scale {scale} does not fit");
                    self.add(&path, format!("{what} {holds}"));
                }
            }
            let Some(set_value) = set_value.filter(|_| scale_known && usable(limit)) else {
                continue;
            };
            let step = set_value.step();
            let least = 1.0 / f64::from(scale);
            if !(step.is_finite() && (least..=limit).contains(&step)) {
                let step = match set_value.step {
                    Some(_) => format!("{step}"),
                    None => format!("{step} (the default, 10 / scale)"),
                };
                let range = format!("from 1 / scale ({least}) to the limit ({limit})");
                self.add(&format!("{path}.step"), format!("{step} is not {range}"));
            }
        }
    }

    /// The slots, and that each preset's limit times its scale fits the one register a store
    /// writes.
    fn presets(&mut self, presets: &Presets, limits: &Limits) {
        self.within("presets.count", presets.count, 1..=MAX_SLOTS);
        let stride = presets.stride;
        let (voltage, current) = (presets.voltage.offset, presets.current.offset);
        if voltage == current {
            self.add(
                "presets.current.offset",
                format!("{current} is also presets.voltage.offset"),
            );
        }
        let least = u32::from(voltage.abs_diff(current)) + 1;
        if u32::from(stride) < least {
            let what = format!("{stride} is less than the span of the offsets plus one ({least})");
            self.add("presets.stride", what);
        }
        if least > MAX_READ {
            let what = format!("the two offsets span {least} registers, at most {MAX_READ}");
            self.add(
                "presets.current.offset",
                format!("{what}: a slot is read in one request"),
            );
        }
        for (key, value) in [("voltage", &presets.voltage), ("current", &presets.current)] {
            if value.offset >= stride {
                let what = format!("{} is not below the stride {stride}", value.offset);
                self.add(&format!("presets.{key}.offset"), what);
            }
            let path = format!("presets.{key}.scale");
            let (scale, limit) = (value.scale, limits.of(key));
            if self.scale(&path, scale)
                && usable(limit)
                && (limit * f64::from(scale)).round() > f64::from(u16::MAX)
            {
                let what = format!("the limit {limit} times the scale {scale} does not fit");
                self.add(&path, format!("{what} one register (65535)"));
            }
        }
        if (1..=MAX_SLOTS).contains(&presets.count) {
            let slots = u32::try_from(presets.count - 1).unwrap_or(0);
            let last = u32::from(presets.base)
                + slots * u32::from(stride)
                + u32::from(voltage.max(current));
            if last > u32::from(u16::MAX) {
                self.add(
                    "presets.base",
                    format!("the last slot reaches 0x{last:X}, above 0xFFFF"),
                );
            }
        }
    }

    /// No two keys share a register.
    fn registers(&mut self, file: &ProfileFile) {
        let mut uses = vec![Use::plain(
            "output.register".to_string(),
            u32::from(file.output.register),
        )];
        let measured = file.measured.values().into_iter();
        let measured = measured.filter_map(|(key, value)| {
            value.map(|value| (format!("measured.{key}"), value.register, value.words))
        });
        let set = file.set.values().into_iter().filter_map(|(key, value)| {
            value.map(|value| (format!("set.{key}"), value.register, value.words))
        });
        for (path, register, words) in measured.chain(set) {
            let register = u32::from(register);
            uses.push(Use::plain(format!("{path}.register"), register));
            if words == 2 {
                let second = register + 1;
                if second > u32::from(u16::MAX) {
                    let what = "its second word is above 0xFFFF";
                    self.add(&format!("{path}.register"), what);
                }
                uses.push(Use {
                    register: second,
                    path: format!("{path}.register"),
                    here: format!("its second word 0x{second:04X}"),
                    name: format!("the second word of {path}"),
                });
            }
        }
        if let Some(protection) = &file.protection {
            let register = u32::from(protection.register);
            uses.push(Use::plain("protection.register".to_string(), register));
        }
        if let Some(presets) = file.presets.as_ref().filter(|p| p.count <= MAX_SLOTS) {
            for slot in 0..presets.count {
                let start = u32::from(presets.base)
                    + u32::try_from(slot).unwrap_or(0) * u32::from(presets.stride);
                for (key, value) in [("voltage", &presets.voltage), ("current", &presets.current)] {
                    let register = start + u32::from(value.offset);
                    let number = slot + 1;
                    uses.push(Use {
                        register,
                        path: format!("presets.{key}"),
                        here: format!("0x{register:04X} of slot {number}"),
                        name: format!("presets.{key} of slot {number}"),
                    });
                }
            }
        }
        if let Some(buzzer) = &file.buzzer {
            let register = u32::from(buzzer.register);
            uses.push(Use::plain("buzzer.register".to_string(), register));
        }
        for (index, row) in file.info.iter().enumerate() {
            let register = u32::from(row.register);
            let number = index + 1;
            uses.push(Use {
                register,
                path: "info.register".to_string(),
                here: format!("0x{register:04X} of row {number}"),
                name: format!("info.register of row {number}"),
            });
        }
        let mut first: BTreeMap<u32, usize> = BTreeMap::new();
        for (index, register_use) in uses.iter().enumerate() {
            match first.get(&register_use.register) {
                Some(&earlier) => {
                    let what = format!("{} is also {}", register_use.here, uses[earlier].name);
                    self.add(&register_use.path, what);
                }
                None => {
                    first.insert(register_use.register, index);
                }
            }
        }
    }

    fn demo(&mut self, file: &ProfileFile) {
        let demo = &file.demo;
        let limits = &file.limits;
        for (key, port) in [("port", &demo.port), ("wide_port", &demo.wide_port)] {
            if let Some(port) = port {
                self.text(&format!("demo.{key}"), port, 40);
            }
        }
        let measured = [
            ("voltage", demo.measured.voltage),
            ("current", demo.measured.current),
            ("power", demo.measured.power),
        ];
        for (key, value) in measured {
            if let Some(value) = value {
                self.amount(&format!("demo.measured.{key}"), value, limits.of(key));
            }
        }
        let set = file.set.values();
        for ((key, value), (_, has)) in demo.set.values().into_iter().zip(set) {
            let path = format!("demo.set.{key}");
            match (value, has) {
                (Some(_), None) => self.add(&path, format!("the profile has no set.{key}")),
                (Some(value), Some(_)) => self.amount(&path, value, limits.of(key)),
                (None, _) => {}
            }
        }
        if let Some(presets) = &demo.presets {
            let slots = file.presets.as_ref().map_or(0, |presets| presets.count);
            if presets.len() != slots {
                self.add(
                    "demo.presets",
                    format!("{} given for {slots} slots", presets.len()),
                );
            }
            for (index, preset) in presets.iter().enumerate() {
                let number = index + 1;
                let [voltage, current] = preset.as_slice() else {
                    let what = format!("slot {number} is not [voltage, current]");
                    self.add("demo.presets", what);
                    continue;
                };
                for (key, value, limit) in [
                    ("voltage", *voltage, limits.voltage),
                    ("current", *current, limits.current),
                ] {
                    if usable(limit) && !(0.0..=limit).contains(&value) {
                        let what = format!("the {key} {value} of slot {number}");
                        self.add(
                            "demo.presets",
                            format!("{what} is not from 0 to the limit {limit}"),
                        );
                    }
                }
            }
        }
        let rows = file.info.len();
        if let Some(info) = demo.info.as_ref().filter(|info| info.len() != rows) {
            let what = format!("{} given for {rows} info rows", info.len());
            self.add("demo.info", what);
        }
        if let Some(trend) = &demo.trend {
            if !(trend.at > 0.0 && trend.at < 1.0) {
                self.add(
                    "demo.trend.at",
                    format!("{} is not above 0 and below 1", trend.at),
                );
            }
            self.amount(
                "demo.trend.current_before",
                trend.current_before,
                limits.current,
            );
        }
    }
}
