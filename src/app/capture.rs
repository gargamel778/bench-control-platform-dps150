//! Developer options read from the `BCP_` environment variables: a demo mode
//! with fixed sample data and a one-shot capture of the window to a PNG file.
//! Both exist so the UI can be checked without instruments.

use std::path::PathBuf;

use eframe::egui::{self, Context};

use super::LOGS_ID;
use crate::core::types::AppTab;
use crate::devices::{self, DeviceEntry, Kind};
use crate::ui::console::tab_bar::MAX_ACTIVE_DEVICES;

/// Time the UI gets to settle before the capture.
const CAPTURE_AFTER_SECS: f64 = 1.5;

/// Data set of the demo mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoVariant {
    /// Every active instrument connected.
    Connected,
    /// The scope connected with one failed read, one supply disconnected,
    /// one supply failed to connect, no meter found, the multimeter failed
    /// to connect.
    Mixed,
}

/// A state the demo data is put in after it was applied (`BCP_STATE`), so
/// that rare views can be looked at and tested without instruments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoState {
    /// The scope is disconnected.
    ScopeOff,
    /// The scope failed to connect.
    ScopeFailed,
    /// No channel is shown in the plot.
    NoChannel,
    /// No waveform has been fetched.
    NoWaveform,
    /// The last waveform fetch failed.
    WaveError,
    /// Realistic values that are as long as they get, four channels on.
    Wide,
    /// The SCPI drawer is open and has four entries.
    Drawer,
    /// The inspector shows its Export tab.
    TabExport,
    /// The inspector shows its Device tab.
    TabDevice,
    /// The plot fits the data instead of showing the scope screen.
    Fit,
    /// All four cursors are placed and T2 is armed.
    Armed,
    /// Both supplies report values that are as long as they get.
    SupplyWide,
    /// Both supplies are disconnected; their last data stays.
    SupplyOff,
    /// Both supplies report a protection trip with the output off.
    SupplyTrip,
    /// Both supplies have four values stepped and not sent and the OCP sent, not confirmed.
    SupplyPending,
    /// Memory tile 3 of both supplies is armed at time 0.
    SupplyArmed,
    /// Both trends show power over 15 minutes.
    SupplyPower,
    /// Every supply is in readings only, as an experimental one starts.
    SupplyLocked,
    /// Every supply's sequence drawer is open, its demo list running at the second step.
    SupplySequence,
    /// The meter is disconnected; its last data stays and a running recording has ended.
    MeterOff,
    /// The meter is connected and has never recorded.
    MeterIdle,
    /// The meter reports values that are as long as they get; two meters are found.
    MeterWide,
    /// The meter's trend is empty.
    MeterCleared,
    /// Reset of the meter's session totals is armed at time 0.
    MeterArmed,
    /// The multimeter is disconnected; what it reported is gone.
    MultimeterOff,
    /// The multimeter answers that it has no value in DC voltage: out of range.
    MultimeterOverload,
    /// The multimeter measures AC voltage on a fixed range, which has no rate.
    MultimeterAc,
    /// The multimeter measures a resistance in kOhm on auto range, which it sends in kOhm.
    MultimeterOhm,
    /// The multimeter measures a frequency, which the page shows as sent: the multimeter sends it
    /// in the unit of its display, which no reply says.
    MultimeterRaw,
    /// The multimeter waits for the first value of a new function; its setup is not read yet.
    MultimeterWaiting,
    /// The multimeter's page shows the widest texts it can: reading, chips, host and model.
    MultimeterWide,
    /// Reset of the multimeter's statistics is armed at time 0.
    MultimeterArmed,
    /// Control of the multimeter is locked, as an experimental one starts.
    MultimeterLocked,
    /// The list of the multimeter's function chip is open.
    MultimeterList,
    /// The drawer of the multimeter's console is open with four entries.
    MultimeterConsole,
}

