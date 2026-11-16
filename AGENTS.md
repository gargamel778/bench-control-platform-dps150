# AGENTS.md

benchControlPlatform is a desktop app (Rust 2024, eframe and egui 0.31, wgpu) that controls bench
instruments: a Rigol DHO924S oscilloscope, the power supplies Hanmatek HM310T and FNIRSI IPS3608
and the FNIRSI FNB58 USB meter, each on a fixed page. The binary is `bench-control-platform`.

## Commands
```bash
cargo build --locked
cargo test --locked parses_dev_options   # only the tests whose name contains the text
# The four checks of the pipeline (.gitlab-ci.yml); each has to pass:
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked                      # every test except the three hardware tests
cargo deny check licenses                # cargo-deny: cargo install cargo-deny --locked
```

Demo mode fills the app with fixed sample data and reaches no instrument; `BCP_DEMO=mixed` shows a
disconnected, a failed and a missing instrument. Add `BCP_CAPTURE`, so that the app quits by itself:

```bash
BCP_DEMO=1 cargo run                          # demo mode; it runs until you close the window
BCP_DEMO=1 BCP_DEVICES=fnirsi-ips3608,fnirsi-fnb58 cargo run   # only these tabs, in this order
mkdir -p target/captures
BCP_DEMO=1 BCP_TAB=fnirsi-ips3608 BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/fnirsi.png cargo run
scripts/screenshots.sh                        # remakes the four images in docs/images/
scripts/screenshots.sh --verify docs/images   # only checks their pixel size
```

- The capture cannot create its folder: without the `mkdir` the app prints
  `BCP_CAPTURE: cannot write ...` and exits with 1. It saves the window 1.5 s after the start and
  quits. Look at the PNG (read it as an image) before you say a page is right.
- `BCP_DEVICES` takes 1 to 5 device ids (`devices()`), also without `BCP_DEMO`; without it the tabs
  come from `active_devices` in the settings, else `STARTER`. `BCP_TAB` is an active device's id,
  its old name (`rigol`, `hanmatek`, `fnirsi`, `fnb58`) or `logs`. `BCP_STATE` takes comma-separated
  demo states (`DemoState::ALL` in `src/app/capture.rs`), for example `BCP_STATE=supply-trip`, each
  for an active device. Without `BCP_DEMO` these two, `BCP_WINDOW` and `BCP_CAPTURE` end the start
  with exit code 2; so does a wrong value of any of them, with one line.
- The pixel size follows the scale of the display the window opens on: `BCP_WINDOW=1440x900` gives a
  1440 x 900 PNG at scale 1, 2880 x 1800 at scale 2. Check `file target/captures/fnirsi.png` first.
- `scripts/screenshots.sh` needs an active display with scale 1 and at least 1440 x 900 points; it
  checks all four captures before it copies any of them.

## Map

`src/main.rs` reads the `BCP_` variables (`DevOptions`) and opens the window. Details, the imports
between the layers and the threads: [docs/architecture.md](docs/architecture.md).

