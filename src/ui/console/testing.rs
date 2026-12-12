#![allow(dead_code)]
//! Test only: the new interface without a window. `Bench` runs the whole app
//! on the oscilloscope page, a supply page, the meter page or the multimeter
//! page, `Stage` a single control or two; both are
//! driven through `Driver`. A tool box: not every helper is used by every
//! test.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use crossbeam_channel::{Receiver, Sender};
use eframe::App as _;
use eframe::egui::{
    self, Color32, Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Vec2,
};

use crate::app::capture::{DemoState, DemoVariant};
use crate::app::instrument::Shell;
use crate::app::{BenchControlApp, DevOptions, starter_devices};
use crate::core::types::{AppTab, ConnectionState};
use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event, Fnb58RuntimeHandle};
use crate::devices::rigol::runtime::{RigolCommand, RigolEvent, RigolRuntimeHandle};
use crate::devices::rigol_dm858::runtime::{self as multimeter, MultimeterHandle};
use crate::devices::{
    DeviceEntry, Kind, STARTER, Source, Status, SupplyEntry, devices, find, profile_entry,
};
use crate::kinds::supply::demo::{SupplyDemo, history};
use crate::kinds::supply::profile::Profile;
use crate::kinds::supply::profile::engine::decode;
use crate::kinds::supply::profile::tests::{ACME_PS0305, ACME_PS3005, ACME_PS6010};
use crate::kinds::supply::sequence::RunCommand;
use crate::kinds::supply::worker::{SupplyCommand, SupplyEvent, SupplyHandle};
use crate::kinds::supply::{
    ConnectionValues, FieldFormat, InfoRow, Limits, Param, ParamKind, SettingKind, SettingSpec,
    SettingValue, SupplyData, SupplyDriver, SupplyError, SupplyField, SupplyInfo, Totals, Write,
};
use crate::ui::console::controls::{self, id};
use crate::ui::console::meter::instrument::MeterInstrument;
use crate::ui::console::multimeter::instrument::MultimeterInstrument;
use crate::ui::console::scope::instrument::ScopeInstrument;
use crate::ui::console::supply::instrument::{Control, SupplyInstrument};
use crate::ui::console::supply::values::{StepSize, same, stepped};
use crate::ui::console::theme;

/// Length of a frame unless a helper says otherwise.
pub(crate) const FRAME_DT: f64 = 1.0 / 60.0;

/// Frame length while a button is held.
const HOLD_DT: f64 = 0.05;

/// What a test drives: an egui context and a way to run one frame of it.
pub(crate) trait Driver {
    fn ctx(&self) -> &egui::Context;

    /// One frame with `events`; egui's clock advances by `dt` seconds.
    fn step(&mut self, events: Vec<Event>, dt: f64);

    fn frame(&mut self) {
        self.step(vec![], FRAME_DT);
    }

    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.frame();
        }
    }

    /// Whether the control called `name` was drawn in the last frame.
    fn shown(&self, name: &str) -> bool {
        last_frame(self.ctx(), id(name)).is_some()
    }

    /// Where the control called `name` was drawn in the last frame.
    fn rect(&self, name: &str) -> Rect {
        match last_frame(self.ctx(), id(name)) {
            Some(rect) => rect,
            None => panic!("{name} was not drawn"),
        }
    }

    /// Where the part `part` of the control called `name` was drawn.
    fn part(&self, name: &str, part: &str) -> Rect {
        match last_frame(self.ctx(), id(name).with(part)) {
            Some(rect) => rect,
            None => panic!("{name} {part} was not drawn"),
        }
    }

    /// Where the segment, tab or menu row `index` of `name` was drawn.
    fn item(&self, name: &str, index: usize) -> Rect {
        match last_frame(self.ctx(), id(name).with(index)) {
            Some(rect) => rect,
            None => panic!("{name} {index} was not drawn"),
        }
    }

    /// The pointer moves to `pos` in one frame, presses in the next and
    /// releases in the one after, as a hand does: egui resolves a press
    /// against the widgets of the frame before it, so the press finds what
    /// the move frame drew. Clicks 0.05 s apart count as double and triple
    /// clicks in egui; each still reports `clicked()`, so controls react to
    /// `clicked()` only.
    fn click_button(&mut self, pos: Pos2, button: PointerButton) {
        self.step(vec![Event::PointerMoved(pos)], FRAME_DT);
        self.step(vec![pointer_button(pos, button, true)], FRAME_DT);
        self.step(vec![pointer_button(pos, button, false)], FRAME_DT);
    }

    fn click_at(&mut self, pos: Pos2) {
        self.click_button(pos, PointerButton::Primary);
    }

    fn click(&mut self, name: &str) {
        let pos = self.rect(name).center();
        self.click_at(pos);
    }

    fn click_part(&mut self, name: &str, part: &str) {
        let pos = self.part(name, part).center();
        self.click_at(pos);
    }

    fn click_item(&mut self, name: &str, index: usize) {
        let pos = self.item(name, index).center();
        self.click_at(pos);
    }

    /// Open the dropdown `name` and click its row `row`. The popup appears
    /// in the release frame of the click, where one that opens upwards is
    /// not in its place yet; the frame after that has it in place.
    fn pick(&mut self, name: &str, row: usize) {
        self.click(name);
        self.frame();
        self.click_item(name, row);
    }

    /// Click the field `name`, type `text` and press Enter.
    fn type_into(&mut self, name: &str, text: &str) {
        self.click(name);
        self.frame();
        self.step(vec![Event::Text(text.to_string())], FRAME_DT);
        self.key(Key::Enter);
    }

    fn key(&mut self, key: Key) {
        self.step(vec![key_event(key, true)], FRAME_DT);
    }

    fn wheel(&mut self, pos: Pos2, delta: Vec2, modifiers: Modifiers) {
        self.step(vec![Event::PointerMoved(pos)], FRAME_DT);
        self.frame();
        self.step(
            vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta,
                modifiers,
            }],
            FRAME_DT,
        );
    }

    fn drag(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        self.step(
            vec![
                Event::PointerMoved(from),
                pointer_button(from, button, true),
            ],
            FRAME_DT,
        );
        self.step(vec![Event::PointerMoved(from.lerp(to, 0.5))], FRAME_DT);
        self.step(vec![Event::PointerMoved(to)], FRAME_DT);
        self.step(vec![pointer_button(to, button, false)], FRAME_DT);
    }

    /// Hold the primary button at `pos` for `seconds`.
    fn hold(&mut self, pos: Pos2, seconds: f64) {
        let button = PointerButton::Primary;
        self.step(
            vec![Event::PointerMoved(pos), pointer_button(pos, button, true)],
            FRAME_DT,
        );
        let mut held = 0.0;
        while held < seconds - 1e-9 {
            self.step(vec![], HOLD_DT);
            held += HOLD_DT;
        }
        self.step(vec![pointer_button(pos, button, false)], FRAME_DT);
    }
}

/// Where the widget `id` sat in the frame that just ran, if it was drawn.
/// Not `Context::read_response`: between frames egui's `this_pass` holds
/// the frame before last, and `read_response` looks there first.
fn last_frame(ctx: &egui::Context, id: egui::Id) -> Option<Rect> {
    ctx.viewport(|viewport| viewport.prev_pass.widgets.get(id).map(|widget| widget.rect))
}

fn pointer_button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

/// A press or a release of `key`, no repeat, no modifier.
pub(crate) fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// One press of Tab, its release and two frames: 4 frames of bench time.
pub(crate) fn tab(driver: &mut impl Driver) {
    driver.step(vec![key_event(Key::Tab, true)], FRAME_DT);
    driver.step(vec![key_event(Key::Tab, false)], FRAME_DT);
    driver.frames(2);
}

/// The widget that has the keyboard focus.
pub(crate) fn focused(driver: &impl Driver) -> Option<egui::Id> {
    driver.ctx().memory(|memory| memory.focused())
}

/// One frame's input for a window of `size` points on a display with
/// `scale` native pixels per point, with `modifiers` held.
fn raw_input(
    size: Vec2,
    scale: f32,
    clock: f64,
    modifiers: Modifiers,
    events: Vec<Event>,
) -> RawInput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        time: Some(clock),
        modifiers,
        events,
        ..Default::default()
    };
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(scale);
    input
}

/// The display scales (native pixels per point) the fit tests run at: a
/// plain display, the scale with the widest text measured, and a Retina
/// one. Text is wider in points at 1.5 and 2 than at 1.
pub(crate) const SCALES: [f32; 3] = [1.0, 1.5, 2.0];

/// The page sizes in points the fit tests of the supply pages run at: the
/// smallest page, two common ones, and a full HD screen.
pub(crate) const SIZES: [[f32; 2]; 4] = [
    [1200.0, 740.0],
    [1280.0, 800.0],
    [1440.0, 900.0],
    [1920.0, 1080.0],
];

/// The device id of the HM310T.
pub(crate) const HM: &str = "hanmatek-hm310t";
/// The device id of the IPS3608.
pub(crate) const IPS: &str = "fnirsi-ips3608";
/// The maintainer's two supplies: the tests whose expectations differ per device run over these.
pub(crate) const REAL_SUPPLIES: [&str; 2] = [HM, IPS];

/// The supply `id` of the device list or of the test profiles.
pub(crate) fn supply_entry(id: &str) -> &'static SupplyEntry {
    let supply = bench_device(id).and_then(|entry| entry.kind.supply());
    supply.unwrap_or_else(|| panic!("{id} is no supply of the list or the test profiles"))
}

/// The profile the device list runs the HM310T from.
pub(crate) fn hm_profile() -> &'static Profile {
    match supply_entry(HM).source {
        Source::Profile(profile) => profile,
        source => panic!("{HM} runs from no profile: {source:?}"),
    }
}

/// What a read of the HM310T gives with its output on and `trips` in its protection register,
/// every other register at 0.
pub(crate) fn hm_read_with_trips(trips: u16) -> SupplyData {
    let profile = hm_profile();
    let file = &profile.file;
    let protection = file.protection.as_ref().expect("the HM310T has trips");
    let registers = [(file.output.register, 1), (protection.register, trips)];
    decode(profile, &registers.into_iter().collect())
}

/// The device id of the oscilloscope.
const SCOPE: &str = "rigol-dho924s";
/// The device id of the FNB58.
const METER: &str = "fnirsi-fnb58";
/// The device id of the DM858, the multimeter.
const MULTIMETER: &str = "rigol-dm858";

/// Every supply of the device list and the test profiles, in the order of the ids: the tests of a
/// property every supply has run over these. The test profiles take them through a supply that
/// lacks every part a supply may lack and starts locked, one that has every part, and one with
/// slots and an OCP but no OVP or OPP, a small voltage limit and its OCP at its limit, in every
/// test run, whatever supplies the list has.
pub(crate) fn supply_ids() -> Vec<&'static str> {
    let listed = devices()
        .iter()
        .filter(|entry| entry.kind.supply().is_some());
    let mut ids: Vec<&str> = listed
        .chain(test_profiles())
        .map(|entry| entry.id)
        .collect();
    ids.sort_unstable();
    ids
}