impl DemoState {
    /// The `BCP_STATE` token of every state.
    pub const ALL: [(&'static str, DemoState); 35] = [
        ("scope-off", DemoState::ScopeOff),
        ("scope-failed", DemoState::ScopeFailed),
        ("no-channel", DemoState::NoChannel),
        ("no-waveform", DemoState::NoWaveform),
        ("wave-error", DemoState::WaveError),
        ("wide", DemoState::Wide),
        ("drawer", DemoState::Drawer),
        ("tab-export", DemoState::TabExport),
        ("tab-device", DemoState::TabDevice),
        ("fit", DemoState::Fit),
        ("armed", DemoState::Armed),
        ("supply-wide", DemoState::SupplyWide),
        ("supply-off", DemoState::SupplyOff),
        ("supply-trip", DemoState::SupplyTrip),
        ("supply-pending", DemoState::SupplyPending),
        ("supply-armed", DemoState::SupplyArmed),
        ("supply-power", DemoState::SupplyPower),
        ("supply-locked", DemoState::SupplyLocked),
        ("supply-sequence", DemoState::SupplySequence),
        ("meter-off", DemoState::MeterOff),
        ("meter-idle", DemoState::MeterIdle),
        ("meter-wide", DemoState::MeterWide),
        ("meter-cleared", DemoState::MeterCleared),
        ("meter-armed", DemoState::MeterArmed),
        ("multimeter-off", DemoState::MultimeterOff),
        ("multimeter-overload", DemoState::MultimeterOverload),
        ("multimeter-ac", DemoState::MultimeterAc),
        ("multimeter-ohm", DemoState::MultimeterOhm),
        ("multimeter-raw", DemoState::MultimeterRaw),
        ("multimeter-waiting", DemoState::MultimeterWaiting),
        ("multimeter-wide", DemoState::MultimeterWide),
        ("multimeter-armed", DemoState::MultimeterArmed),
        ("multimeter-locked", DemoState::MultimeterLocked),
        ("multimeter-list", DemoState::MultimeterList),
        ("multimeter-console", DemoState::MultimeterConsole),
    ];

    /// The `BCP_STATE` token of this state.
    fn token(self) -> &'static str {
        let found = Self::ALL.iter().find(|(_, state)| *state == self);
        found.map_or("", |(token, _)| token)
    }

    /// Whether a device of `kind` takes this state.
    fn is_for(self, kind: &Kind) -> bool {
        match self {
            Self::ScopeOff
            | Self::ScopeFailed
            | Self::NoChannel
            | Self::NoWaveform
            | Self::WaveError
            | Self::Wide
            | Self::Drawer
            | Self::TabExport
            | Self::TabDevice
            | Self::Fit
            | Self::Armed => kind.is_scope(),
            Self::SupplyWide
            | Self::SupplyOff
            | Self::SupplyTrip
            | Self::SupplyPending
            | Self::SupplyArmed
            | Self::SupplyPower
            | Self::SupplyLocked
            | Self::SupplySequence => kind.supply().is_some(),
            Self::MeterOff
            | Self::MeterIdle
            | Self::MeterWide
            | Self::MeterCleared
            | Self::MeterArmed => kind.is_meter(),
            Self::MultimeterOff
            | Self::MultimeterOverload
            | Self::MultimeterAc
            | Self::MultimeterOhm
            | Self::MultimeterRaw
            | Self::MultimeterWaiting
            | Self::MultimeterWide
            | Self::MultimeterArmed
            | Self::MultimeterLocked
            | Self::MultimeterList
            | Self::MultimeterConsole => kind.is_multimeter(),
        }
    }
}

/// Options from the `BCP_*` environment variables. One of the six variables
/// of the project's old name ends the start (see `refuse_old_variables`).
#[derive(Debug, Clone, Default)]
pub struct DevOptions {
    pub demo: Option<DemoVariant>,
    /// `BCP_DEVICES`: the devices that get a tab, in tab order; `None` leaves them to the
    /// settings, then to the starter list.
    pub devices: Option<Vec<&'static DeviceEntry>>,
    pub tab: Option<AppTab>,
    pub window: Option<[f32; 2]>,
    pub capture: Option<PathBuf>,
    /// Applied in this order after the demo data.
    pub states: Vec<DemoState>,
}