| Folder | Contents |
|---|---|
| `src/transport/` | `tcp.rs` (`TcpConnection`), `serial.rs` (`SerialTransport`, the `Transport` trait, `open_port`), `hid.rs` (`HidPort`, the `ReportPort` trait) |
| `src/protocol/` | `scpi.rs` (`ScpiClient`), `modbus.rs` (`ModbusClient`; `FakeTransport` and `FakeModbusDevice` in test builds), `fnirsi.rs` (IPS3608 frames), `fnb58.rs` (FNB58 reports) |
| `src/devices/` | `mod.rs`: the device list (`devices()`: the `DRIVERS` and an entry per profile, by id; `find(id)`; `PROFILE_LEGACY`, the HM310T's old names; `STARTER`, the tabs, in order, when neither `BCP_DEVICES` nor `active_devices` names a device); a folder per driver (`rigol`, `fnirsi` is the IPS3608, `fnb58`, `sim_psu` the simulated supply `sim-psu`): `mod.rs` (its `ENTRY`, a `DeviceEntry`; a supply's names its driver: `connect`, `demo` and the `revision`, raised when the driver's writes change), `model.rs`, `driver.rs`; the scope and the meter `runtime.rs` (their worker thread) and `demo.rs` (their demo data), the FNB58 also `recorder.rs`; the IPS3608 `supply.rs` (`INFO`, `connect`, the driver behind the supply contract) and `demo.rs` (`SupplyDemo`); `sim_psu` has that contract code in `driver.rs`, the supply in memory in `model.rs`, and `demo.rs`; `hm310t_profile.rs` (tests) pins the HM310T's bytes of before |
| `profiles/`, `build.rs` | a supply profile per file, `<id>.toml` (the HM310T's); `build.rs` checks each with `src/kinds/supply/profile/format.rs` (a broken one fails the build) and writes the list the app includes (`profiles()`); the format: [docs/profiles.md](docs/profiles.md) |
| `src/guards.rs` | test builds: the guard rails of the device list (see the definition of done) |
| `src/kinds/` | `supply/`: the supply kind; `mod.rs` the contract `SupplyDriver`, `model.rs` `SupplyInfo`, `SupplyData` and the other shared types, `worker.rs` the one worker of every supply (`SupplyHandle`), `demo.rs` (`SupplyDemo`, `history`), `profile/` the profile format and its checks (`format.rs`), `Profile` and `profiles()` (`mod.rs`) and the profile engine (`engine.rs`, `ProfileSupply`) |
| `src/app/` | `mod.rs`: the shell `BenchControlApp`, no device state (`instruments`: one per active device, in tab order, built by kind in `instrument_for`), the event draining, the settings save; `instrument.rs` (the `Instrument` trait, the `Shell` it lends: the log, the settings flag, the save dialog and its folder, whether a page is shown), `demo.rs` (the shell calls each instrument's `apply_demo` in tab order), `capture.rs` |
| `src/ui/console/` | the pages (`scope/`, `supply/`, `meter/`, `logs.rs`; the scope's, the supply's and the meter's `mod.rs` give their tab's `summary`, `scope/texts.rs` the scope's number texts, `scope/instrument/` the `ScopeInstrument`, `supply/instrument.rs` the `SupplyInstrument` (a supply's handle, data, history, page state, settings), `meter/instrument.rs` the `MeterInstrument`), `tab_bar.rs`, `status_bar.rs`, `theme.rs`, `controls.rs`, `widgets.rs`, helpers; `testing.rs` in test builds |
| `src/core/` | `settings.rs` (`settings.toml`), `logging.rs` (`LogStore`), `types.rs` (`AppTab`: `Device(id)` or `Logs`; `ConnectionState`; `Wake`, the callback a worker wakes the UI with), `worker.rs` (`WorkerHandle`, the one handle of every worker; `RigolRuntimeHandle`, `Fnb58RuntimeHandle` and `SupplyHandle` are its aliases, each with its `spawn`) |

## Hard rules
- The UI thread never talks to an instrument. All instrument I/O runs on the instrument's worker
  thread (`runtime.rs`; a supply's: `src/kinds/supply/worker.rs`); its instrument sends it commands
  over a channel and drains its events every frame with `try_recv`. The UI thread does local file
  work (it copies, loads and saves `settings.toml`, writes a fetched screenshot on "Save PNG" and,
  in demo mode, the `BCP_CAPTURE` PNG) and blocks in the native save dialog (`pick_save_file`). Add
  no other blocking call to it.
- Protocol details (frames, registers, SCPI commands) stay in `src/protocol/`, `src/devices/`,
  `profiles/` and the profile engine in `src/kinds/supply/profile/`. `src/app/`, `src/ui/` and
  `src/core/` import nothing from `crate::protocol`: they send typed commands (`RigolCommand`,
  `SupplyCommand`, `Fnb58Command`), and the SCPI console sends the text the user typed.
- Pages draw from their instrument, which `drain` fills from its worker's events, and write its
  fields directly (settings, inputs, view flags). Only an instrument sends to its worker; the
  scope's and the meter's handle is private: their pages call the instrument.
- Colours and fonts come from `theme.rs` (`palette()`, `channel_color`, `font`, the egui style); add
  no colour literal outside it (the one drawn today: the white knob of `controls::switch`). New
  controls come from `controls.rs` (fixed size, named: `controls::id(name)`) and `widgets.rs`;
  egui's own widgets remain in the tab bar (Connect or Scan, Logs, All outputs off), on the Logs
  page (Clear, Copy All), in the connection fields of the scope and supply pages and in the SCPI
  input. The scope, supply and meter pages keep their regions and breakpoints in their `layout.rs`.
- Demo mode never reaches a device, neither reads nor writes the settings, opens no file dialog:
  `BenchControlApp::new` gives every instrument an idle handle (`WorkerHandle::idle()`, no thread).
- Nothing switches an output without a user action. `Write::Output` is sent only by a click on a
  supply's output switch and by "All outputs off"; a memory recall sets voltage and current only.
  No write leaves the app for a supply in readings only; "All outputs off" skips it and names it.
- Hardware tests are `#[ignore]` (three today) and only read or restore what they change: the
  IPS3608 test refuses to run with the output on and restores the voltage it nudges; the two FNB58
  tests only read from the meter. Never run `--ignored` without the instrument and its owner; the
  commands are in [the manual](docs/manual/README.md#hardware-tests).
- Tests reach neither the real settings nor the save dialog: test builds keep `settings.toml` in the
  temporary directory; a test answers the dialog with `save_file_answer`, else opening it panics.
- Start the app only in demo mode, also with `BCP_DEVICES`. A normal start loads the user's
  `settings.toml`, saves it when a setting changes, and starts the workers of the active devices.

## Reuse before you write
- Transports: `Transport` (`src/transport/serial.rs`) with `FakeTransport` and the register map
  `FakeModbusDevice` (`src/protocol/modbus.rs`, test builds); `open_port` for a raw serial port;
  `ReportPort` (`src/transport/hid.rs`); `TcpConnection` (`src/transport/tcp.rs`). The IPS3608 tests
  share `FakePort` (`devices::fnirsi::fake`), the FNB58 driver tests have their own; the scope
  worker's tests talk to `FakeScope` (`devices::rigol::fake`), a scope on a local TCP port.
- Protocol clients: `ScpiClient` (`src/protocol/scpi.rs`), `ModbusClient` (`src/protocol/modbus.rs`).
- Workers: `WorkerHandle` (`src/core/worker.rs`; `probe()` in tests), `Wake` (`src/core/types.rs`).
- Controls (`src/ui/console/controls.rs`): `button`, `switch`, `toggle`, `stepper`, `value_field`,
  `dropdown`, `segmented`, `tabs`, `menu` and more. Widgets (`src/ui/console/widgets.rs`): `chip`,
  `dot`, `region`, `kv_row`, `connection_box` and more.
- In `src/ui/console/`: `format.rs` (number formats, `parse_value` for typed values), `axis.rs`
  (trend axes), `plotting.rs` (trend plots), `arming.rs` (click hold, two-click arming).
- The supply page: `supply::show(inst, shell, ctx)` serves every supply from `SupplyInfo` and
  `SupplyData`. `supply::instrument::SupplyInstrument` holds the state, draws the page and sends a
  command per `SupplyAction` (`Instrument::show`, `act`); its `SupplyDriver` runs on `SupplyHandle`.
- `src/ui/console/testing.rs`: `Bench` runs the whole app on a page without a window; a test clicks
  a control by its name and reads what went to a worker. `Bench::with_extra(&TEST_PSU, ..)` adds a
  made-up supply without a port; `Bench::with_devices(ids, ..)` activates exactly `ids`.

## You want to add a supply

A Modbus RTU supply with plain registers is a profile, no code: `profiles/<id>.toml`, a copy of
`profiles/hanmatek-hm310t.toml`, and `docs/devices/<id>.md` with its head table, as in
`docs/devices/hanmatek-hm310t.md`; [docs/profiles.md](docs/profiles.md) has every key, the reads and
the writes. A supply with its own protocol is a driver: copy `src/devices/sim_psu/`: `mod.rs` holds
its `ENTRY` (a `DeviceEntry` of `Kind::Supply`) and a test through the worker, `model.rs` the supply
in memory, `driver.rs` its `INFO`, `connect` and the `SupplyDriver` impl, `demo.rs` its
`SupplyDemo`. Then two lines in `src/devices/mod.rs`, `pub mod <folder>;` and `<folder>::ENTRY,` in
id order, and its doc page, as `docs/devices/sim-psu.md`. Either way replace the copied status:
`status = "experimental"` or `Status::Experimental` in its `ENTRY`; it starts in readings only until
unlocked. `BCP_DEMO=1 BCP_DEVICES=<id> cargo run` shows it. For free, through `supply_ids()` and
`src/guards.rs`: the page fit at every size and scale, the region checks, the name and import scans,
the contract checks and the output-safety test; a profile also runs through the worker.

Another kind of instrument, and so another scope or meter, needs a page of its own with its
instrument next to it, as the FNB58's `src/ui/console/meter/` (the page; `instrument.rs`: the
`Instrument` impl, its private handle, demo and states), its device folder (model, runtime, demo
data), a `Kind` in `src/devices/mod.rs`, one arm in `instrument_for` (`src/app/mod.rs`), its
`DemoState`s (`src/app/capture.rs`) and its probe in `testing.rs`. [Rules](CONTRIBUTING.md#devices).

## Definition of done
- The four checks pass, among them the guard rails: ids, doc heads, README rows, profile reference,
  supply contracts, the shell naming no device, pages importing only their own, no egui in workers.
- A capture of every page the change touches, in the demo states it changes, looked at.
- `README.md`, `docs/manual/`, `docs/devices/`, `docs/profiles.md` and `CHANGELOG.md` are true for
  the change (a new device gets no README row; its `CHANGELOG.md` line is the maintainer's).
- New text is English with ASCII punctuation (`-`, `->`, straight quotes); only the degree sign
  stays where the app shows it. A commit message is one plain sentence without prefix or trailer.

## What an agent cannot do

An agent cannot confirm that a device works. The person with the instrument does, in the merge
request, with the `Device` template (`.gitlab/merge_request_templates/Device.md`): what was tried on
the hardware, a capture with the real device, the source of the protocol knowledge and the captured
bytes (a driver's test, a profile's debug log). Without all of it the device is `experimental`.