/// The three test profiles, outside the device list: the bare `acme-ps3005` (`TEST_PROFILE`), the
/// full `acme-ps6010` (`TEST_FULL_PROFILE`) and the partial `acme-ps0305`
/// (`TEST_PARTIAL_PROFILE`).
pub(crate) fn test_profiles() -> [&'static DeviceEntry; 3] {
    [&*TEST_PROFILE, &*TEST_FULL_PROFILE, &*TEST_PARTIAL_PROFILE]
}

/// The device `id` of the list, or the test profile `id`: what the benches open by id.
pub(crate) fn bench_device(id: &str) -> Option<&'static DeviceEntry> {
    let mut profiles = test_profiles().into_iter();
    find(id).or_else(|| profiles.find(|entry| entry.id == id))
}

/// Every supply of `supply_ids()` but `id` that `Bench::supply(id)` makes active: those to which
/// nothing may go when `id` is used. A supply of the list that is not active there has no
/// instrument in that bench.
pub(crate) fn others(id: &str) -> Vec<&'static str> {
    let active = starter_and(id);
    let mut others = supply_ids();
    others.retain(|other| *other != id && active.iter().any(|entry| entry.id == *other));
    others
}

/// `steps` (1 up, -1 down) if a step that way changes the value of `field` that the supply `inst`
/// reports, else `-steps`: a step away from the limit or the zero it sits at. The tests of every
/// supply step this way: a profile without demo values puts its protection values at their limits.
pub(crate) fn toward_room(inst: &SupplyInstrument, field: SupplyField, steps: i32) -> i32 {
    let data = inst.data.as_ref();
    let reported = data.unwrap_or_else(|| panic!("{} has no data", inst.entry.id));
    let (reported, spec) = (reported.value(field), inst.spec(field));
    let next = stepped(reported, steps, StepSize::Normal, &spec);
    if same(next, reported, &spec) {
        -steps
    } else {
        steps
    }
}

/// `wanted` where the supply `inst` takes it for `field` and it is not the value the supply
/// reports; else one step from that value (`toward_room`). The tests of every supply send their
/// values through this: a profile's limit may be below them.
pub(crate) fn fitting(inst: &SupplyInstrument, field: SupplyField, wanted: f64) -> f64 {
    let data = inst.data.as_ref();
    let reported = data.unwrap_or_else(|| panic!("{} has no data", inst.entry.id));
    let (reported, spec) = (reported.value(field), inst.spec(field));
    if wanted <= spec.max && !same(wanted, reported, &spec) {
        return wanted;
    }
    let steps = toward_room(inst, field, 1);
    stepped(reported, steps, StepSize::Normal, &spec)
}

/// What `Bench::sent_to` shows for a write of `value` to `field`: "SetVoltage(3.3)".
pub(crate) fn set_text(field: SupplyField, value: f64) -> String {
    supply_text(SupplyCommand::Write(Write::Set(field, value)))
}

/// A made-up supply for the page tests, outside the device list (so the scans for the names of
/// the list's devices leave it alone): no port, one number, one protection row, two device rows
/// (the first one cut), a setting of each kind (`TEST_SETTINGS`), three slots, totals and a
/// buzzer, no regulation mode, a note, and limits it reports. `Bench::with_extra` puts it after
/// the starter devices.
pub(crate) static TEST_PSU: DeviceEntry = DeviceEntry {
    id: "test-psu",
    name: "TEST",
    maker: "Test",
    kind: Kind::Supply(SupplyEntry {
        info: &TEST_INFO,
        source: Source::Driver {
            connect: test_connect,
            demo: test_demo,
            revision: 1,
        },
    }),
    transport: "none",
    status: Status::Simulated,
    legacy: None,
};

const fn format(resolution: f64, step: f64, decimals: usize) -> FieldFormat {
    FieldFormat {
        resolution,
        step,
        decimals,
    }
}

static TEST_INFO: SupplyInfo = SupplyInfo {
    limits: Limits {
        voltage: 20.0,
        current: 5.0,
        power: 100.0,
        ovp: None,
    },
    limits_reported: true,
    fields: [
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.1, 0.5, 1),
        format(0.01, 0.1, 2),
        format(0.5, 5.0, 1),
    ],
    missing: &[],
    readout_decimals: [1, 2, 2],
    slots: 3,
    has_regulation: false,
    has_totals: true,
    has_buzzer: true,
    has_trips: true,
    protection_rows: &["OTP"],
    device_rows: &[
        InfoRow {
            label: "Model",
            cut: true,
        },
        InfoRow {
            label: "Firmware",
            cut: false,
        },
    ],
    settings: &TEST_SETTINGS,
    connection: &[Param {
        key: "unit",
        label: "Unit",
        kind: ParamKind::Number {
            default: 1,
            min: 1,
            max: 9,
            speed: 1.0,
            suffix: "",
        },
        beside: false,
    }],
    usb_ids: None,
    connection_hint: None,
    note: Some("TEST: the protection values are made up"),
};

/// The settings of the made-up supply, in their order: a number in V from 1 to 20 whose maximum
/// the supply reports lower (15 V in the demo), a number in degree C from 30 to 90, a level up
/// to 10 and a toggle.
pub(crate) static TEST_SETTINGS: [SettingSpec; 4] = [
    SettingSpec {
        key: "lvp",
        label: "LVP",
        kind: SettingKind::Number {
            unit: "V",
            decimals: 2,
            step: 0.1,
            min: 1.0,
            max: 20.0,
        },
    },
    SettingSpec {
        key: "alarm",
        label: "Alarm at",
        kind: SettingKind::Number {
            unit: "\u{00B0}C",
            decimals: 0,
            step: 1.0,
            min: 30.0,
            max: 90.0,
        },
    },
    SettingSpec {
        key: "brightness",
        label: "Brightness",
        kind: SettingKind::Level { max: 10 },
    },
    SettingSpec {
        key: "metering",
        label: "Metering",
        kind: SettingKind::Toggle,
    },
];

/// A value of a setting of the made-up supply.
const fn setting(value: f64, max: Option<f64>) -> SettingValue {
    SettingValue { value, max }
}

/// The test bench never connects a supply: it gives every one a probe.
fn test_connect(_: &ConnectionValues) -> Result<Box<dyn SupplyDriver>, SupplyError> {
    Err(SupplyError("the test supply has no driver".to_string()))
}

/// 5 V at 0.25 A with the output on, the settings at 3.3 V (of at most 15 V), 60 degree C,
/// level 7 and on; everything at its limit in the wide state, the toggle off.
fn test_demo() -> SupplyDemo {
    let data = SupplyData {
        output_on: true,
        voltage: 5.0,
        current: 0.25,
        power: 1.25,
        values: [5.0, 1.0, 6.0, 1.5, 50.0],
        presets: vec![(3.3, 0.5), (5.0, 1.0), (12.0, 2.0)],
        trips: Vec::new(),
        regulation: None,
        limits: TEST_INFO.limits,
        totals: Some(Totals {
            energy_wh: 1.5,
            charge_ah: 0.3,
        }),
        buzzer: Some(true),
        protection_values: vec!["70 \u{00B0}C".to_string()],
        device_values: vec!["TEST-1 rev B".to_string(), "1.0".to_string()],
        settings: vec![
            setting(3.3, Some(15.0)),
            setting(60.0, None),
            setting(7.0, None),
            setting(1.0, None),
        ],
    };
    let wide = SupplyData {
        voltage: 20.0,
        current: 5.0,
        power: 100.0,
        values: [20.0, 5.0, 20.0, 5.0, 100.0],
        presets: vec![(20.0, 5.0); 3],
        totals: Some(Totals {
            energy_wh: 99_999.9,
            charge_ah: 9_999.99,
        }),
        protection_values: vec!["105 \u{00B0}C".to_string()],
        device_values: vec![
            "TEST-1 rev B with a name longer than its row".to_string(),
            "10.20.300".to_string(),
        ],
        settings: vec![
            setting(20.0, None),
            setting(90.0, None),
            setting(10.0, None),
            setting(0.0, None),
        ],
        ..data.clone()
    };
    SupplyDemo {
        port: "",
        wide_port: "",
        data,
        wide,
        trip: vec!["OVP".to_string(), "OTP".to_string()],
        mixed: None,
        history: history(|share, _| (5.0, 0.25 + 0.1 * share)),
    }
}

/// A made-up supply that lacks what a supply may lack, outside the device list: no OVP and no
/// OPP, no memory slots, no protection trips and no buzzer; one device row. It has the HM310T's
/// connection and no protection rows, so its side column lines up with the HM310T's row by row.
pub(crate) static TEST_BARE: DeviceEntry = DeviceEntry {
    id: "test-bare",
    name: "BARE",
    maker: "Test",
    kind: Kind::Supply(SupplyEntry {
        info: &BARE_INFO,
        source: Source::Driver {
            connect: test_connect,
            demo: bare_demo,
            revision: 1,
        },
    }),
    transport: "none",
    status: Status::Simulated,
    legacy: None,
};

static BARE_INFO: SupplyInfo = SupplyInfo {
    limits: Limits {
        voltage: 30.0,
        current: 5.0,
        power: 150.0,
        ovp: None,
    },
    limits_reported: false,
    fields: [
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.01, 0.1, 2),
        format(0.001, 0.01, 3),
        format(0.1, 1.0, 1),
    ],
    missing: &[SupplyField::Ovp, SupplyField::Opp],
    readout_decimals: [2, 3, 2],
    slots: 0,
    has_regulation: false,
    has_totals: false,
    has_buzzer: false,
    has_trips: false,
    protection_rows: &[],
    device_rows: &[InfoRow {
        label: "Model",
        cut: false,
    }],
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
    note: None,
};

const fn number(default: u64, min: u64, max: u64, speed: f64, suffix: &'static str) -> ParamKind {
    ParamKind::Number {
        default,
        min,
        max,
        speed,
        suffix,
    }
}

/// 12 V at 0.5 A with the output on; no presets, no trips, no buzzer, and nothing for the OVP and
/// the OPP it lacks.
fn bare_demo() -> SupplyDemo {
    let data = SupplyData {
        output_on: true,
        voltage: 12.0,
        current: 0.5,
        power: 6.0,
        values: [12.0, 1.0, 0.0, 1.5, 0.0],
        presets: Vec::new(),
        trips: Vec::new(),
        regulation: None,
        limits: BARE_INFO.limits,
        totals: None,
        buzzer: None,
        protection_values: Vec::new(),
        device_values: vec!["BARE-1".to_string()],
        settings: Vec::new(),
    };
    let wide = data.clone();
    SupplyDemo {
        port: "/dev/cu.bare",
        wide_port: "/dev/cu.bare",
        data,
        wide,
        trip: Vec::new(),
        mixed: None,
        history: history(|share, _| (12.0, 0.5 + 0.1 * share)),
    }
}

/// The made-up supply of the profile with only what the format requires, outside the device
/// list: run from its profile, `experimental`, without OVP, OCP and OPP, slots, trips, buzzer and
/// Device rows; its demo comes from the defaults of the format.
pub(crate) static TEST_PROFILE: LazyLock<DeviceEntry> = LazyLock::new(|| {
    let profile = Profile::load("acme-ps3005", ACME_PS3005);
    let profile = profile.unwrap_or_else(|problems| panic!("{problems:#?}"));
    profile_entry(profile, None)
});