impl DevOptions {
    pub fn from_env() -> Result<Self, String> {
        refuse_old_variables(
            std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()),
        )?;
        Self::parse(|key| std::env::var(key).ok())
    }

    /// `get` returns the value of an environment variable; an empty value
    /// counts as unset. Everything but `BCP_DEMO` and `BCP_DEVICES` is only
    /// accepted in demo mode, so a stray variable can never redirect or close a
    /// normal run. `BCP_TAB` and `BCP_STATE` must fit the devices of the run
    /// (in demo mode `BCP_DEVICES` or the starter list).
    pub fn parse(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let get = |key: &str| get(key).filter(|value| !value.trim().is_empty());

        // First: a wrong list ends every start, a normal one too, before anything else is read.
        let devices = match get("BCP_DEVICES") {
            None => None,
            Some(text) => Some(parse_devices(&text)?),
        };
        let demo = match get("BCP_DEMO").as_deref() {
            None => None,
            Some("1" | "connected") => Some(DemoVariant::Connected),
            Some("mixed") => Some(DemoVariant::Mixed),
            Some(other) => {
                return Err(format!(
                    "BCP_DEMO must be 1, connected or mixed, not \"{other}\""
                ));
            }
        };
        let active = devices.clone().unwrap_or_else(super::starter_devices);
        let tab = match get("BCP_TAB") {
            None => None,
            Some(token) => Some(parse_tab(&token, &active)?),
        };
        let window = match get("BCP_WINDOW") {
            None => None,
            Some(text) => Some(
                parse_window(&text)
                    .ok_or_else(|| format!("BCP_WINDOW must look like 1440x900, not \"{text}\""))?,
            ),
        };
        let capture = get("BCP_CAPTURE").map(PathBuf::from);
        let states = match get("BCP_STATE") {
            None => Vec::new(),
            Some(text) => parse_states(&text)?,
        };
        // A state no active device takes would apply to nothing.
        if let Some(state) = states
            .iter()
            .find(|state| !active.iter().any(|entry| state.is_for(&entry.kind)))
        {
            return Err(format!(
                "BCP_STATE: no active device takes \"{}\"; active devices: {}",
                state.token(),
                ids(&active)
            ));
        }

        if demo.is_none() {
            let set = [
                ("BCP_TAB", tab.is_some()),
                ("BCP_WINDOW", window.is_some()),
                ("BCP_CAPTURE", capture.is_some()),
                ("BCP_STATE", !states.is_empty()),
            ];
            if let Some((name, _)) = set.iter().find(|(_, is_set)| *is_set) {
                return Err(format!(
                    "{name} only works in demo mode: set BCP_DEMO=1 as well"
                ));
            }
        }

        Ok(Self {
            demo,
            devices,
            tab,
            window,
            capture,
            states,
        })
    }
}

/// The ids of `entries`, comma-separated.
fn ids(entries: &[&DeviceEntry]) -> String {
    let ids: Vec<&str> = entries.iter().map(|entry| entry.id).collect();
    ids.join(", ")
}

/// `BCP_DEVICES`: comma-separated ids of the device list (blanks around an id are ignored), in
/// tab order.
pub(crate) fn parse_devices(text: &str) -> Result<Vec<&'static DeviceEntry>, String> {
    parse_devices_in(text, devices::devices())
}

/// `parse_devices` with the devices of `list`: every id known and named once, at least one and
/// at most `MAX_ACTIVE_DEVICES`.
fn parse_devices_in(
    text: &str,
    list: &'static [DeviceEntry],
) -> Result<Vec<&'static DeviceEntry>, String> {
    let mut chosen: Vec<&'static DeviceEntry> = Vec::new();
    for token in text
        .split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        let Some(entry) = list.iter().find(|entry| entry.id == token) else {
            let known: Vec<&DeviceEntry> = list.iter().collect();
            return Err(format!(
                "BCP_DEVICES: unknown device \"{token}\"; known devices: {}",
                ids(&known)
            ));
        };
        if chosen.iter().any(|entry| entry.id == token) {
            return Err(format!("BCP_DEVICES: \"{token}\" is named twice"));
        }
        chosen.push(entry);
    }
    if chosen.is_empty() {
        return Err("BCP_DEVICES: no device named".to_string());
    }
    if chosen.len() > MAX_ACTIVE_DEVICES {
        return Err(format!(
            "BCP_DEVICES: at most {MAX_ACTIVE_DEVICES} devices fit the tab bar, not {}",
            chosen.len()
        ));
    }
    Ok(chosen)
}

/// The six variables the app read under the project's old name.
const OLD_VARIABLES: [&str; 6] = [
    "HCP_DEMO",
    "HCP_UI",
    "HCP_TAB",
    "HCP_WINDOW",
    "HCP_CAPTURE",
    "HCP_STATE",
];

/// The six variables of the project's old name in `OLD_VARIABLES` are not
/// read any more. Each of them, whatever its value (empty included), is
/// refused with one line that names it and its new name (`HCP_UI` has none:
/// its option is gone), so that an old command such as `HCP_DEMO=1` cannot
/// start a normal run that reaches the instruments. Only these six are
/// refused, because the app read only these; other programs use the `HCP_`
/// prefix too (for example HashiCorp Cloud Platform), and their variables are
/// left alone.
fn refuse_old_variables(names: impl IntoIterator<Item = String>) -> Result<(), String> {
    let mut old: Vec<String> = names
        .into_iter()
        .filter(|name| OLD_VARIABLES.contains(&name.as_str()))
        .collect();
    if old.is_empty() {
        return Ok(());
    }
    old.sort();
    let new: Vec<String> = old
        .iter()
        .filter(|name| *name != "HCP_UI")
        .map(|name| format!("BCP_{}", &name["HCP_".len()..]))
        .collect();
    let verb = if old.len() == 1 { "is" } else { "are" };
    let mut message = format!("{} {verb} not read any more", old.join(", "));
    if !new.is_empty() {
        message.push_str(&format!(": use {}", new.join(", ")));
    }
    if old.iter().any(|name| name == "HCP_UI") {
        let lead = if new.is_empty() { ": it" } else { "; HCP_UI" };
        message.push_str(&format!("{lead} went with the Classic interface"));
    }
    Err(message)
}

