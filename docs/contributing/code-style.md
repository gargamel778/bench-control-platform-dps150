# Code style

What `cargo fmt` and clippy do not check. Each rule names its example in
the tree: follow the example. Where older code breaks a rule, the rule says
so; new code follows the rule, not the older code.

Rules that live elsewhere:

- the hard rules (threads, layers, pages, demo mode, outputs, tests):
  [AGENTS.md](../../AGENTS.md#hard-rules);
- what each layer may import:
  [docs/architecture.md](../architecture.md#what-each-layer-imports);
- which files a profile or a driver adds or changes:
  [AGENTS.md](../../AGENTS.md#you-want-to-add-a-device);
- a device's status, its `revision`, the captured bytes and the credits it
  needs: [CONTRIBUTING.md](../../CONTRIBUTING.md#devices).

## A device's files

A device's folder in `src/devices/` holds its files from this list, each
with one job. `src/devices/sim_psu/` has four of them: `mod.rs`,
`model.rs`, `driver.rs` and `demo.rs`; a new supply driver starts as a copy
of it.

- `mod.rs`: the module list (`pub mod model;` and so on), the `ENTRY` of the
  device list, and what the list takes from the folder
  (`pub use driver::{INFO, connect};` in `src/devices/sim_psu/mod.rs`). The
  `ENTRY` writes its id as a literal on a line of its own, `id: "<id>",`:
  `device_folders()` in `src/guards.rs` finds the id by that line, and a
  constant in its place fails `cargo test`.
- `model.rs`: the instrument's values and snapshots, and the decoding of a
  whole reply into a snapshot; no I/O. `SimSupply` in
  `src/devices/sim_psu/model.rs` is the supply in memory;
  `FnirsiSnapshot::from_dump` in `src/devices/fnirsi/model.rs` decodes the
  IPS3608's state dump.
- `driver.rs`: the instrument's operations over a port type parameter, as
  `FnirsiIps3608<P: Read + Write>` in `src/devices/fnirsi/driver.rs`. Its
  tests put a fake port in the parameter's place; `FnirsiIps3608::connect`
  opens the real one with `open_port` (`src/transport/serial.rs`). The
  FNB58's driver takes its port the same way (`Fnb58<P: ReportPort>` in
  `src/devices/fnb58/driver.rs`). A SCPI instrument on the network takes a
  `ScpiClient` instead, which holds a `TcpConnection`
  (`src/protocol/scpi.rs`), as `Dho900` in `src/devices/rigol/driver.rs`
  does. The driver's own test answers it from an inline `TcpListener` on a
  local port, in that file; `FakeScope` (`src/devices/rigol/fake.rs`)
  serves the scope worker's tests in `src/devices/rigol/runtime.rs`. Or the
  folder's fake serves both, as `FakeMultimeter`
  (`src/devices/rigol_dm858/fake.rs`) serves the tests of `RigolDm858` in
  `src/devices/rigol_dm858/driver.rs` and those of its worker: then a
  driver test and a worker test talk to the same instrument.
- The supply contract code: `INFO`, `connect`, the `SupplyDriver` impl and
  the one conversion into `SupplyData`. A new supply driver keeps it in
  `driver.rs`, as `src/devices/sim_psu/driver.rs` does. Only when the
  protocol code is large does the contract code move to `supply.rs`, next
  to a `driver.rs` that speaks the protocol, as in the IPS3608's folder
  (`src/devices/fnirsi/supply.rs`).
- `demo.rs`: what the device shows in demo mode, data only: no I/O, no
  thread. `demo()` in `src/devices/sim_psu/demo.rs` gives the Sim PSU's
  `SupplyDemo`.
- `runtime.rs`: the worker thread of a scope, a meter or a multimeter
  (`src/devices/rigol/runtime.rs`, `src/devices/fnb58/runtime.rs`,
  `src/devices/rigol_dm858/runtime.rs`). A supply has none: the one supply worker, `src/kinds/supply/worker.rs`, runs every
  supply through its contract.
- A fake of the port for the folder's tests, in test builds only: a
  `#[cfg(test)] pub(crate) mod fake` in `mod.rs` (`FakePort` in
  `src/devices/fnirsi/mod.rs`), or a file `fake.rs` that `mod.rs` declares
  with `#[cfg(test)] pub(crate) mod fake;` (`FakeScope` in
  `src/devices/rigol/fake.rs`, `FakeMultimeter` in
  `src/devices/rigol_dm858/fake.rs`).
- A file for a job of its own is named by the job: the FNB58's CSV
  recording is `src/devices/fnb58/recorder.rs`.

Tests stand in a `#[cfg(test)] mod tests {` at the end of the file they
test. Only these scans stop at that line (`production_part` in
`src/guards.rs`): `the_shell_names_no_device`, the device and transport
imports of `src/app/` (in `no_device_folder_imports_another`),
`a_device_page_imports_only_its_own_device`,
`the_shared_interface_imports_no_device`, `no_worker_names_egui` and
`the_supply_page_and_the_supply_code_name_no_device`
(`src/ui/console/supply/mod.rs`); to them, test code anywhere else is
production code. Every other scan reads the tests too: a device folder's
imports and the layer bans in `no_device_folder_imports_another`, the
protocol ban of `src/app/` included, and
`ui_imports_neither_protocol_nor_transport`. So a driver's tests use no
other device's fake either. A new supply driver keeps its test of
the whole supply through the worker in `mod.rs`, as
`sim_psu_runs_end_to_end_through_the_worker` in
`src/devices/sim_psu/mod.rs` (the IPS3608 keeps its own in
`src/devices/fnirsi/supply.rs`).

A new folder is the device's id with `_` for `-`: the id `sim-psu` has the
folder `src/devices/sim_psu/`. The test
`the_drivers_are_listed_in_id_order_and_named_by_id` in `src/guards.rs`
checks it; only the three older folders `fnb58`, `fnirsi` and `rigol` keep
their names (`OLD_FOLDERS` there).

A new driver keeps its protocol in its own folder, in `driver.rs`: each
command, its bytes and the parse of its reply, as `Dho900` keeps its SCPI
commands and the parsers of their replies (`parse_identity_response` in
`src/devices/rigol/driver.rs`). The values a parse yields, and a snapshot
decoded from a whole reply (`FnirsiSnapshot::from_dump`), sit in
`model.rs`. The IPS3608 and the FNB58 keep their frame code in
`src/protocol/` (`fnirsi.rs` builds the requests and parses the frames,
`fnb58.rs` builds and decodes the reports) and in their `driver.rs` what to
send when and the wait for its reply (`read_register` in
`src/devices/fnirsi/driver.rs`). `src/protocol/` holds those four formats
(`scpi.rs`, `modbus.rs`, `fnirsi.rs`, `fnb58.rs`) and, later, a format that
more than one device speaks. A new file there needs a line in
`src/protocol/mod.rs`, a central file, which a supply driver's merge
request does not change ([AGENTS.md](../../AGENTS.md#you-want-to-add-a-device)).

## Names

- **Ids.** A device's id is its maker and its model in lower case, in kebab
  case: `fnirsi-ips3608`, `rigol-dho924s`, `hanmatek-hm310t` (the simulated
  supply is `sim-psu`). A profile's id is also its file name without
  `.toml` (`profiles/hanmatek-hm310t.toml`; the key `id` in
  [the profile format](../profiles.md#the-format-version-1)). An id never
  changes once used: the settings keep a device's values under it, in its
  table `[devices.<id>]`, and `active_devices`, `tab` and `BCP_DEVICES` name
  devices by it. The doc comment of `DeviceEntry::id` in
  `src/devices/mod.rs` says so; `ids_are_unique_kebab_case_and_sorted` in
  `src/guards.rs` checks the form.
- **No device prefix inside a device's folder.** The folder names the
  device: `sim_psu::INFO`, `fnirsi::connect`. A page folder is named by its
  kind (`src/ui/console/scope/`), and its items take no device prefix
  either: 0.9.0 dropped the `rigol_` prefixes of the scope's functions when
  they moved from the shell into the scope's instrument, `set_rigol_value`
  became `set_value` in `src/ui/console/scope/instrument/view.rs`. Older
  types of the device folders still carry a prefix (`RigolSnapshot` and
  `RigolCommand` in `src/devices/rigol/`, `FnirsiSnapshot` in
  `src/devices/fnirsi/model.rs`); a new folder does not copy that.
- **The driver's type** is the one name that names the instrument: its
  maker and its model in CamelCase, as `FnirsiIps3608` in
  `src/devices/fnirsi/driver.rs`. `Fnb58` and `Dho900` are older forms.
- **Units in names.** Voltage, current, power and temperature are in V, A,
  W and degree C, and their names carry no unit: `voltage` in `SupplyData`
  (`src/kinds/supply/model.rs`), `temperature` in `FnirsiSnapshot`
  (`src/devices/fnirsi/model.rs`); `src/protocol/fnirsi.rs` calls them
  engineering units. Any other unit ends the name: `energy_wh` and
  `charge_ah` (`Totals` in `src/kinds/supply/model.rs`), `timeout_ms`
  (`RigolConfig` in `src/devices/rigol/model.rs`, and a supply's connection
  value in `src/devices/fnirsi/supply.rs`), `trend_window_s`
  (`src/ui/console/meter/instrument.rs`), `waveform_rate_hz`
  (`src/ui/console/scope/instrument/view.rs`), `LOAD_OHMS`
  (`src/devices/sim_psu/model.rs`). A `Duration` carries its unit and needs
  none: `POLL_INTERVAL` in `src/kinds/supply/worker.rs`. Older names break
  the rule both ways (`level_volts` and `sample_rate` in
  `src/devices/rigol/model.rs`); a new name does not copy them.
- **Tests as sentences.** A test's name says what holds, as a sentence in
  snake case: `sim_psu_runs_end_to_end_through_the_worker`
  (`src/devices/sim_psu/mod.rs`), `a_recall_sets_voltage_and_current_only`
  (`src/devices/sim_psu/driver.rs`).
- **Where a test's bytes come from.** A test built from an instrument's
  bytes says where they come from at the end of its name, but for a supply
  driver's test through the worker, which keeps its fixed name
  ([step D5 of the recipe](adding-a-device.md#way-2-a-driver)).
  `_captured_from_<model>`: bytes read from the instrument, as in
  `accepts_info_report_captured_from_fnb58` (`src/protocol/fnb58.rs`) and
  `decodes_dump_captured_from_ips3608` (`src/devices/fnirsi/model.rs`).
  `_as_<source>_documents`: bytes written from a protocol document, where
  `<source>` names it, for example `the_manual`, as in
  `takes_the_short_spelling_of_no_value_as_the_programming_guide_documents`
  (`src/devices/rigol_dm858/driver.rs`). Bytes that no source gives, such as malformed input a
  test makes up, take no suffix, and the test's name says what it feeds:
  `resyncs_after_bad_checksum` (`src/protocol/fnirsi.rs`),
  `rejects_short_dump` (`src/devices/fnirsi/model.rs`). Which of the two
  sources a status needs is a rule of
  [CONTRIBUTING.md](../../CONTRIBUTING.md#devices).

## Errors and log lines

- A supply driver's error is `SupplyError(pub String)`
  (`src/kinds/supply/mod.rs`), and its text is what the user reads: a failed
  write's text becomes the device's line on the Logs page, a failed
  poll's text a `SupplyEvent::PollFailed`, logged as an error, and a
  failed connect's or the third failed poll's in a row its connection
  state, which is logged as an error (`src/kinds/supply/worker.rs`). Write it for the person at the bench:
  what failed, with the value or the part. Examples in
  `src/devices/sim_psu/driver.rs`: `"The Sim PSU has no buzzer"` and
  `"invalid {what} value {value}: expected a finite, non-negative number"`.
- A driver with an error type of its own turns it into that text with
  `From`: `DeviceError` in `src/devices/fnirsi/driver.rs` (its texts through
  `thiserror`) and `impl From<DeviceError> for SupplyError` in
  `src/devices/fnirsi/supply.rs`, so that `?` works in the contract code.
- A line of the Logs page goes through
  `Shell::record(source, level, message)` (`src/app/instrument.rs`), with
  the device's id as the source: `let source = self.entry.id;` in `drain` of
  `src/ui/console/supply/instrument.rs`. The shell's own lines have the
  source `"app"` (`src/app/mod.rs`). A worker records no line of the Logs
  page itself: it sends an event, and its instrument records it in `drain`.
- The level follows how a line reaches the instrument. Whatever a worker
  sends as a notice is a `LogLevel::Info` line, a failure included: each
  instrument's `drain` records at `Info` its worker's `SupplyEvent::Notice`
  (`"Refresh failed: {error}"` in `src/kinds/supply/worker.rs`, a refused
  write too), `Fnb58Event::Notice` (`"USB HID scan failed: {error}"` in
  `src/devices/fnb58/runtime.rs`) and `RigolEvent::Notice`
  (`"Waveform export failed: {error}"` in `src/devices/rigol/runtime.rs`).
  `LogLevel::Error` is for a failure reported as a typed error: a
  connection's, `ConnectionState::Error`, in all four instruments; the
  scope worker's `WaveformError`, `ScreenshotError` and a `ConsoleResult`
  with an error, and the multimeter worker's `Console` with an error
  (`"{line}: {error}"`; a reply goes at `Info`, as the scope's); the supply worker's `PollFailed` (`"Poll failed: {error}"`
  in `src/ui/console/supply/instrument.rs`); the multimeter worker's
  `PollFailed`
  (`"Reading failed: {error}"` in
  `src/ui/console/multimeter/instrument.rs`); and the scope instrument's
  own failed decode or save of a screenshot
  (`src/ui/console/scope/instrument/`). `LogLevel::Warn` is for
  an instrument's own line on what the user has to act on or what did not
  take effect (`"Choose a serial port for the {} first."` and a value the
  supply did not confirm within 3 s, in
  `src/ui/console/supply/instrument.rs`; the multimeter worker's
  `NotTaken`, `"The multimeter did not take {what}"`, and a late reply
  its console dropped, in `src/ui/console/multimeter/instrument.rs`). A new kind's worker reports a
  failure the user has to see as a typed error event, logged at `Error`, as
  the scope's `WaveformError` and the multimeter's `PollFailed`.
- The terminal's log is `tracing`, filtered by `RUST_LOG`. A driver traces
  each frame it sends at `debug`:
  `tracing::debug!(frame = %format_bytes(frame), "FNIRSI TX")` in
  `src/devices/fnirsi/driver.rs`; the Modbus client traces each request
  with its reply in `src/protocol/modbus.rs`.

## Comments and doc comments

- A file starts with a `//!` that says what it holds, as every file of
  `src/devices/sim_psu/` does. A few older files have none yet, among them
  the `mod.rs` of the three older device folders and `src/core/types.rs`.
- A `///` on an item says what it is or what it promises:
  `/// A failed read or write: the driver's error text.` on `SupplyError`
  in `src/kinds/supply/mod.rs`.
- A comment says why, in words:
  `// No port and no number: Connect needs nothing.` in
  `src/devices/sim_psu/driver.rs`.
- A comment cites no planning document: no number of a milestone, a task, a
  ruling or a deviation, and no file the repository does not have. The test
  `no_tracked_text_cites_an_internal_plan` in `src/guards.rs` fails on such
  a number in the code, `build.rs`, the profiles, the docs and
  `CHANGELOG.md`.
- Code without a production caller gets
  `#[cfg_attr(not(test), expect(dead_code, reason = "..."))]` with its
  reason in words, as `Status::label`, `Kind::label` and
  `DeviceEntry::transport` in `src/devices/mod.rs`. Once the code gets a
  caller, the expectation is unfulfilled and clippy (`-D warnings`) fails,
  so the attribute cannot outlive its reason. The app is a binary crate,
  so this holds for a field, a variant or a method that only a later
  commit uses: a driver before its worker, an event nobody sends yet. The
  commit that gives it a production caller removes the attribute. What the
  lint counts as used decides where the attribute goes: a derived
  `PartialEq` reads every field (only derived `Clone` and `Debug` do not),
  so a field of a `PartialEq` type never warns; and an item under
  `expect(dead_code)`, also a module line such as `pub mod driver;`, keeps
  alive what it calls, so a method only that code calls needs no attribute
  of its own. Older code has a bare `#[allow(dead_code)]`
  (`src/devices/rigol/model.rs`, `src/ui/console/theme.rs`); do not copy
  it.
- `#[rustfmt::skip]` only where a list keeps one entry per line, with a
  comment that says so: `DRIVERS` in `src/devices/mod.rs`, where a new
  driver adds one line and the guards read the lines, and the tables of
  cases in the tests of `src/kinds/supply/profile/mod.rs`.

## Text

For code, comments, docs, log lines, error texts and commit messages:

- English.
- ASCII punctuation: `-` and `->`, straight quotes `"` and `'`. Units and
  ranges in letters: `format!("{LOAD_OHMS:.0} ohm")` in
  `src/devices/sim_psu/driver.rs`, "M1 to M6" in
  `profiles/hanmatek-hm310t.toml`.
- The degree sign only where the app shows it: the meter's temperature,
  `"\u{00B0}C"` in `src/ui/console/meter/readouts.rs`.
- A few older comments still have other marks
  (`src/devices/rigol/runtime.rs`); do not copy them.
- No number of a planning document (see
  [Comments and doc comments](#comments-and-doc-comments)).

## Commits and merge requests

- A commit message is one plain English sentence in the imperative: no
  prefix such as `feat:`, no full stop, no body, no trailer (no co-author
  line). An example from `git log --oneline`: "Add the simulated supply
  sim-psu".
- A merge request for a new or changed device takes the template
  `.gitlab/merge_request_templates/Device.md`, every other merge request
  `.gitlab/merge_request_templates/Default.md`. What the `Device` template
  asks for, and when a device counts as `verified`:
  [CONTRIBUTING.md](../../CONTRIBUTING.md#devices).
- The four checks pass before it: [testing.md](testing.md#the-four-checks).