/// The made-up supply of the profile that uses every key of the format, outside the device list:
/// run from its profile, `verified`, with OVP, OCP and OPP, four slots, three protection bits, a
/// buzzer and two Device rows; its demo comes from its `[demo]`.
pub(crate) static TEST_FULL_PROFILE: LazyLock<DeviceEntry> = LazyLock::new(|| {
    let profile = Profile::load("acme-ps6010", ACME_PS6010);
    let profile = profile.unwrap_or_else(|problems| panic!("{problems:#?}"));
    profile_entry(profile, None)
});

/// The made-up supply of the profile with two slots and an OCP, outside the device list: run from
/// its profile, `verified`, with a 3 V limit, without OVP, OPP and buzzer, with two protection bits,
/// one Device row and a note; its demo comes from the defaults of the format, which put its OCP
/// at its limit.
pub(crate) static TEST_PARTIAL_PROFILE: LazyLock<DeviceEntry> = LazyLock::new(|| {
    let profile = Profile::load("acme-ps0305", ACME_PS0305);
    let profile = profile.unwrap_or_else(|problems| panic!("{problems:#?}"));
    profile_entry(profile, None)
});

/// A made-up device `id` outside the list, for `SIX_DEVICES`.
const fn made_up(id: &'static str) -> DeviceEntry {
    DeviceEntry {
        id,
        name: "MADE-UP",
        maker: "Test",
        kind: Kind::Meter,
        transport: "none",
        status: Status::Verified,
        legacy: None,
    }
}

/// Six made-up devices outside the list, one more than the tab bar takes: the list has fewer.
pub(crate) static SIX_DEVICES: [DeviceEntry; 6] = [
    made_up("made-up-1"),
    made_up("made-up-2"),
    made_up("made-up-3"),
    made_up("made-up-4"),
    made_up("made-up-5"),
    made_up("made-up-6"),
];

/// The tab of the supply `id`, of the list or a test profile; panics "unknown supply <id>" for an
/// id that names no supply.
fn supply_tab(id: &str) -> AppTab {
    match bench_device(id) {
        Some(entry) if entry.kind.supply().is_some() => AppTab::Device(entry.id),
        _ => panic!("unknown supply {id}"),
    }
}

/// The starter devices and the device `id` (`bench_device`), last if the starter list does not
/// have it.
fn starter_and(id: &str) -> Vec<&'static DeviceEntry> {
    let mut devices = starter_devices();
    if !devices.iter().any(|entry| entry.id == id) {
        devices.extend(bench_device(id));
    }
    devices
}

/// What the bench keeps of the handle it gave the app for one instrument: the commands the app
/// sent to it and, for a supply, the way in for events as if its worker sent them.
enum Probe {
    Rigol {
        commands: Receiver<RigolCommand>,
    },
    Supply {
        commands: Receiver<SupplyCommand>,
        events: Sender<SupplyEvent>,
    },
    Fnb58 {
        commands: Receiver<Fnb58Command>,
    },
    Multimeter {
        commands: Receiver<multimeter::Command>,
    },
}

/// The whole app, headless: demo mode, the interface on one page, `states`
/// applied, and for every active device a handle that records commands and has
/// no worker. Every frame runs `BenchControlApp::update`.
pub(crate) struct Bench {
    pub app: BenchControlApp,
    /// Events delivered here reach the app as if the oscilloscope's worker sent them; nobody
    /// while the scope is not active.
    pub scope_events: Sender<RigolEvent>,
    /// Events delivered here reach the app as if the FNB58's worker sent them; nobody while the
    /// meter is not active.
    pub meter_events: Sender<Fnb58Event>,
    /// Events delivered here reach the app as if the multimeter's worker sent them; nobody while
    /// the multimeter is not active.
    pub multimeter_events: Sender<multimeter::Event>,
    ctx: egui::Context,
    frame: eframe::Frame,
    /// The probe of every instrument, by device id.
    probes: Vec<(&'static str, Probe)>,
    size: Vec2,
    /// Native pixels per point of the display.
    scale: f32,
    /// Modifier keys held in every frame.
    modifiers: Modifiers,
    clock: f64,
    /// The texts painted in the last frame, each with the rect of its galley.
    painted: Vec<(String, Rect)>,
    /// The circles painted in the last frame, each with its center and its fill.
    circles: Vec<(Pos2, Color32)>,
    /// The commands the frames sent to the root viewport since the last
    /// `viewport_commands`.
    viewport_commands: Vec<egui::ViewportCommand>,
}

impl Bench {
    /// A bench of `size` points on which two frames have run.
    pub fn scope(size: [f32; 2], states: &[DemoState]) -> Self {
        Self::scope_at(size, states, 1.0)
    }

    /// `scope` on a display with `scale` native pixels per point.
    pub fn scope_at(size: [f32; 2], states: &[DemoState], scale: f32) -> Self {
        let connected = DemoVariant::Connected;
        Self::open(size, states, scale, AppTab::Device(SCOPE), connected)
    }

    /// The new interface on the page of the supply `id` of the list or a test profile, all
    /// instruments connected, at scale 1: the starter devices and `id`, last if the starter list
    /// does not have it. A locked supply starts unlocked, so that the tests of every supply reach
    /// its controls, unless `states` hold `SupplyLocked`. Panics "unknown supply <id>" for an id
    /// that names no supply.
    pub fn supply(id: &str, size: [f32; 2], states: &[DemoState]) -> Self {
        Self::supply_at(id, size, states, 1.0)
    }

    /// `supply` on a display with `scale` native pixels per point.
    pub fn supply_at(id: &str, size: [f32; 2], states: &[DemoState], scale: f32) -> Self {
        let connected = DemoVariant::Connected;
        let tab = supply_tab(id);
        Self::open_with(size, states, scale, tab, connected, starter_and(id), true)
    }

    /// `DemoVariant::Mixed`: HM310T disconnected without data, IPS3608 failed to connect.
    pub fn supply_mixed(id: &str, size: [f32; 2]) -> Self {
        let mixed = DemoVariant::Mixed;
        let tab = supply_tab(id);
        Self::open_with(size, &[], 1.0, tab, mixed, starter_and(id), true)
    }

    /// Exactly the devices `ids`, in that order (`BCP_DEVICES`), all connected, on the page
    /// `tab`, at scale 1, each supply locked or not as the app made it. Only the active devices
    /// get a probe: an inactive device has no instrument. Panics "unknown device <id>" for an id
    /// that neither the list nor the test profiles have.
    pub fn with_devices(ids: &[&str], tab: AppTab, size: [f32; 2], states: &[DemoState]) -> Self {
        let devices = ids.iter().map(|id| match bench_device(id) {
            Some(entry) => entry,
            None => panic!("unknown device {id}"),
        });
        let connected = DemoVariant::Connected;
        Self::open_with(size, states, 1.0, tab, connected, devices.collect(), false)
    }

    /// The starter devices and the supply or multimeter `entry`, which the list need not have, as
    /// its last tab; all connected, on the page of `entry`, at scale 1, locked or not as the app
    /// made it.
    pub fn with_extra(entry: &'static DeviceEntry, size: [f32; 2], states: &[DemoState]) -> Self {
        Self::with_extra_at(entry, size, states, 1.0)
    }

    /// `with_extra` on a display with `scale` native pixels per point.
    pub fn with_extra_at(
        entry: &'static DeviceEntry,
        size: [f32; 2],
        states: &[DemoState],
        scale: f32,
    ) -> Self {
        let connected = DemoVariant::Connected;
        let tab = AppTab::Device(entry.id);
        let mut devices = starter_devices();
        devices.push(entry);
        Self::open_with(size, states, scale, tab, connected, devices, false)
    }

    /// The new interface on the FNB58 page, all instruments connected, at scale 1.
    pub fn meter(size: [f32; 2], states: &[DemoState]) -> Self {
        Self::meter_at(size, states, 1.0)
    }

    /// `meter` on a display with `scale` native pixels per point.
    pub fn meter_at(size: [f32; 2], states: &[DemoState], scale: f32) -> Self {
        let connected = DemoVariant::Connected;
        Self::open(size, states, scale, AppTab::Device(METER), connected)
    }

    /// `DemoVariant::Mixed`: no meter found, not connected, no reading.
    pub fn meter_mixed(size: [f32; 2]) -> Self {
        let mixed = DemoVariant::Mixed;
        Self::open(size, &[], 1.0, AppTab::Device(METER), mixed)
    }

    /// The new interface on the multimeter's page, the starter devices and the multimeter all
    /// connected, at scale 1.
    pub fn multimeter(size: [f32; 2], states: &[DemoState]) -> Self {
        Self::multimeter_at(size, states, 1.0)
    }

    /// `multimeter` on a display with `scale` native pixels per point.
    pub fn multimeter_at(size: [f32; 2], states: &[DemoState], scale: f32) -> Self {
        let connected = DemoVariant::Connected;
        let tab = AppTab::Device(MULTIMETER);
        let devices = starter_and(MULTIMETER);
        Self::open_with(size, states, scale, tab, connected, devices, false)
    }

    /// `DemoVariant::Mixed`: the multimeter's connect failed, no reading.
    pub fn multimeter_mixed(size: [f32; 2]) -> Self {
        let mixed = DemoVariant::Mixed;
        let tab = AppTab::Device(MULTIMETER);
        Self::open_with(size, &[], 1.0, tab, mixed, starter_and(MULTIMETER), false)
    }

    /// The new interface on the Logs page, all instruments connected, on a display with `scale`
    /// native pixels per point.
    pub fn logs_at(size: [f32; 2], scale: f32) -> Self {
        let connected = DemoVariant::Connected;
        Self::open(size, &[], scale, AppTab::Logs, connected)
    }

    /// `open_with` the starter devices, none of them unlocked by the bench.
    fn open(
        size: [f32; 2],
        states: &[DemoState],
        scale: f32,
        tab: AppTab,
        variant: DemoVariant,
    ) -> Self {
        Self::open_with(size, states, scale, tab, variant, starter_devices(), false)
    }