/// `logs`, or the id or the old name (`Legacy::alias`) of a device of `active`.
fn parse_tab(token: &str, active: &[&'static DeviceEntry]) -> Result<AppTab, String> {
    if token == LOGS_ID {
        return Ok(AppTab::Logs);
    }
    let list = devices::devices();
    let alias = |entry: &DeviceEntry| entry.legacy.map(|legacy| legacy.alias);
    let named = list.iter().find(|entry| entry.id == token);
    let Some(entry) = named.or_else(|| list.iter().find(|entry| alias(entry) == Some(token)))
    else {
        let known: Vec<String> = list
            .iter()
            .map(|entry| match alias(entry) {
                Some(alias) => format!("{} ({alias})", entry.id),
                None => entry.id.to_string(),
            })
            .collect();
        return Err(format!(
            "BCP_TAB must be {LOGS_ID}, a device id or its old name, not \"{token}\"; devices: {}",
            known.join(", ")
        ));
    };
    if !active.iter().any(|active| active.id == entry.id) {
        return Err(format!(
            "BCP_TAB: {} is not active; active devices: {}",
            entry.id,
            ids(active)
        ));
    }
    Ok(AppTab::Device(entry.id))
}

/// A comma-separated list of `DemoState` tokens; blanks around a token are
/// ignored.
fn parse_states(text: &str) -> Result<Vec<DemoState>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(|token| {
            DemoState::ALL
                .iter()
                .find(|(name, _)| *name == token)
                .map(|(_, state)| *state)
                .ok_or_else(|| {
                    let names: Vec<&str> = DemoState::ALL.iter().map(|(name, _)| *name).collect();
                    format!(
                        "BCP_STATE: unknown state \"{token}\"; known states: {}",
                        names.join(", ")
                    )
                })
        })
        .collect()
}

/// `<width>x<height>` in points, both positive.
fn parse_window(text: &str) -> Option<[f32; 2]> {
    let (width, height) = text.split_once('x')?;
    let width: f32 = width.trim().parse().ok()?;
    let height: f32 = height.trim().parse().ok()?;
    (width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0)
        .then_some([width, height])
}

/// Saves the window to a PNG file once, then closes the app.
pub(crate) struct Capture {
    path: PathBuf,
    requested: bool,
}

