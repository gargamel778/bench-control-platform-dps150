//! Developer options read from the `BCP_` environment variables: a demo mode
//! with fixed sample data and a one-shot capture of the window to a PNG file.
//! Both exist so the UI can be checked without instruments.

use std::path::PathBuf;

use eframe::egui::{self, Context};

use crate::core::types::AppTab;
use crate::devices;

/// Time the UI gets to settle before the capture.
const CAPTURE_AFTER_SECS: f64 = 1.5;

/// Data set of the demo mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoVariant {
    /// All four instruments connected.
    Connected,
    /// The scope connected with one failed read, one supply disconnected,
    /// one supply failed to connect, no meter found.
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
}

impl DemoState {
    /// The `BCP_STATE` token of every state.
    pub const ALL: [(&'static str, DemoState); 22] = [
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
        ("meter-off", DemoState::MeterOff),
        ("meter-idle", DemoState::MeterIdle),
        ("meter-wide", DemoState::MeterWide),
        ("meter-cleared", DemoState::MeterCleared),
        ("meter-armed", DemoState::MeterArmed),
    ];
}

/// Options from the `BCP_*` environment variables. One of the six variables
/// of the project's old name ends the start (see `refuse_old_variables`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DevOptions {
    pub demo: Option<DemoVariant>,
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
    /// counts as unset. Everything but `BCP_DEMO` is only accepted in demo
    /// mode, so a stray variable can never redirect or close a normal run.
    pub fn parse(get: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let get = |key: &str| get(key).filter(|value| !value.trim().is_empty());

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
        let tab = match get("BCP_TAB") {
            None => None,
            Some(token) => Some(parse_tab(&token).ok_or_else(|| {
                format!("BCP_TAB must be rigol, hanmatek, fnirsi, fnb58 or logs, not \"{token}\"")
            })?),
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
            tab,
            window,
            capture,
            states,
        })
    }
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

/// `logs`, or the `Legacy::alias` of a device of the list.
fn parse_tab(token: &str) -> Option<AppTab> {
    if token == "logs" {
        return Some(AppTab::Logs);
    }
    devices::devices()
        .iter()
        .find(|entry| entry.legacy.is_some_and(|legacy| legacy.alias == token))
        .map(|entry| AppTab::Device(entry.id))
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

    use super::{DemoVariant, DevOptions, refuse_old_variables};
    use crate::core::types::AppTab;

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
        ])
        .unwrap();
        assert_eq!(options.demo, Some(DemoVariant::Connected));
        assert_eq!(options.tab, Some(AppTab::Device("fnirsi-ips3608")));
        assert_eq!(options.window, Some([1200.0, 740.0]));
        assert_eq!(options.capture, Some(PathBuf::from("/tmp/x.png")));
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
        assert_eq!(parse(&[]).unwrap(), DevOptions::default());
        assert!(parse(&[("BCP_CAPTURE", "/tmp/x.png")]).is_err());
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_WINDOW", "wide")]).is_err());
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "settings")]).is_err());
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "overview")]).is_err());
        // Today's five tokens only: no id, no stored name.
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "fnirsi-ips3608")]).is_err());
        assert!(parse(&[("BCP_DEMO", "1"), ("BCP_TAB", "Fnirsi")]).is_err());
        assert!(parse(&[("BCP_TAB", "fnirsi")]).is_err());
        assert!(parse(&[("BCP_DEMO", "yes")]).is_err());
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
        use super::DemoState;
        let options =
            parse(&[("BCP_DEMO", "1"), ("BCP_STATE", "wide, drawer,tab-device")]).unwrap();
        assert_eq!(
            options.states,
            vec![DemoState::Wide, DemoState::Drawer, DemoState::TabDevice]
        );
        assert!(parse(&[("BCP_DEMO", "1")]).unwrap().states.is_empty());
        for (token, state) in DemoState::ALL {
            let options = parse(&[("BCP_DEMO", "1"), ("BCP_STATE", token)]).unwrap();
            assert_eq!(options.states, vec![state], "{token}");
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