    /// The app with `devices` active, as `BCP_DEVICES` gives them (an entry need not be in the
    /// list); each active device gets a probe in place of its handle. With `unlock`, every locked
    /// supply starts unlocked, as from settings that hold its unlock: nothing is logged; not with
    /// `SupplyLocked` among `states`, which asks for readings only.
    fn open_with(
        size: [f32; 2],
        states: &[DemoState],
        scale: f32,
        tab: AppTab,
        variant: DemoVariant,
        devices: Vec<&'static DeviceEntry>,
        unlock: bool,
    ) -> Self {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = BenchControlApp::new(
            &cc,
            DevOptions {
                demo: Some(variant),
                devices: Some(devices),
                tab: Some(tab),
                states: states.to_vec(),
                ..Default::default()
            },
        );
        let unlock = unlock && !states.contains(&DemoState::SupplyLocked);
        let mut probes = Vec::new();
        // Without an active scope, meter or multimeter, events sent here reach nobody.
        let mut scope_events = crossbeam_channel::unbounded().0;
        let mut meter_events = crossbeam_channel::unbounded().0;
        let mut multimeter_events = crossbeam_channel::unbounded().0;
        for entry in app.active.clone() {
            match entry.kind {
                Kind::Scope => {
                    let (handle, commands, events) = RigolRuntimeHandle::probe();
                    let Some(scope) = app.instrument::<ScopeInstrument>(entry.id) else {
                        panic!("{} has no instrument", entry.id);
                    };
                    scope.set_handle(handle);
                    scope_events = events;
                    probes.push((entry.id, Probe::Rigol { commands }));
                }
                Kind::Supply(_) => {
                    let (handle, commands, events) = SupplyHandle::probe();
                    let Some(supply) = app.supply_mut(entry.id) else {
                        panic!("{} has no instrument", entry.id);
                    };
                    supply.handle = handle;
                    if unlock && supply.control == Control::Locked {
                        supply.control = Control::Unlocked;
                    }
                    probes.push((entry.id, Probe::Supply { commands, events }));
                }
                Kind::Meter => {
                    let (handle, commands, events) = Fnb58RuntimeHandle::probe();
                    let Some(meter) = app.instrument::<MeterInstrument>(entry.id) else {
                        panic!("{} has no instrument", entry.id);
                    };
                    meter.set_handle(handle);
                    meter_events = events;
                    probes.push((entry.id, Probe::Fnb58 { commands }));
                }
                Kind::Multimeter => {
                    let (handle, commands, events) = MultimeterHandle::probe();
                    let Some(instrument) = app.instrument::<MultimeterInstrument>(entry.id) else {
                        panic!("{} has no instrument", entry.id);
                    };
                    instrument.set_handle(handle);
                    multimeter_events = events;
                    probes.push((entry.id, Probe::Multimeter { commands }));
                }
            }
        }

        let mut bench = Self {
            app,
            scope_events,
            meter_events,
            multimeter_events,
            ctx,
            frame: eframe::Frame::_new_kittest(),
            probes,
            size: Vec2::from(size),
            scale,
            modifiers: Modifiers::NONE,
            clock: 0.0,
            painted: Vec::new(),
            circles: Vec::new(),
            viewport_commands: Vec::new(),
        };
        bench.frames(2);
        bench
    }

    /// The probe of the instrument `id`.
    fn probe(&self, id: &str) -> Option<&Probe> {
        let found = self.probes.iter().find(|(probe_id, _)| *probe_id == id);
        found.map(|(_, probe)| probe)
    }

    /// The commands sent to the Rigol worker since the last call.
    pub fn sent(&mut self) -> Vec<RigolCommand> {
        let Some(Probe::Rigol { commands }) = self.probe(SCOPE) else {
            panic!("the bench has no probe for {SCOPE}");
        };
        commands.try_iter().collect()
    }

    /// The commands sent to the FNB58 worker since the last call.
    pub fn meter_sent(&mut self) -> Vec<Fnb58Command> {
        let Some(Probe::Fnb58 { commands }) = self.probe(METER) else {
            panic!("the bench has no probe for {METER}");
        };
        commands.try_iter().collect()
    }

    /// The commands sent to the multimeter's worker since the last call.
    pub fn multimeter_sent(&mut self) -> Vec<multimeter::Command> {
        let Some(Probe::Multimeter { commands }) = self.probe(MULTIMETER) else {
            panic!("the bench has no probe for {MULTIMETER}");
        };
        commands.try_iter().collect()
    }

    /// The commands sent to the supply `id` since the last call, each in the text of the commands
    /// the supplies had before their one worker (`supply_text`): "SetVoltage(12.1)". Empty for a
    /// supply of the list or a test profile that this bench did not activate: it has no handle,
    /// nothing reaches it. Panics "unknown supply <id>" for an id that names no supply.
    pub fn sent_to(&mut self, id: &str) -> Vec<String> {
        let supply = bench_device(id).is_some_and(|entry| entry.kind.supply().is_some());
        match self.probe(id) {
            Some(Probe::Supply { commands, .. }) => commands.try_iter().map(supply_text).collect(),
            None if supply => Vec::new(),
            _ => panic!("unknown supply {id}"),
        }
    }

    /// The commands sent to the supply `id` since the last call, as they went out; panics
    /// "unknown supply <id>" for a supply this bench has no probe for.
    pub fn commands_to(&mut self, id: &str) -> Vec<SupplyCommand> {
        match self.probe(id) {
            Some(Probe::Supply { commands, .. }) => commands.try_iter().collect(),
            _ => panic!("unknown supply {id}"),
        }
    }

    /// Deliver `event` to the app as the worker of the supply `id` sends it.
    pub fn deliver(&mut self, id: &str, event: SupplyEvent) {
        let Some(Probe::Supply { events, .. }) = self.probe(id) else {
            panic!("unknown supply {id}");
        };
        events
            .send(event)
            .expect("the app holds the supply's events");
    }

    /// Deliver `state` to the app as the worker of the supply `id` sends it.
    pub fn deliver_connection(&mut self, id: &str, state: ConnectionState) {
        self.deliver(id, SupplyEvent::ConnectionStateChanged(state));
    }

    /// Deliver `data` to the app as a new report of the worker of the supply `id`.
    pub fn deliver_data(&mut self, id: &str, data: SupplyData) {
        self.deliver(id, SupplyEvent::DataUpdated(Box::new(data)));
    }

    /// The instrument of the supply `id` (`BenchControlApp::supply`); panics "unknown supply
    /// <id>" if the app has none.
    pub fn inst(&self, id: &str) -> &SupplyInstrument {
        let supply = self.app.supply(id);
        supply.unwrap_or_else(|| panic!("unknown supply {id}"))
    }

    /// `inst` to change.
    pub fn inst_mut(&mut self, id: &str) -> &mut SupplyInstrument {
        let supply = self.app.supply_mut(id);
        supply.unwrap_or_else(|| panic!("unknown supply {id}"))
    }