impl Capture {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            requested: false,
        }
    }

    /// Call once per frame after the UI was drawn.
    pub(crate) fn step(&mut self, ctx: &Context) {
        // Keep frames coming until the screenshot arrived.
        ctx.request_repaint();

        let image = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            let [width, height] = image.size;
            let saved = image::save_buffer(
                &self.path,
                image.as_raw(),
                width as u32,
                height as u32,
                image::ExtendedColorType::Rgba8,
            );
            if let Err(error) = saved {
                eprintln!("BCP_CAPTURE: cannot write {}: {error}", self.path.display());
                std::process::exit(1);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        if !self.requested && ctx.input(|input| input.time) > CAPTURE_AFTER_SECS {
            self.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::{DemoState, DemoVariant, DevOptions, refuse_old_variables};
    use crate::core::types::AppTab;
    use crate::devices::devices;

    fn parse(pairs: &[(&str, &str)]) -> Result<DevOptions, String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        DevOptions::parse(|key| map.get(key).cloned())
    }

    #[test]
    fn an_old_variable_ends_the_start_and_names_the_new_one() {
        let names = ["PATH", "HCP_DEMO"].map(String::from);
        let error = refuse_old_variables(names).unwrap_err();
        assert!(
            error.contains("HCP_DEMO") && error.contains("BCP_DEMO"),
            "{error}"
        );
        assert!(!error.contains('\n'));
    }

    #[test]
    fn each_of_the_six_old_variables_is_refused() {
        for name in [
            "HCP_DEMO",
            "HCP_UI",
            "HCP_TAB",
            "HCP_WINDOW",
            "HCP_CAPTURE",
            "HCP_STATE",
        ] {
            let error = refuse_old_variables([name.to_string()]).unwrap_err();
            assert!(error.contains(name), "{error}");
            // `HCP_UI` names no new variable: `the_old_ui_variable_names_no_new_one`.
            if name != "HCP_UI" {
                let new = format!("BCP_{}", &name["HCP_".len()..]);
                assert!(error.contains(&new), "{error}");
            }
        }
    }

    #[test]
    fn other_hcp_variables_are_not_refused() {
        let names = [
            "HCP_CLIENT_ID",
            "HCP_CLIENT_SECRET",
            "HCP_PROJECT_ID",
            "HCP_FOO",
            "PATH",
        ]
        .map(String::from);
        assert_eq!(refuse_old_variables(names), Ok(()));
    }

    #[test]
    fn every_old_variable_is_named() {
        let names = ["HCP_TAB", "HCP_STATE", "HCP_CLIENT_ID", "BCP_DEMO"].map(String::from);
        let error = refuse_old_variables(names).unwrap_err();
        for name in ["HCP_TAB", "BCP_TAB", "HCP_STATE", "BCP_STATE"] {
            assert!(error.contains(name), "{error}");
        }
        for name in ["HCP_CLIENT_ID", "BCP_CLIENT_ID"] {
            assert!(!error.contains(name), "{error}");
        }
    }

    #[test]
    fn variables_that_only_look_old_are_not_refused() {
        let names = ["PATH", "BCP_DEMO", "HCPX", "XHCP_DEMO", "hcp_demo"].map(String::from);
        assert_eq!(refuse_old_variables(names), Ok(()));
    }

    #[test]
    fn parses_dev_options() {
        let options = parse(&[
            ("BCP_DEMO", "1"),
            ("BCP_TAB", "fnirsi"),
            ("BCP_WINDOW", "1200x740"),
            ("BCP_CAPTURE", "/tmp/x.png"),
            ("BCP_STATE", "supply-locked"),
        ])
        .unwrap();
        assert_eq!(options.demo, Some(DemoVariant::Connected));
        assert_eq!(options.tab, Some(AppTab::Device("fnirsi-ips3608")));
        assert!(options.devices.is_none());
        assert_eq!(options.window, Some([1200.0, 740.0]));
        assert_eq!(options.capture, Some(PathBuf::from("/tmp/x.png")));
        assert_eq!(options.states, [DemoState::SupplyLocked]);
        assert_eq!(
            parse(&[("BCP_DEMO", "mixed")]).unwrap().demo,
            Some(DemoVariant::Mixed)
        );
        for (token, tab) in [
            ("rigol", AppTab::Device("rigol-dho924s")),
            ("hanmatek", AppTab::Device("hanmatek-hm310t")),
            ("fnirsi", AppTab::Device("fnirsi-ips3608")),
            ("fnb58", AppTab::Device("fnirsi-fnb58")),
            ("logs", AppTab::Logs),
        ] {
            let options = parse(&[("BCP_DEMO", "1"), ("BCP_TAB", token)]).unwrap();
            assert_eq!(options.tab, Some(tab), "{token}");
        }
    }

    #[test]
    fn dev_options_need_demo_mode_and_valid_values() {
        let DevOptions {
            demo,
            devices,
            tab,
            window,
            capture,
            states,
        } = parse(&[]).unwrap();
        assert!(demo.is_none() && devices.is_none() && tab.is_none());
        assert!(window.is_none() && capture.is_none() && states.is_empty());
        assert!(parse(&[("BCP_CAPTURE", "/tmp/x.png")]).is_err());
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_WINDOW", "wide")]).is_err());
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "settings")]).is_err());
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "overview")]).is_err());
        // No stored name of `selected_tab`.
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "Fnirsi")]).is_err());
        assert!(parse(&[("BCP_TAB", "fnirsi")]).is_err());
        assert!(parse(&[("BCP_DEMO", "yes")]).is_err());
    }

    /// The ids of `options.devices`.
    fn ids(options: &DevOptions) -> Option<Vec<&'static str>> {
        let devices = options.devices.as_ref();
        devices.map(|devices| devices.iter().map(|entry| entry.id).collect())
    }

    #[test]
    fn bcp_devices_sets_the_tabs_in_its_order() {
        let text = " fnirsi-ips3608 , rigol-dho924s";
        let options = parse(&[("BCP_DEMO", "1"), ("BCP_DEVICES", text)]).unwrap();
        assert_eq!(ids(&options), Some(vec!["fnirsi-ips3608", "rigol-dho924s"]));
        let all = "rigol-dho924s,hanmatek-hm310t,fnirsi-ips3608,fnirsi-fnb58";
        let options = parse(&[("BCP_DEMO", "1"), ("BCP_DEVICES", all)]).unwrap();
        assert_eq!(ids(&options), Some(all.split(',').collect()));
        // Without the variable the app takes the settings, then the starter list.
        assert_eq!(ids(&parse(&[("BCP_DEMO", "1")]).unwrap()), None);
    }

    #[test]
    fn bcp_devices_refuses_unknown_repeated_empty_and_too_many() {
        use super::parse_devices_in;
        use crate::ui::console::testing::SIX_DEVICES;

        // Today: "...; known devices: fnirsi-fnb58, fnirsi-ips3608, hanmatek-hm310t,
        // rigol-dho924s"; a device added to the list adds its id.
        let known: Vec<&str> = devices().iter().map(|entry| entry.id).collect();
        let unknown = format!(
            "BCP_DEVICES: unknown device \"all\"; known devices: {}",
            known.join(", ")
        );
        for (text, message) in [
            ("all", unknown.as_str()),
            (
                "rigol-dho924s, fnirsi-fnb58,rigol-dho924s",
                "BCP_DEVICES: \"rigol-dho924s\" is named twice",
            ),
            (" , ", "BCP_DEVICES: no device named"),
        ] {
            for demo in [None, Some("1")] {
                let mut pairs = vec![("BCP_DEVICES", text)];
                pairs.extend(demo.map(|demo| ("BCP_DEMO", demo)));
                assert_eq!(parse(&pairs).unwrap_err(), message, "{text:?}");
            }
        }
        // The list has fewer than six devices; six made-up ones stand in for it.
        let six = "made-up-1,made-up-2,made-up-3,made-up-4,made-up-5,made-up-6";
        assert_eq!(
            parse_devices_in(six, &SIX_DEVICES).unwrap_err(),
            "BCP_DEVICES: at most 5 devices fit the tab bar, not 6"
        );
        let five = parse_devices_in(&six[..six.rfind(',').unwrap()], &SIX_DEVICES).unwrap();
        assert_eq!(five.len(), 5);
        let error = parse_devices_in("rigol-dho924s", &SIX_DEVICES).unwrap_err();
        assert!(
            error.ends_with(
                "known devices: made-up-1, made-up-2, made-up-3, made-up-4, made-up-5, made-up-6"
            ),
            "{error}"
        );
    }

    #[test]
    fn bcp_devices_works_in_a_normal_run() {
        let options = parse(&[("BCP_DEVICES", "fnirsi-fnb58")]).unwrap();
        assert_eq!(options.demo, None);
        assert_eq!(ids(&options), Some(vec!["fnirsi-fnb58"]));
    }

    #[test]
    fn bcp_tab_takes_an_id_an_old_name_or_logs() {
        for (token, tab) in [
            ("rigol-dho924s", AppTab::Device("rigol-dho924s")),
            ("hanmatek-hm310t", AppTab::Device("hanmatek-hm310t")),
            ("fnirsi-ips3608", AppTab::Device("fnirsi-ips3608")),
            ("fnirsi-fnb58", AppTab::Device("fnirsi-fnb58")),
            ("rigol", AppTab::Device("rigol-dho924s")),
            ("hanmatek", AppTab::Device("hanmatek-hm310t")),
            ("fnirsi", AppTab::Device("fnirsi-ips3608")),
            ("fnb58", AppTab::Device("fnirsi-fnb58")),
            ("logs", AppTab::Logs),
        ] {
            let options = parse(&[("BCP_DEMO", "1"), ("BCP_TAB", token)]).unwrap();
            assert_eq!(options.tab, Some(tab), "{token}");
        }
        // An id or an old name of a device of `BCP_DEVICES`.
        let pairs = [
            ("BCP_DEMO", "1"),
            ("BCP_DEVICES", "fnirsi-ips3608"),
            ("BCP_TAB", "fnirsi"),
        ];
        let options = parse(&pairs).unwrap();
        assert_eq!(options.tab, Some(AppTab::Device("fnirsi-ips3608")));
        let error = parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "settings")]).unwrap_err();
        let prefix =
            "BCP_TAB must be logs, a device id or its old name, not \"settings\"; devices: ";
        assert!(error.starts_with(prefix), "{error}");
        // Every device of the list, each old name in brackets after its id.
        for entry in devices() {
            let named = match entry.legacy {
                Some(legacy) => format!("{} ({})", entry.id, legacy.alias),
                None => entry.id.to_string(),
            };
            assert!(error.contains(&named), "{error}");
        }
    }

    #[test]
    fn bcp_tab_of_an_inactive_device_is_an_error() {
        let pairs = [
            ("BCP_DEMO", "1"),
            ("BCP_DEVICES", "fnirsi-ips3608"),
            ("BCP_TAB", "rigol"),
        ];
        assert_eq!(
            parse(&pairs).unwrap_err(),
            "BCP_TAB: rigol-dho924s is not active; active devices: fnirsi-ips3608"
        );
        let pairs = [
            ("BCP_DEMO", "1"),
            ("BCP_DEVICES", "fnirsi-ips3608,fnirsi-fnb58"),
            ("BCP_TAB", "hanmatek-hm310t"),
        ];
        assert_eq!(
            parse(&pairs).unwrap_err(),
            "BCP_TAB: hanmatek-hm310t is not active; active devices: fnirsi-ips3608, fnirsi-fnb58"
        );
    }

    #[test]
    fn a_state_for_no_active_device_is_an_error() {
        let with = |state: &'static str| {
            parse(&[
                ("BCP_DEMO", "1"),
                ("BCP_DEVICES", "fnirsi-ips3608"),
                ("BCP_STATE", state),
            ])
        };
        for state in ["scope-off", "meter-off", "supply-trip, wide"] {
            let token = state.rsplit(' ').next().unwrap();
            assert_eq!(
                with(state).unwrap_err(),
                format!(
                    "BCP_STATE: no active device takes \"{token}\"; active devices: fnirsi-ips3608"
                ),
                "{state}"
            );
        }
        assert_eq!(with("supply-off").unwrap().states, [DemoState::SupplyOff]);
        // Each state belongs to the kind of device that takes it.
        for (devices, state) in [
            ("rigol-dho924s", "scope-off"),
            ("rigol-dho924s", "armed"),
            ("hanmatek-hm310t", "supply-power"),
            ("fnirsi-ips3608", "supply-locked"),
            ("fnirsi-fnb58", "meter-armed"),
            ("fnirsi-fnb58", "meter-off"),
            ("rigol-dm858", "multimeter-off"),
            ("rigol-dm858", "multimeter-wide"),
            ("rigol-dm858", "multimeter-locked"),
            ("rigol-dm858", "multimeter-list"),
            ("rigol-dm858", "multimeter-console"),
        ] {
            let pairs = [
                ("BCP_DEMO", "1"),
                ("BCP_DEVICES", devices),
                ("BCP_STATE", state),
            ];
            assert!(parse(&pairs).is_ok(), "{devices} {state}");
        }
        for (devices, state) in [
            ("fnirsi-fnb58", "armed"),
            ("rigol-dho924s", "meter-armed"),
            ("fnirsi-fnb58", "multimeter-off"),
            ("fnirsi-fnb58", "multimeter-locked"),
            ("fnirsi-fnb58", "multimeter-list"),
            ("fnirsi-fnb58", "multimeter-console"),
        ] {
            let pairs = [
                ("BCP_DEMO", "1"),
                ("BCP_DEVICES", devices),
                ("BCP_STATE", state),
            ];
            assert!(parse(&pairs).is_err(), "{devices} {state}");
        }
    }

    #[test]
    fn the_old_ui_variable_names_no_new_one() {
        let error = refuse_old_variables(["HCP_UI".to_string()]).unwrap_err();
        assert!(
            error.contains("HCP_UI") && error.contains("Classic interface"),
            "{error}"
        );
        assert!(!error.contains("BCP_UI"), "{error}");
        let error = refuse_old_variables(["HCP_UI", "HCP_DEMO"].map(String::from)).unwrap_err();
        assert!(
            error.contains("BCP_DEMO") && !error.contains("BCP_UI"),
            "{error}"
        );
        assert!(!error.contains('\n'));
    }

    #[test]
    fn parses_state_tokens() {
        let options =
            parse(&[("BCP_DEMO", "1"), ("BCP_STATE", "wide, drawer,tab-device")]).unwrap();
        assert_eq!(
            options.states,
            vec![DemoState::Wide, DemoState::Drawer, DemoState::TabDevice]
        );
        assert!(parse(&[("BCP_DEMO", "1")]).unwrap().states.is_empty());
        // The starter devices and the multimeter, which the starter list does not have: a device
        // of every kind, so that every state finds one that takes it.
        let every_kind = "rigol-dho924s,hanmatek-hm310t,fnirsi-ips3608,fnirsi-fnb58,rigol-dm858";
        for (token, state) in DemoState::ALL {
            let pairs = [
                ("BCP_DEMO", "1"),
                ("BCP_DEVICES", every_kind),
                ("BCP_STATE", token),
            ];
            let options = parse(&pairs).unwrap();
            assert_eq!(options.states, vec![state], "{token}");
        }
        let locked = DemoState::ALL
            .iter()
            .find(|(token, _)| *token == "supply-locked");
        assert_eq!(locked, Some(&("supply-locked", DemoState::SupplyLocked)));
        // Every state has one token.
        for (token, state) in DemoState::ALL {
            let tokens = DemoState::ALL.iter().filter(|(_, other)| *other == state);
            assert_eq!(tokens.count(), 1, "{token}");
        }
    }

    /// `ids` in as few groups as fit the tab bar, `MAX_ACTIVE_DEVICES` each, dealt out in turn so
    /// that each has two or more where `ids` has two or more.
    fn tab_groups<'a>(ids: &[&'a str]) -> Vec<Vec<&'a str>> {
        use crate::ui::console::tab_bar::MAX_ACTIVE_DEVICES;
        let count = ids.len().div_ceil(MAX_ACTIVE_DEVICES);
        (0..count)
            .map(|first| ids.iter().copied().skip(first).step_by(count).collect())
            .collect()
    }

    #[test]
    fn the_groups_of_supplies_fit_the_tab_bar() {
        use crate::ui::console::tab_bar::MAX_ACTIVE_DEVICES;

        // Made-up lists of two ids up to three full bars and one more. A group is all a bench of
        // `Bench::with_devices` activates, so the bar takes it whole.
        let names: Vec<String> = (1..=3 * MAX_ACTIVE_DEVICES + 1)
            .map(|n| format!("made-up-{n:02}"))
            .collect();
        for len in 2..=names.len() {
            let ids: Vec<&str> = names[..len].iter().map(String::as_str).collect();
            let groups = tab_groups(&ids);
            assert_eq!(groups.len(), len.div_ceil(MAX_ACTIVE_DEVICES), "{len} ids");
            for group in &groups {
                let fits = (2..=MAX_ACTIVE_DEVICES).contains(&group.len());
                assert!(fits, "{len} ids: {group:?}");
            }
            // Each id in exactly one group.
            let mut grouped = groups.concat();
            grouped.sort_unstable();
            assert_eq!(grouped, ids, "{len} ids");
            if len <= MAX_ACTIVE_DEVICES {
                assert_eq!(groups, [ids], "{len} ids: one group, in their order");
            }
        }
    }

    #[test]
    fn supply_locked_locks_every_active_supply() {
        use crate::app::instrument::Instrument;
        use crate::ui::console::supply::instrument::Control;
        use crate::ui::console::testing::{Bench, TEST_PROFILE, TEST_PSU, supply_ids};

        let size = [1440.0, 900.0];
        let locked = [DemoState::SupplyLocked];
        let controls = |bench: &Bench| -> Vec<(&'static str, Control)> {
            let supplies = bench
                .app
                .instruments
                .iter()
                .map(|instrument| instrument.entry())
                .filter(|entry| entry.kind.supply().is_some());
            let ids = supplies.map(|entry| entry.id);
            ids.map(|id| (id, bench.inst(id).control)).collect()
        };
        // Every supply of the list and the test profiles, at once where they fit the tab bar,
        // else in as few groups as fit it (`tab_groups`); and the starter devices with a free and
        // an experimental extra one.
        let ids = supply_ids();
        let groups = tab_groups(&ids);
        let all: Vec<Bench> = groups
            .iter()
            .map(|group| Bench::with_devices(group, AppTab::Device(group[0]), size, &locked))
            .collect();
        let starter = Bench::scope(size, &locked);
        let free = Bench::with_extra(&TEST_PSU, size, &locked);
        let experimental = Bench::with_extra(&TEST_PROFILE, size, &locked);
        for bench in all.iter().chain([&starter, &free, &experimental]) {
            let controls = controls(bench);
            assert!(controls.len() >= 2, "{controls:?}");
            for (id, control) in controls {
                assert_eq!(control, Control::Locked, "{id}");
                assert!(bench.inst(id).readings_only(), "{id}");
            }
        }
        for (all, group) in all.iter().zip(&groups) {
            assert_eq!(all.app.instruments.len(), group.len());
        }
        // Each supply in one group.
        let mut grouped = groups.concat();
        grouped.sort_unstable();
        assert_eq!(grouped, ids);
        // Without the state the list's supplies and the made-up free one are free.
        let free = Bench::with_extra(&TEST_PSU, size, &[]);
        for (id, control) in controls(&free) {
            assert_eq!(control, Control::Free, "{id}");
        }
    }

    #[test]
    fn state_tokens_need_demo_mode_and_known_names() {
        assert!(parse(&[("BCP_STATE", "wide")]).is_err());
        let error = parse(&[("BCP_DEMO", "1"), ("BCP_STATE", "wide,sideways")]).unwrap_err();
        assert!(
            error.contains("sideways") && error.contains("scope-off"),
            "{error}"
        );
    }
}