    /// Calls `f` with the instrument of the supply `id` and the shell, as a frame hands them to
    /// the page; panics "unknown supply <id>" if the app has none.
    pub fn with_supply<R>(
        &mut self,
        id: &str,
        f: impl FnOnce(&mut SupplyInstrument, &mut Shell<'_>) -> R,
    ) -> R {
        let done = self.app.with_supply(id, f);
        done.unwrap_or_else(|| panic!("unknown supply {id}"))
    }

    /// The scope's instrument; panics "the bench has no scope" while the scope is not active.
    pub fn scope_inst(&self) -> &ScopeInstrument {
        let mut instruments = self.app.instruments.iter();
        let found = instruments.find(|instrument| instrument.entry().id == SCOPE);
        let any = found.map(|instrument| -> &dyn std::any::Any { instrument.as_ref() });
        let scope = any.and_then(|any| any.downcast_ref());
        scope.unwrap_or_else(|| panic!("the bench has no scope"))
    }

    /// `scope_inst` to change.
    pub fn scope_inst_mut(&mut self) -> &mut ScopeInstrument {
        let scope = self.app.instrument(SCOPE);
        scope.unwrap_or_else(|| panic!("the bench has no scope"))
    }

    /// Calls `f` with the scope's instrument and the shell, as a frame hands them to its page;
    /// panics "the bench has no scope" while the scope is not active.
    pub fn with_scope<R>(
        &mut self,
        f: impl FnOnce(&mut ScopeInstrument, &mut Shell<'_>) -> R,
    ) -> R {
        let done = self.app.with_instrument(SCOPE, |instrument, shell| {
            let any: &mut dyn std::any::Any = instrument;
            any.downcast_mut().map(|scope| f(scope, shell))
        });
        done.flatten()
            .unwrap_or_else(|| panic!("the bench has no scope"))
    }

    /// The meter's instrument; panics "the bench has no meter" while the meter is not active.
    pub fn meter_inst(&self) -> &MeterInstrument {
        let mut instruments = self.app.instruments.iter();
        let found = instruments.find(|instrument| instrument.entry().id == METER);
        let any = found.map(|instrument| -> &dyn std::any::Any { instrument.as_ref() });
        let meter = any.and_then(|any| any.downcast_ref());
        meter.unwrap_or_else(|| panic!("the bench has no meter"))
    }

    /// `meter_inst` to change.
    pub fn meter_inst_mut(&mut self) -> &mut MeterInstrument {
        let meter = self.app.instrument(METER);
        meter.unwrap_or_else(|| panic!("the bench has no meter"))
    }

    /// Calls `f` with the meter's instrument and the shell, as a frame hands them to its page;
    /// panics "the bench has no meter" while the meter is not active.
    pub fn with_meter<R>(
        &mut self,
        f: impl FnOnce(&mut MeterInstrument, &mut Shell<'_>) -> R,
    ) -> R {
        let done = self.app.with_instrument(METER, |instrument, shell| {
            let any: &mut dyn std::any::Any = instrument;
            any.downcast_mut().map(|meter| f(meter, shell))
        });
        done.flatten()
            .unwrap_or_else(|| panic!("the bench has no meter"))
    }

    /// The multimeter's instrument; panics "the bench has no multimeter" while the multimeter is
    /// not active.
    pub fn multimeter_inst(&self) -> &MultimeterInstrument {
        let mut instruments = self.app.instruments.iter();
        let found = instruments.find(|instrument| instrument.entry().id == MULTIMETER);
        let any = found.map(|instrument| -> &dyn std::any::Any { instrument.as_ref() });
        let multimeter = any.and_then(|any| any.downcast_ref());
        multimeter.unwrap_or_else(|| panic!("the bench has no multimeter"))
    }

    /// `multimeter_inst` to change.
    pub fn multimeter_inst_mut(&mut self) -> &mut MultimeterInstrument {
        let multimeter = self.app.instrument(MULTIMETER);
        multimeter.unwrap_or_else(|| panic!("the bench has no multimeter"))
    }

    /// Calls `f` with the multimeter's instrument and the shell, as a frame hands them to its
    /// page; panics "the bench has no multimeter" while the multimeter is not active.
    pub fn with_multimeter<R>(
        &mut self,
        f: impl FnOnce(&mut MultimeterInstrument, &mut Shell<'_>) -> R,
    ) -> R {
        let done = self.app.with_instrument(MULTIMETER, |instrument, shell| {
            let any: &mut dyn std::any::Any = instrument;
            any.downcast_mut().map(|multimeter| f(multimeter, shell))
        });
        done.flatten()
            .unwrap_or_else(|| panic!("the bench has no multimeter"))
    }

    /// Deliver the current data of the supply `id` to the app again, as a new report of its
    /// worker.
    pub fn deliver_same_data(&mut self, id: &str) {
        let data = self.inst(id).data.clone();
        let data = data.unwrap_or_else(|| panic!("{id} has no data"));
        self.deliver_data(id, data);
    }

    /// Change what the supply `id` reported last (its data in the app), as the `f32` the drivers
    /// read.
    pub fn report(&mut self, id: &str, field: SupplyField, value: f64) {
        let data = self.inst_mut(id).data.as_mut();
        let data = data.unwrap_or_else(|| panic!("{id} has no data"));
        data.values[field.index()] = f64::from(value as f32);
    }

    /// A click on the `part` ("plus" or "minus") of the stepper of `field` of the supply `id`, or
    /// on the other part where a step that way would not change the value the supply reports
    /// (`toward_room`).
    pub fn click_step(&mut self, id: &str, field: SupplyField, part: &str) {
        let steps = if part == "plus" { 1 } else { -1 };
        let part = if toward_room(self.inst(id), field, steps) > 0 {
            "plus"
        } else {
            "minus"
        };
        self.click_part(&format!("supply.set.{}", field.key()), part);
    }

    /// Change the output state the supply `id` reported last.
    pub fn report_output(&mut self, id: &str, on: bool) {
        let data = self.inst_mut(id).data.as_mut();
        data.unwrap_or_else(|| panic!("{id} has no data")).output_on = on;
    }

    /// Modifier keys held in every frame from now on.
    pub fn hold_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
    }

    /// One frame in which egui's clock advances by `seconds`.
    pub fn wait(&mut self, seconds: f64) {
        self.step(vec![], seconds);
    }

    /// The commands the frames sent to the window since the last call, as
    /// `FullOutput::viewport_output` of the root viewport carries them.
    pub fn viewport_commands(&mut self) -> Vec<egui::ViewportCommand> {
        std::mem::take(&mut self.viewport_commands)
    }

    /// The texts painted in the last frame, tooltips included.
    pub fn painted_texts(&self) -> Vec<String> {
        self.painted.iter().map(|(text, _)| text.clone()).collect()
    }

    /// The texts painted in the last frame with the rect of each galley on the screen.
    pub fn painted_rects(&self) -> Vec<(String, Rect)> {
        self.painted.clone()
    }

    /// The circles painted in the last frame, each with its center and its fill.
    pub fn painted_circles(&self) -> Vec<(Pos2, Color32)> {
        self.circles.clone()
    }

    /// The texts the hover over `pos` adds: those painted after the pointer came to `pos` and
    /// rested there for 2 s, less those painted with the pointer outside the window (each as
    /// often as it was painted there), so a hover text among them. The pointer is away for 0.2 s
    /// and moves the last 8 points to `pos` in three frames: egui shows no hover text while the
    /// last click is less than 0.1 s older than the last move. It leaves the window afterwards.
    pub fn hover_texts(&mut self, pos: Pos2) -> Vec<String> {
        self.step(vec![Event::PointerGone], 0.2);
        let mut texts = self.painted_texts();
        for offset in [8.0, 4.0, 0.0] {
            let at = pos + Vec2::new(offset, 0.0);
            self.step(vec![Event::PointerMoved(at)], FRAME_DT);
        }
        for _ in 0..20 {
            self.step(vec![], 0.1);
        }
        let mut added = Vec::new();
        for text in self.painted_texts() {
            match texts.iter().position(|before| *before == text) {
                Some(index) => {
                    texts.swap_remove(index);
                }
                None => added.push(text),
            }
        }
        self.step(vec![Event::PointerGone], FRAME_DT);
        self.frames(2);
        added
    }

    /// The texts painted in the last frame whose galleys lie inside `rect`.
    pub fn texts_in(&self, rect: Rect) -> Vec<String> {
        let painted = self.painted.iter();
        let inside = painted.filter(|(_, galley)| rect.contains_rect(*galley));
        inside.map(|(text, _)| text.clone()).collect()
    }

    /// Texts a control had to cut in one frame.
    pub fn clipped(&mut self) -> Vec<String> {
        controls::take_clipped();
        self.frame();
        controls::take_clipped()
    }
}

impl Driver for Bench {
    fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    fn step(&mut self, events: Vec<Event>, dt: f64) {
        self.clock += dt;
        let input = raw_input(self.size, self.scale, self.clock, self.modifiers, events);
        let Self {
            app, ctx, frame, ..
        } = self;
        let output = ctx.run(input, |ctx| app.update(ctx, frame));
        self.painted = output
            .shapes
            .iter()
            .flat_map(|clipped| texts_of(&clipped.shape))
            .collect();
        let shapes = output.shapes.iter();
        self.circles = shapes
            .flat_map(|clipped| circles_of(&clipped.shape))
            .collect();
        if let Some(root) = output.viewport_output.get(&egui::ViewportId::ROOT) {
            self.viewport_commands.extend(root.commands.iter().cloned());
        }
    }
}

/// A bench for every supply of `supply_ids()` at every size of `SIZES` and scale of `SCALES`,
/// with a text saying which.
pub(crate) fn supply_benches(states: &[DemoState]) -> Vec<(String, &'static str, Bench)> {
    let mut benches = Vec::new();
    for id in supply_ids() {
        let name = bench_device(id).map_or(id, |entry| entry.name);
        for size in SIZES {
            for scale in SCALES {
                let label = format!("{name} at {}x{}, scale {scale}", size[0], size[1]);
                benches.push((label, id, Bench::supply_at(id, size, states, scale)));
            }
        }
    }
    benches
}

/// A meter bench at every size of `SIZES` and scale of `SCALES`, with a text saying which.
pub(crate) fn meter_benches(states: &[DemoState]) -> Vec<(String, Bench)> {
    let mut benches = Vec::new();
    for size in SIZES {
        for scale in SCALES {
            let label = format!("FNB58 at {}x{}, scale {scale}", size[0], size[1]);
            benches.push((label, Bench::meter_at(size, states, scale)));
        }
    }
    benches
}

/// A multimeter bench at every size of `SIZES` and scale of `SCALES`, with a text saying which.
pub(crate) fn multimeter_benches(states: &[DemoState]) -> Vec<(String, Bench)> {
    let mut benches = Vec::new();
    for size in SIZES {
        for scale in SCALES {
            let label = format!("DM858 at {}x{}, scale {scale}", size[0], size[1]);
            benches.push((label, Bench::multimeter_at(size, states, scale)));
        }
    }
    benches
}

/// Held by the one test that builds the app outside demo mode, by the one that puts an old
/// settings file into the test process's folder (a start outside demo mode copies that file), by
/// the one that saves the settings there and by the one that checks the bench leaves them alone.
static SETTINGS_FILES: Mutex<()> = Mutex::new(());

/// `SETTINGS_FILES`, also after a test that held it failed.
pub(crate) fn settings_files() -> MutexGuard<'static, ()> {
    SETTINGS_FILES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// A directory `<system temp>/bcp-test-<process id>-<number>-<name>`, created empty (removed first
/// if a crashed run left it), removed with its content on drop; errors on removal are ignored.
/// `number` counts the directories of the process, so two tests that pick the same `name` never
/// remove each other's directory.
pub(crate) struct TempDir {
    path: PathBuf,
}

/// The `number` of the next `TempDir` of the process.
static NEXT_TEMP_DIR: AtomicUsize = AtomicUsize::new(0);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let number = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        let name = format!("bcp-test-{}-{number}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        if let Err(error) = std::fs::create_dir(&path) {
            panic!("{} could not be created: {error}", path.display());
        }
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Nothing was written into it.
    pub fn is_empty(&self) -> bool {
        match std::fs::read_dir(&self.path) {
            Ok(mut entries) => entries.next().is_none(),
            Err(error) => panic!("{} could not be read: {error}", self.path.display()),
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// `command` in the `Debug` text of the commands the two supplies had before their one worker,
/// so that the page tests keep their expectations: "SetVoltage(12.1)", "RecallPreset(2)",
/// "RefreshNow"; a sequence's command as "Sequence(Pause)", its start as "Sequence(Start)"
/// without the program.
fn supply_text(command: SupplyCommand) -> String {
    match command {
        SupplyCommand::RefreshPorts => "RefreshPorts".to_string(),
        SupplyCommand::Connect(values) => format!("Connect({values:?})"),
        SupplyCommand::Disconnect => "Disconnect".to_string(),
        SupplyCommand::Refresh => "RefreshNow".to_string(),
        SupplyCommand::Write(Write::Output(on)) => format!("SetOutput({on:?})"),
        SupplyCommand::Write(Write::Set(field, value)) => {
            let name = match field {
                SupplyField::Voltage => "SetVoltage",
                SupplyField::Current => "SetCurrent",
                SupplyField::Ovp => "SetOvp",
                SupplyField::Ocp => "SetOcp",
                SupplyField::Opp => "SetOpp",
            };
            format!("{name}({:?})", value as f32)
        }
        SupplyCommand::Write(Write::Store {
            slot,
            voltage,
            current,
        }) => {
            let (voltage, current) = (voltage as f32, current as f32);
            format!(
                "SavePreset({slot}, MemoryPreset {{ voltage: {voltage:?}, current: {current:?} }})"
            )
        }
        SupplyCommand::Write(Write::Recall(slot)) => format!("RecallPreset({slot})"),
        SupplyCommand::Write(Write::Buzzer(on)) => format!("SetBuzzer({on:?})"),
        SupplyCommand::Write(Write::Setting { index, value }) => {
            format!("SetSetting({index}, {:?})", value as f32)
        }
        SupplyCommand::Run(RunCommand::Start(_)) => "Sequence(Start)".to_string(),
        SupplyCommand::Run(command) => format!("Sequence({command:?})"),
        SupplyCommand::Shutdown => "Shutdown".to_string(),
    }
}

/// The texts a shape paints, each with the rect of its galley on the screen.
fn texts_of(shape: &egui::Shape) -> Vec<(String, Rect)> {
    match shape {
        egui::Shape::Text(text) => {
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            vec![(text.galley.text().to_owned(), rect)]
        }
        egui::Shape::Vec(shapes) => shapes.iter().flat_map(texts_of).collect(),
        _ => Vec::new(),
    }
}

/// The circles a shape paints, each with its center and its fill.
fn circles_of(shape: &egui::Shape) -> Vec<(Pos2, Color32)> {
    match shape {
        egui::Shape::Circle(circle) => vec![(circle.center, circle.fill)],
        egui::Shape::Vec(shapes) => shapes.iter().flat_map(circles_of).collect(),
        _ => Vec::new(),
    }
}

/// Size of the window of a `Stage`.
const STAGE_SIZE: Vec2 = Vec2::new(600.0, 400.0);

/// A single control or two, headless: `draw` runs every frame in the central
/// panel of a 600 x 400 window with the console fonts and style.
pub(crate) struct Stage<S> {
    pub state: S,
    ctx: egui::Context,
    draw: fn(&mut egui::Ui, &mut S),
    clock: f64,
}

impl<S> Stage<S> {
    /// A stage on which two frames have run.
    pub fn new(state: S, draw: fn(&mut egui::Ui, &mut S)) -> Self {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let style = std::sync::Arc::new(theme::console_style(&egui::Style::default()));
        ctx.set_style_of(egui::Theme::Dark, style.clone());
        ctx.set_style_of(egui::Theme::Light, style);

        let mut stage = Self {
            state,
            ctx,
            draw,
            clock: 0.0,
        };
        stage.frames(2);
        stage
    }
}

impl<S> Driver for Stage<S> {
    fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    fn step(&mut self, events: Vec<Event>, dt: f64) {
        self.clock += dt;
        let input = raw_input(STAGE_SIZE, 1.0, self.clock, Modifiers::NONE, events);
        let Self {
            state, ctx, draw, ..
        } = self;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| draw(ui, state));
        });
    }
}

/// Panics unless every named control lies inside `region` and no two overlap.
pub(crate) fn assert_laid_out<N: AsRef<str>>(driver: &impl Driver, region: Rect, names: &[N]) {
    let rects: Vec<(&str, Rect)> = names
        .iter()
        .map(|name| (name.as_ref(), driver.rect(name.as_ref())))
        .collect();
    for (name, rect) in &rects {
        assert!(
            region.contains_rect(*rect),
            "{name} at {rect:?} leaves its region {region:?}"
        );
    }
    for (index, (name, rect)) in rects.iter().enumerate() {
        for (other, other_rect) in &rects[index + 1..] {
            let overlap = rect.intersect(*other_rect);
            assert!(
                overlap.width() <= 0.0 || overlap.height() <= 0.0,
                "{name} at {rect:?} overlaps {other} at {other_rect:?}"
            );
        }
    }
}

/// The fit check of a region of the page `bench` shows: every control of `names` was drawn, lies
/// inside the control `region` and overlaps no other; no text of the page was cut
/// (`Bench::clipped`); every hover text found its control (`controls::take_untipped`).
pub(crate) fn assert_region_fits(bench: &mut Bench, region: &str, names: &[&str], what: &str) {
    assert!(bench.shown(region), "{what}: {region} was not drawn");
    let region_rect = bench.rect(region);
    let mut rects = Vec::with_capacity(names.len());
    for name in names {
        assert!(bench.shown(name), "{what}: {name} was not drawn");
        let rect = bench.rect(name);
        assert!(
            region_rect.contains_rect(rect),
            "{what}: {name} at {rect:?} leaves {region} at {region_rect:?}"
        );
        rects.push((name, rect));
    }
    for (index, (name, rect)) in rects.iter().enumerate() {
        for (other, other_rect) in &rects[index + 1..] {
            let overlap = rect.intersect(*other_rect);
            assert!(
                overlap.width() <= 0.0 || overlap.height() <= 0.0,
                "{what}: {name} at {rect:?} overlaps {other} at {other_rect:?}"
            );
        }
    }
    controls::take_untipped();
    assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}: cut texts");
    assert_eq!(
        controls::take_untipped(),
        Vec::<String>::new(),
        "{what}: hover texts without their control"
    );
}

/// No axis label inside the plot boxes `boxes` touches a time label: their galley rects do not
/// intersect. `times` are the texts of the time labels; the texts of `skip` (a hint, a title) are
/// neither.
pub(crate) fn assert_labels_apart(
    bench: &Bench,
    boxes: &[&str],
    times: &[&str],
    skip: &[&str],
    what: &str,
) {
    let boxes: Vec<Rect> = boxes.iter().map(|name| bench.rect(name)).collect();
    let inside: Vec<(String, Rect)> = bench
        .painted_rects()
        .into_iter()
        .filter(|(_, rect)| boxes.iter().any(|plot_box| plot_box.contains_rect(*rect)))
        .collect();
    let (time_labels, axis_labels): (Vec<_>, Vec<_>) = inside
        .into_iter()
        .filter(|(text, _)| !skip.contains(&text.as_str()))
        .partition(|(text, _)| times.contains(&text.as_str()));
    assert!(!time_labels.is_empty() && !axis_labels.is_empty(), "{what}");
    for (axis, axis_rect) in &axis_labels {
        assert!(
            [" V", " A", " W"].iter().any(|unit| axis.ends_with(unit)),
            "{what}: {axis} is no axis label"
        );
        for (time, time_rect) in &time_labels {
            let overlap = axis_rect.intersect(*time_rect);
            assert!(
                overlap.width() <= 0.0 || overlap.height() <= 0.0,
                "{what}: {axis} at {axis_rect:?} touches {time} at {time_rect:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Pos2, Rect, Vec2};

    use eframe::egui::Modifiers;

    use super::{
        ACME_PS0305, ACME_PS3005, ACME_PS6010, Bench, Driver, HM, IPS, Kind, METER, MULTIMETER,
        REAL_SUPPLIES, SCALES, SIZES, STARTER, Source, Stage, Status, TEST_BARE, TEST_FULL_PROFILE,
        TEST_PARTIAL_PROFILE, TEST_PROFILE, TempDir, assert_region_fits, bench_device, devices,
        find, fitting, id, meter_benches, multimeter_benches, others, settings_files,
        supply_benches, supply_entry, supply_ids, supply_tab, test_profiles, toward_room,
    };
    use crate::app::capture::DemoState;
    use crate::core::types::{AppTab, ConnectionState};
    use crate::devices::fnb58::runtime::{Fnb58Command, Fnb58Event};
    use crate::devices::rigol::runtime::RigolCommand;
    use crate::devices::{DeviceEntry, profile_entry};
    use crate::kinds::supply::SupplyField;
    use crate::kinds::supply::profile::Profile;
    use crate::kinds::supply::profile::tests::acme_at_the_bounds;
    use crate::ui::console::scope::instrument::WaveformStatus;

    #[test]
    fn the_bench_names_supplies_by_id_and_keeps_them_apart() {
        // Every supply of the list, the maintainer's two among them, and the test profiles.
        let ids = supply_ids();
        for id in REAL_SUPPLIES {
            assert!(ids.contains(&id), "{id} is not in {ids:?}");
        }
        let listed = devices()
            .iter()
            .filter(|entry| entry.kind.supply().is_some());
        assert_eq!(ids.len(), listed.count() + test_profiles().len());
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1200.0, 740.0], &[]);
            // The other supplies of this bench, in the order of the ids.
            let mut expected = supply_ids();
            expected.retain(|other| *other != id && bench.app.supply(other).is_some());
            assert_eq!(others(id), expected, "{id}");
            assert_eq!(bench.sent_to(id), Vec::<String>::new());
            bench.report(id, SupplyField::Voltage, 7.5);
            bench.report_output(id, false);
            let data = bench.inst(id).data.clone().unwrap();
            assert_eq!(
                (data.value(SupplyField::Voltage), data.output_on),
                (7.5, false)
            );
            for other in others(id) {
                assert!(
                    bench.inst(other).data.as_ref().unwrap().output_on,
                    "{other}"
                );
            }
            bench.deliver_connection(id, ConnectionState::Connected);
            bench.frame();
            assert!(!bench.inst(id).live());
            bench.deliver_same_data(id);
            bench.frame();
            assert!(bench.inst(id).live());
            for other in others(id) {
                assert!(bench.inst(other).live(), "{other}");
            }
        }
        assert_eq!(
            supply_benches(&[]).len(),
            supply_ids().len() * SIZES.len() * SCALES.len()
        );
    }

    #[test]
    fn the_bare_supply_fits_every_size_and_scale() {
        // The named controls of the bare supply's page by region: no OVP, no OPP, no tile, no
        // protection chip, no buzzer.
        let regions: [(&str, &[&str]); 3] = [
            (
                "supply.region.header",
                &["supply.refresh", "supply.connect", "supply.header.box"],
            ),
            (
                "supply.region.readouts",
                &[
                    "supply.readout.voltage",
                    "supply.readout.current",
                    "supply.readout.power",
                    "supply.bar.voltage",
                    "supply.bar.current",
                    "supply.bar.power",
                    "supply.output",
                    "supply.set.voltage",
                    "supply.set.current",
                ],
            ),
            (
                "supply.region.side",
                &[
                    "supply.set.ocp",
                    "supply.port",
                    "supply.path",
                    "supply.scan",
                    "supply.baud",
                    "supply.slave",
                    "supply.timeout_ms",
                    "supply.side.connect",
                ],
            ),
        ];
        for size in SIZES {
            for scale in SCALES {
                let mut bench = Bench::with_extra_at(&TEST_BARE, size, &[], scale);
                let what = format!("{}x{}, scale {scale}", size[0], size[1]);
                for (region, names) in regions {
                    assert_region_fits(&mut bench, region, names, &what);
                }
                assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}");
            }
        }
    }

    #[test]
    fn the_test_profile_fits_every_size_and_scale() {
        // The named controls of the bare test profile's page by region: no OVP, OCP or OPP, no
        // tile, no protection chip, no buzzer.
        let regions: [(&str, &[&str]); 3] = [
            (
                "supply.region.header",
                &["supply.refresh", "supply.connect", "supply.header.box"],
            ),
            (
                "supply.region.readouts",
                &[
                    "supply.readout.voltage",
                    "supply.readout.current",
                    "supply.readout.power",
                    "supply.bar.voltage",
                    "supply.bar.current",
                    "supply.bar.power",
                    "supply.output",
                    "supply.set.voltage",
                    "supply.set.current",
                ],
            ),
            (
                "supply.region.side",
                &[
                    "supply.port",
                    "supply.path",
                    "supply.scan",
                    "supply.baud",
                    "supply.slave",
                    "supply.timeout_ms",
                    "supply.side.connect",
                ],
            ),
        ];
        for size in SIZES {
            for scale in SCALES {
                let mut bench = Bench::with_extra_at(&TEST_PROFILE, size, &[], scale);
                let what = format!("{}x{}, scale {scale}", size[0], size[1]);
                assert!(bench.inst(TEST_PROFILE.id).live(), "{what}");
                for (region, names) in regions {
                    assert_region_fits(&mut bench, region, names, &what);
                }
                for lacking in ["supply.set.ovp", "supply.set.ocp", "supply.set.opp"] {
                    assert!(!bench.shown(lacking), "{what}: {lacking}");
                }
                assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}");
            }
        }
    }

    /// The largest limits the format allows cut no text: 99.99 V and 99.99 A in the memory tiles,
    /// 6553.5 W in the OPP's field, the most its one register holds at its scale 10. The name and
    /// the maker line, at the longest the format allows, are cut with their hover.
    #[test]
    fn a_profile_at_the_bounds_of_the_format_fits_every_size_and_scale() {
        let profile = Profile::load("acme-ps9999", &acme_at_the_bounds());
        let profile = profile.unwrap_or_else(|problems| panic!("{problems:#?}"));
        let entry: &'static DeviceEntry = Box::leak(Box::new(profile_entry(profile, None)));
        let wide = [DemoState::SupplyWide];
        for states in [
            &[][..],
            &wide,
            &[DemoState::SupplyWide, DemoState::SupplyPending],
        ] {
            for size in SIZES {
                for scale in SCALES {
                    let mut bench = Bench::with_extra_at(entry, size, states, scale);
                    let what = format!("{}x{}, scale {scale} {states:?}", size[0], size[1]);
                    for name in ["supply.header.name", "supply.header.sub"] {
                        assert!(bench.shown(name), "{what}: {name} is not cut");
                    }
                    assert_eq!(bench.clipped(), Vec::<String>::new(), "{what}");
                    // The widest texts of the bounds are on the page: the tiles and the OPP.
                    if states == wide {
                        let painted = bench.painted_texts();
                        for text in ["99.99 V", "99.990 A", "6553.5 W"] {
                            let shown = painted.iter().any(|painted| painted == text);
                            assert!(shown, "{what}: {text} is not painted");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_supply_benches_cover_every_supply_of_the_list_and_the_test_profiles() {
        // Read from the list and the test profiles' files here, not through `supply_ids`, which
        // the generic tests run over.
        let listed: Vec<&str> = devices()
            .iter()
            .filter(|entry| matches!(entry.kind, Kind::Supply(_)))
            .map(|entry| entry.id)
            .collect();
        assert!(!listed.is_empty(), "the list has no supply");
        let profiles = [
            ("acme-ps3005", ACME_PS3005),
            ("acme-ps6010", ACME_PS6010),
            ("acme-ps0305", ACME_PS0305),
        ];
        let mut expected = listed;
        for (id, text) in profiles {
            assert!(text.contains(&format!("id = \"{id}\"")), "{id}");
            // The test profiles stay out of the list: its doc and README guards do not see them.
            assert!(find(id).is_none(), "{id} is in the list");
            let entry = bench_device(id).unwrap_or_else(|| panic!("the benches do not open {id}"));
            assert!(matches!(entry.kind, Kind::Supply(_)), "{id}");
            expected.push(id);
        }
        expected.sort_unstable();
        assert_eq!(supply_ids(), expected);
        let ids: Vec<&str> = test_profiles().iter().map(|entry| entry.id).collect();
        assert_eq!(ids, profiles.map(|(id, _)| id));
    }

    #[test]
    fn the_test_profiles_take_the_branches_the_supplies_of_the_tree_do_not() {
        use crate::kinds::supply::SupplyField::{Ocp, Opp, Ovp};
        use crate::ui::console::supply::instrument::Control;

        // The bare one lacks every part a supply may lack and starts locked: the tests over
        // `supply_ids()` take their branches for a lacking part on it.
        let bare = TEST_PROFILE.id;
        assert_eq!(TEST_PROFILE.status, Status::Experimental);
        let info = supply_entry(bare).info;
        assert_eq!(info.missing, [Ovp, Ocp, Opp]);
        assert_eq!(info.slots, 0);
        assert!(!info.has_trips && !info.has_buzzer && info.device_rows.is_empty());
        let made = Bench::with_devices(&[bare], AppTab::Device(bare), [1440.0, 900.0], &[]);
        assert_eq!(made.inst(bare).control, Control::Locked);

        // The full one has every part, more slots than a tile test needs, protection bits and a
        // buzzer its demo has off.
        let full = TEST_FULL_PROFILE.id;
        assert_eq!(TEST_FULL_PROFILE.status, Status::Verified);
        let info = supply_entry(full).info;
        assert!(info.missing.is_empty(), "{:?}", info.missing);
        assert_eq!(info.slots, 4);
        assert!(info.has_trips && info.has_buzzer);
        let Source::Profile(profile) = supply_entry(full).source else {
            panic!("{full} runs from no profile");
        };
        let bits = profile
            .file
            .protection
            .as_ref()
            .map(|protection| protection.bits.len());
        assert_eq!(bits, Some(3));
        let bench = Bench::supply(full, [1440.0, 900.0], &[]);
        assert_eq!(bench.inst(full).control, Control::Free);
        let data = bench.inst(full).data.as_ref().unwrap();
        assert!(data.output_on);
        assert_eq!(data.buzzer, Some(false));

        // The partial one has slots but no OVP and no OPP, a voltage limit below the 3.346 V a
        // setpoint test types and the 3.3 V a recall test sends, an OCP its demo puts at its limit
        // and a note: the recall tests take their parts for a supply without OVP on it, the
        // setpoint test leaves its part out, a step of the OCP goes down and the 3.3 V falls back.
        let partial = TEST_PARTIAL_PROFILE.id;
        assert_eq!(TEST_PARTIAL_PROFILE.status, Status::Verified);
        let info = supply_entry(partial).info;
        assert_eq!(info.missing, [Ovp, Opp]);
        assert_eq!(info.slots, 2);
        assert!(info.has_trips && !info.has_buzzer);
        assert_eq!(info.device_rows.len(), 1);
        assert!(info.note.is_some());
        let bench = Bench::supply(partial, [1440.0, 900.0], &[]);
        let inst = bench.inst(partial);
        assert_eq!(inst.control, Control::Free);
        let voltage = inst.spec(SupplyField::Voltage);
        assert!(voltage.max < 3.3, "{}", voltage.max);
        assert_ne!(fitting(inst, SupplyField::Voltage, 3.3), 3.3);
        let data = inst.data.as_ref().unwrap();
        assert!(data.output_on);
        assert_eq!(data.value(Ocp), inst.spec(Ocp).max);
        assert_eq!(toward_room(inst, Ocp, 1), -1);
    }

    #[test]
    fn the_supply_benches_unlock_a_locked_supply_and_the_others_leave_it() {
        use crate::app::capture::DemoVariant;
        use crate::app::starter_devices;
        use crate::ui::console::supply::instrument::Control;

        // The benches of `Bench::supply` open the test profile the way they open an experimental
        // supply of the list.
        let id = TEST_PROFILE.id;
        let mut devices = starter_devices();
        devices.push(&TEST_PROFILE);
        let tab = AppTab::Device(id);
        let connected = DemoVariant::Connected;
        let size = [1200.0, 740.0];
        let bench = Bench::open_with(size, &[], 1.0, tab, connected, devices.clone(), true);
        assert_eq!(bench.inst(id).control, Control::Unlocked);
        // Nothing logged: the bench starts as if the settings held the unlock.
        let unlocked = |bench: &Bench| {
            let entries = bench.app.logs.entries();
            entries
                .iter()
                .any(|entry| entry.message == "Control unlocked")
        };
        assert!(!unlocked(&bench));
        let bench = Bench::open_with(size, &[], 1.0, tab, connected, devices, false);
        assert_eq!(bench.inst(id).control, Control::Locked);
        assert_eq!(
            Bench::with_extra(&TEST_PROFILE, size, &[]).inst(id).control,
            Control::Locked
        );
        let ids = [HM, IPS];
        let bench = Bench::with_devices(&ids, AppTab::Device(HM), size, &[]);
        for id in ids {
            assert_eq!(bench.inst(id).control, Control::Free, "{id}");
        }
        for id in supply_ids() {
            if bench_device(id).unwrap().status == Status::Experimental {
                // The bench unlocks it; the app makes it locked.
                let control = Bench::supply(id, size, &[]).inst(id).control;
                assert_eq!(control, Control::Unlocked, "{id}");
                let made = Bench::with_devices(&[id], AppTab::Device(id), size, &[]);
                assert_eq!(made.inst(id).control, Control::Locked, "{id}");
                continue;
            }
            assert_eq!(
                Bench::supply(id, size, &[]).inst(id).control,
                Control::Free,
                "{id}"
            );
        }
    }

    #[test]
    fn the_generic_tests_run_unchanged_on_the_owners_supplies_and_the_simulated_one() {
        // The tests over `supply_ids()` take what they expect from a supply's info, status, spec
        // and data, and check a part only on a supply that has it: these three have every such
        // part and the values those tests had before, so every one of those checks runs on them
        // as it did. The one exception is the HM310T's OPP, which it no longer has: the checks of
        // OPP run on the other two.
        for id in [HM, IPS, "sim-psu"] {
            let entry = find(id).unwrap_or_else(|| panic!("{id} is not in the list"));
            assert_ne!(entry.status, Status::Experimental, "{id}");
            let info = supply_entry(id).info;
            let missing: &[SupplyField] = match id {
                HM => &[SupplyField::Opp],
                _ => &[],
            };
            assert_eq!(info.missing, missing, "{id} lacks {:?}", info.missing);
            // The most slots a test of the tiles needs.
            assert!(info.slots >= 3, "{id}: {} slots", info.slots);
            assert!(info.has_trips, "{id}");

            // The demo has the output on and a buzzer it exposes on: switching them on changes
            // nothing.
            let bench = Bench::supply(id, [1440.0, 900.0], &[]);
            let inst = bench.inst(id);
            let data = inst
                .data
                .as_ref()
                .unwrap_or_else(|| panic!("{id} has no data"));
            assert!(data.output_on, "{id}");
            assert_ne!(data.buzzer, Some(false), "{id}");
            // Every value has room both ways: a step goes where the test says.
            let fields = SupplyField::ALL
                .into_iter()
                .filter(|&field| info.has(field));
            for field in fields {
                let both = (toward_room(inst, field, 1), toward_room(inst, field, -1));
                assert_eq!(both, (1, -1), "{id} {field:?}");
            }
            // The values the tests sent before fit.
            for (field, value) in [
                (SupplyField::Voltage, 3.3),
                (SupplyField::Current, 0.5),
                (SupplyField::Ovp, 13.3),
            ] {
                assert_eq!(fitting(inst, field, value), value, "{id} {field:?}");
            }
            // 3.346 V rounds to 3.35 V, a resolution step is 0.01 V and 99 V is above the limit.
            let spec = inst.spec(SupplyField::Voltage);
            assert_eq!(spec.resolution, 0.01, "{id}");
            assert!((3.35..99.0).contains(&spec.max), "{id}: {}", spec.max);
        }
    }

    #[test]
    fn a_supply_bench_asked_for_readings_only_stays_locked() {
        use crate::app::capture::{DemoState, DemoVariant};
        use crate::app::starter_devices;
        use crate::ui::console::supply::instrument::Control;

        let locked = [DemoState::SupplyLocked];
        let size = [1200.0, 740.0];
        // Every supply of the list and every test profile, which the state locks, and the others
        // of the bench with it.
        for id in supply_ids() {
            let bench = Bench::supply(id, size, &locked);
            assert_eq!(bench.inst(id).control, Control::Locked, "{id}");
            for other in others(id) {
                assert_eq!(bench.inst(other).control, Control::Locked, "{id}: {other}");
            }
            let off = Bench::supply_at(id, size, &[DemoState::SupplyOff, locked[0]], 2.0);
            assert_eq!(off.inst(id).control, Control::Locked, "{id} off");
        }
        // An experimental one the bench would unlock stays locked too.
        let id = TEST_PROFILE.id;
        let mut devices = starter_devices();
        devices.push(&TEST_PROFILE);
        let tab = AppTab::Device(id);
        let connected = DemoVariant::Connected;
        let bench = Bench::open_with(size, &locked, 1.0, tab, connected, devices, true);
        assert_eq!(bench.inst(id).control, Control::Locked);
    }

    #[test]
    #[should_panic(expected = "unknown supply nope")]
    fn an_unknown_supply_id_is_refused() {
        Bench::supply("nope", [1200.0, 740.0], &[]);
    }

    #[test]
    fn the_benches_activate_the_starter_list_or_the_devices_named() {
        let starter: Vec<&str> = STARTER.to_vec();
        let active = |bench: &Bench| -> Vec<&str> {
            bench.app.active.iter().map(|entry| entry.id).collect()
        };
        for id in REAL_SUPPLIES {
            assert_eq!(active(&Bench::supply(id, [1200.0, 740.0], &[])), starter);
        }
        assert_eq!(active(&Bench::meter([1200.0, 740.0], &[])), starter);
        let ids = [IPS, METER];
        let bench = Bench::with_devices(&ids, AppTab::Device(METER), [1200.0, 740.0], &[]);
        assert_eq!(active(&bench), ids);
        assert_eq!(bench.app.selected, AppTab::Device(METER));
    }

    #[test]
    fn every_device_has_an_instrument_with_its_tab_and_demo_data() {
        use crate::ui::console::tab_bar::{TAB_BAR_HEIGHT, TabLine};
        use crate::ui::console::theme::palette;
        use crate::ui::console::widgets::Dot;

        // Each device of the list alone, as `BCP_DEMO=1 BCP_DEVICES=<id>` starts it.
        assert!(!devices().is_empty(), "the device list is empty");
        for entry in devices() {
            let id = entry.id;
            let bench = Bench::with_devices(&[id], AppTab::Device(id), [1440.0, 900.0], &[]);
            let instruments = bench.app.instruments.iter();
            let ids: Vec<&str> = instruments
                .map(|instrument| instrument.entry().id)
                .collect();
            assert_eq!(ids, [id], "{id}: one instrument, its own");

            // Its tab: its name, a green dot and the values of its demo data.
            let summary = bench.app.instruments[0].summary();
            assert_eq!((summary.name, summary.dot), (entry.name, Dot::Ok), "{id}");
            let TabLine::Values(values) = &summary.line else {
                panic!("{id}: the tab shows {:?}, no values", summary.line);
            };
            assert!(!values.is_empty(), "{id}: the tab has no value");

            // As drawn in the tab bar: the name, the green dot before it, each value (a reading's
            // number and unit apart).
            let painted = bench.painted_rects().into_iter();
            let bar: Vec<(String, Rect)> = painted
                .filter(|(_, rect)| rect.max.y <= TAB_BAR_HEIGHT)
                .collect();
            let drawn = |text: &str| bar.iter().find(|(shown, _)| shown == text);
            let Some((_, name)) = drawn(entry.name) else {
                panic!("{id}: its name is not drawn in the tab bar");
            };
            let green = palette().ok;
            let dot = bench.painted_circles().into_iter().any(|(center, fill)| {
                let beside = (center.y - name.center().y).abs() < name.height();
                fill == green && center.x < name.min.x && beside
            });
            assert!(dot, "{id}: no green dot before its name");
            for value in values {
                let number = value.rsplit_once(' ').map(|(number, _)| number);
                let shown = number.filter(|_| summary.units).unwrap_or(value);
                assert!(
                    drawn(shown).is_some(),
                    "{id}: {shown} is not drawn in the tab"
                );
            }
        }
    }

    #[test]
    fn a_listed_supply_that_is_not_active_was_sent_nothing() {
        let mut bench = Bench::with_devices(&[IPS], AppTab::Device(IPS), [1200.0, 740.0], &[]);
        bench.app.all_outputs_off();
        assert_eq!(bench.sent_to(IPS), ["SetOutput(false)"]);
        assert!(bench.app.supply(HM).is_none());
        // The HM310T is in the list but has no handle here: nothing can reach it.
        assert_eq!(bench.sent_to(HM), Vec::<String>::new());
        // So is every other supply of the list and every test profile: no instrument, and
        // `sent_to` answers for it.
        let inactive: Vec<&str> = supply_ids().into_iter().filter(|id| *id != IPS).collect();
        assert!(inactive.contains(&HM), "{inactive:?}");
        for other in inactive {
            assert!(bench.app.supply(other).is_none(), "{other}");
            assert_eq!(bench.sent_to(other), Vec::<String>::new(), "{other}");
        }
    }

    #[test]
    #[should_panic(expected = "unknown supply nope")]
    fn sent_to_refuses_an_id_neither_the_list_nor_the_test_profiles_have() {
        let mut bench = Bench::with_devices(&[IPS], AppTab::Device(IPS), [1200.0, 740.0], &[]);
        bench.sent_to("nope");
    }

    #[test]
    #[should_panic(expected = "unknown supply rigol-dho924s")]
    fn sent_to_refuses_a_device_that_is_no_supply() {
        let mut bench = Bench::scope([1200.0, 740.0], &[]);
        bench.sent_to("rigol-dho924s");
    }

    #[test]
    fn the_supply_bench_opens_on_its_page_and_holds_modifiers() {
        for id in supply_ids() {
            let mut bench = Bench::supply(id, [1200.0, 740.0], &[]);
            assert_eq!(bench.app.selected, supply_tab(id));
            bench.hold_modifiers(Modifiers::SHIFT);
            bench.frame();
            assert!(bench.ctx().input(|input| input.modifiers.shift));
            let before = bench.ctx().input(|input| input.time);
            bench.wait(3.0);
            assert!((bench.ctx().input(|input| input.time) - before - 3.0).abs() < 1e-9);
        }
    }

    #[test]
    fn the_meter_bench_opens_on_its_page_and_reads_what_goes_out() {
        let mut bench = Bench::meter([1200.0, 740.0], &[]);
        assert_eq!(bench.app.selected, AppTab::Device(METER));
        assert_eq!(bench.meter_sent(), Vec::<Fnb58Command>::new());
        bench.meter_inst_mut().disconnect();
        bench.meter_inst_mut().scan();
        assert_eq!(
            bench.meter_sent(),
            [Fnb58Command::Disconnect, Fnb58Command::RefreshDevices]
        );
        // An event reaches the app as if the worker sent it.
        let mut reading = bench.meter_inst().reading.unwrap();
        reading.voltage = 9.0;
        bench
            .meter_events
            .send(Fnb58Event::Reading(reading))
            .unwrap();
        bench.frame();
        assert_eq!(bench.meter_inst().reading.unwrap().voltage, 9.0);
        assert_eq!(bench.meter_inst().history.len(), 601);
        assert_eq!(meter_benches(&[]).len(), SIZES.len() * SCALES.len());
        let mixed = Bench::meter_mixed([1200.0, 740.0]);
        let meter = mixed.meter_inst();
        assert!(meter.reading.is_none() && meter.found.is_empty());
    }

    #[test]
    fn the_multimeter_bench_opens_on_its_page_and_reads_what_goes_out() {
        use crate::devices::rigol_dm858::runtime::{Command, Event};
        let mut bench = Bench::multimeter([1200.0, 740.0], &[]);
        assert_eq!(bench.app.selected, AppTab::Device(MULTIMETER));
        assert!(bench.shown("multimeter.region.band"));
        assert_eq!(bench.multimeter_sent(), Vec::<Command>::new());
        // An event reaches the app as if the worker sent it.
        let mut reading = bench.multimeter_inst().reading.clone().unwrap();
        reading.value = 1.5;
        reading.number = "1.50000000E+00".to_string();
        let event = Event::Reading(reading.clone());
        bench.multimeter_events.send(event).unwrap();
        bench.frame();
        assert_eq!(bench.multimeter_inst().reading, Some(reading));
        assert_eq!(multimeter_benches(&[]).len(), SIZES.len() * SCALES.len());
        let mixed = Bench::multimeter_mixed([1200.0, 740.0]);
        let connection = &mixed.multimeter_inst().connection;
        assert!(
            matches!(connection, ConnectionState::Error(_)),
            "{connection:?}"
        );
    }

    #[test]
    fn a_temp_dir_is_made_empty_and_removed() {
        let path = {
            let dir = TempDir::new("bench-self-test");
            assert!(dir.path().is_dir() && dir.is_empty());
            assert!(dir.path().starts_with(std::env::temp_dir()));
            std::fs::write(dir.path().join("a.csv"), "x").unwrap();
            assert!(!dir.is_empty());
            // Another directory of the same name is a different one; its end leaves this one alone.
            let twin = TempDir::new("bench-self-test");
            assert_ne!(twin.path(), dir.path());
            assert!(twin.path().is_dir() && twin.is_empty());
            assert!(!dir.is_empty(), "the twin removed the first directory");
            drop(twin);
            assert!(
                !dir.is_empty(),
                "the twin's end removed the first directory"
            );
            dir.path().to_path_buf()
        };
        assert!(!path.exists());
    }

    #[test]
    fn the_bench_drives_the_app_and_sees_its_commands() {
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        assert!(bench.sent().is_empty());
        bench.key(eframe::egui::Key::S);
        assert_eq!(bench.sent(), vec![RigolCommand::Single]);
        // A request that waits for an answer starts: the probe is not idle.
        bench.key(eframe::egui::Key::R);
        assert_eq!(
            bench.sent(),
            vec![RigolCommand::RefreshWaveforms {
                channels: vec![1, 2]
            }]
        );
        assert_eq!(bench.scope_inst().waveform_status, WaveformStatus::Fetching);
    }

    #[test]
    fn the_bench_leaves_the_settings_file_alone() {
        // No other test saves the settings while this one compares the file's stamps.
        let _files = settings_files();
        let path = crate::core::settings::settings_path().unwrap();
        // Test builds never point at the user's configuration directory.
        let config_dir = dirs::config_dir().unwrap();
        assert!(!path.starts_with(&config_dir), "{path:?}");
        let stamp = || {
            std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .ok()
        };
        let before = stamp();
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        // Marks the settings as changed.
        bench.with_scope(|scope, shell| scope.set_waveform_rate_hz(shell, 20));
        bench.frame();
        assert_eq!(stamp(), before);
    }

    #[test]
    fn demo_mode_copies_no_settings() {
        let _files = settings_files();
        let old = crate::core::settings::old_settings_path().unwrap();
        let new = crate::core::settings::settings_path().unwrap();
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "rigol_host = \"192.0.2.10\"\n").unwrap();
        let mut bench = Bench::scope([1440.0, 900.0], &[]);
        bench.frame();
        let copied = new.exists();
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
        assert!(!copied, "{new:?}");
    }

    /// A probe for the lookups: drawn while `.0`, with its left edge at `.1`.
    fn probe(ui: &mut eframe::egui::Ui, state: &mut (bool, f32)) {
        if state.0 {
            let rect = Rect::from_min_size(Pos2::new(state.1, 20.0), Vec2::splat(30.0));
            ui.interact(rect, id("bench.probe"), eframe::egui::Sense::click());
        }
    }

    /// A small button `bench.under`, drawn every frame, and while `cover`
    /// a big button `bench.cover` on top of it for one frame.
    #[derive(Default)]
    struct Covered {
        cover: bool,
        under_clicks: usize,
        cover_clicks: usize,
    }

    fn covered(ui: &mut eframe::egui::Ui, state: &mut Covered) {
        let under = Rect::from_min_size(Pos2::new(40.0, 40.0), Vec2::splat(20.0));
        let sense = eframe::egui::Sense::click();
        if ui.interact(under, id("bench.under"), sense).clicked() {
            state.under_clicks += 1;
        }
        if state.cover {
            let cover = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::splat(60.0));
            if ui.interact(cover, id("bench.cover"), sense).clicked() {
                state.cover_clicks += 1;
            }
            state.cover = false;
        }
    }

    #[test]
    fn a_click_finds_the_control_drawn_when_it_starts() {
        let mut stage = Stage::new(Covered::default(), covered);
        stage.state.cover = true;
        stage.frame(); // the cover is drawn once, then never again
        assert!(stage.shown("bench.cover"));
        stage.click("bench.under");
        assert_eq!((stage.state.under_clicks, stage.state.cover_clicks), (1, 0));
    }

    #[test]
    fn lookups_read_the_frame_that_just_ran() {
        let mut stage = Stage::new((true, 10.0), probe);
        assert!(stage.shown("bench.probe"));
        stage.state.0 = false;
        stage.frame();
        assert!(!stage.shown("bench.probe"));

        stage.state = (true, 10.0);
        stage.frames(2);
        stage.state.1 = 50.0;
        stage.frame();
        assert_eq!(stage.rect("bench.probe").min.x, 50.0);
    }
}
