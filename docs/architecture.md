# Architecture

How the code is built today. `src/main.rs` reads the developer options (`DevOptions::from_env`),
opens the window (wgpu, at least 1200 x 740 points) and creates `BenchControlApp`. The rest lives
in seven folders; the guards, tests of the device list, the layers and the docs, in `src/guards.rs`.

## Layers

| Folder | Contents |
|---|---|
| `src/transport/` | `tcp.rs`: `TcpConnection`. `serial.rs`: `SerialTransport`, the `Transport` trait and `open_port`. `hid.rs`: `HidPort` and the `ReportPort` trait, so that drivers can be tested with fakes |
| `src/protocol/` | `scpi.rs`: `ScpiClient`, bound to `TcpConnection`. `modbus.rs`: Modbus RTU, `ModbusClient<T: Transport>`, with a `FakeTransport` in test builds. `fnirsi.rs`: the DPS-150 frames of the IPS3608. `fnb58.rs`: the FNB58's 64-byte HID reports |
| `src/devices/mod.rs` | The device list: `devices()` holds each driver folder's `ENTRY` (`DRIVERS`) and an entry per profile of `profiles()` (`profile_entry`, with its old names from `PROFILE_LEGACY`), in the order of the ids; `find(id)`; `STARTER`, the tabs when neither `BCP_DEVICES` nor `active_devices` names others, in tab order. A `DeviceEntry` has `id` (`fnirsi-ips3608`), `name`, `maker`, `kind` ([Kinds](#kinds); a supply's `SupplyEntry` holds its `SupplyInfo` and its `source`: a driver of its folder, `Source::Driver` with `connect`, `demo` and `revision`, or a profile, `Source::Profile`, whose entry `profile_entry` builds from the profile's texts and `SupplyInfo`; the entry gives the worker's `connector()`, the `demo()` and the `mark()`, `revision <n>` or the profile's mark), `transport` (the README's text), `status` and `legacy` (its old tab names, its `BCP_TAB` token, its flat settings keys) |
| `src/devices/<device>/` | `rigol`, `fnirsi` (the IPS3608) and `fnb58`, each with `mod.rs` (its `ENTRY`), `model.rs` (snapshots and values) and `driver.rs` (the instrument's operations: `Dho900` over `ScpiClient`, `FnirsiIps3608<P: Read + Write>` on the serial port, `Fnb58<P: ReportPort>`; the tests of the last two use fake ports, one Rigol driver test talks to a fake scope on a local TCP port); the scope and the meter also have `runtime.rs` (their worker thread) and `demo.rs` (their demo data, data only), the FNB58 `recorder.rs` (the CSV recording); the IPS3608 has `supply.rs` (`INFO`, `connect` and the driver behind the supply contract) and `demo.rs` (its `SupplyDemo`). `sim_psu` is the simulated supply `sim-psu`, the one a driver copies: `mod.rs` (its `ENTRY`), `model.rs` (`SimSupply`, the supply in memory), `driver.rs` (`INFO`, `connect` and `SupplyDriver` on `SimSupply`) and `demo.rs`. The supply worker calls every supply's driver through `SupplyDriver`. `src/devices/hm310t_profile.rs` (tests only) pins the bytes and the data of the HM310T's hand-written driver of before and checks its profile against them |
| `profiles/`, `build.rs` | A supply profile per file, `<id>.toml` (today the HM310T's); every key, the reads and the writes: [profiles.md](profiles.md). `build.rs` includes `src/kinds/supply/profile/format.rs`, runs `read` on each file (a problem fails the build with the file and the key) and writes `FILES` into `OUT_DIR`, which `profile/mod.rs` includes |
| `src/kinds/` | `supply/`: the supply kind: the contract `SupplyDriver`, `SupplyInfo` (which also says what a supply lacks: `missing` OVP, OCP or OPP, `slots` 0, no `has_trips`; the page keeps those places and shows "not available", a bar up to the limit or no protection chip), `SupplyData` (`mod.rs`, with the shared types of `model.rs`), `worker.rs`, the one worker of every supply (`SupplyHandle`), `demo.rs` (`SupplyDemo` with its precomputed `history`, `history`), and `profile/`: the profile format and its checks (`format.rs`, `read`; std, serde and toml only) and `Profile` (`mod.rs`: a checked profile, its `SupplyInfo`, its mark, `open`, which opens its port, and `demo`; `profiles()`, the profiles the build found, loaded once), the profile engine (`engine.rs`: `ProfileSupply`, the one driver that runs a supply from its profile over `ModbusClient`), and the profile's demo (`demo.rs`: the `[demo]` values, or the format's defaults, written into the profile's registers by the engine's encoders and read back by its decoder) |
| `src/app/` | `mod.rs`: the shell `BenchControlApp` (`active`: the entries with a tab, from `BCP_DEVICES`, else the settings' `active_devices` (`active_from_settings`, which leaves out what it cannot use with a warning), else `STARTER`; `selected`: the page, changed by `select`; `instruments`: one per active device, in tab order, built by kind in `instrument_for`; an inactive one has none, so no tab, no demo data and no first command), no device state, the event draining (each instrument's `drain`, then its `tick`), the settings save, "All outputs off" (`all_outputs_off`: every instrument whose output is live; one in readings only refuses and is named in the one log line, `outputs_off_skips` names it in the button's hover text before the click). `instrument.rs`: the `Instrument` trait and the `Shell` the shell lends to each call (the log, the settings' changed flag, the keys pause, demo mode, whether a page is shown (`shown`), and the save dialog, `pick_save_file`, with the folder it opens in, `export_dir`; a test answers it through `save_file_answer`). `demo.rs`: `apply` has every active device's instrument apply its own demo in tab order (`apply_demo`; `apply_states`: each state to every instrument, `apply_state`). `capture.rs`: `DevOptions` from the `BCP_` variables (`parse_devices` first, then `BCP_TAB` and `BCP_STATE` against the devices of the run), and the window capture. The one test that starts the app outside demo mode (`exactly_the_active_devices_start_a_worker`, in `mod.rs`) activates the simulated supply alone, then the scope alone: exactly that instrument, with a worker; the scope's worker, its settings on a local port, opens no connection without Connect |
| `src/ui/console/` | The pages (`scope/`, `supply/`, `meter/`, `logs.rs`; `mod.rs` has the selected device's instrument take the page's keys (`keys`) and draw its page (`show`); each instrument lives in its page folder: `scope/instrument/` (`ScopeInstrument`; `mod.rs` the trait, the drain, the tick, the settings and the demo, `commands.rs` what the page sends, `view.rs` what it reads, the cursors and the focus rule) and `meter/instrument.rs` (`MeterInstrument`: its readings, history, recordings and page state), each with its worker's handle as a private field, and `supply/instrument.rs` (`SupplyInstrument`: a supply's handle, data, history, page state, connection values and `control`: `Free`, or for an experimental device `Locked` (readings only: `act` drops every write, `switch_output_off` refuses) until `unlock` (the page's Unlock, two clicks) makes it `Unlocked`; `writable()` is live and not locked, and the page's controls that write work only while it holds); the scope's, the supply's and the meter's `mod.rs` give their tab's `summary`, `scope/texts.rs` the scope's number texts, `scope/shortcuts.rs` its keys and their hints), `tab_bar.rs` (a tab per active device, its `summary` from its instrument), `status_bar.rs` (the selected instrument's `hints`), the controls (`controls.rs`), small shared pieces (`widgets.rs`), the theme (`theme.rs`) and helpers (`format.rs`, `axis.rs`, `arming.rs`, `plotting.rs`). `testing.rs` drives the app without a window, in test builds only |
| `src/core/` | `settings.rs`: the settings file, without a device type (it keeps the scope's slot list as read, a `toml::Value`). `logging.rs`: `LogStore`, the entries of the Logs page and the status bar. `types.rs`: `AppTab` (`Device(id)` or `Logs`), `ConnectionState`, `Wake` (the callback a worker wakes the UI with). `worker.rs`: `WorkerHandle<C, E>`, the one handle of every worker (`start`, `idle`, `send`, `receiver`, `is_idle`; a command type names its `Shutdown`); `RigolRuntimeHandle`, `Fnb58RuntimeHandle` and `SupplyHandle` are its aliases, each with its own `spawn` |
| `src/guards.rs` | Test builds only: the guards, so that a mistake fails `cargo test`. The device list: the ids, `DRIVERS` in the order of the ids with each new folder named by its id, each device's page with the head the list gives and its outline, a README row for each `STARTER` id, the profile reference in `docs/profiles.md`, each supply's contract checks (`contract_problems`). The layers: no device's id, name, maker or folder in the shell (`the_shell_names_no_device`); the imports between the layers and the device folders (`no_device_folder_imports_another`, `ui_imports_neither_protocol_nor_transport`, `the_shared_interface_imports_no_device`) and of each device page (`a_device_page_imports_only_its_own_device`, which also asks a second scope or meter for a page of its own); no egui in `src/devices`, `src/kinds` or `src/core` (`no_worker_names_egui`). The docs: no line citing a planning document, every link, anchor and path in backticks of the tracked Markdown, the reuse catalog's rows, at most 150 lines in `AGENTS.md` and in this page and 60 in each nested `AGENTS.md`, `AGENTS.md` linking every guide, no CLAUDE.md, no normal start and no hardware test in the guides an agent follows. What a new device runs through, these and the page tests: [testing.md](contributing/testing.md#what-a-new-device-gets-for-free) |

### What each layer imports

`rg '^use crate::' src/<layer>` lists it; it leaves out the indented `use` lines of test modules
and counts `src/ui/console/testing.rs`.

| Layer | Imports from the crate |
|---|---|
| `transport` | nothing |
| `protocol` | `transport` (`scpi.rs` takes `tcp`, `modbus.rs` takes `serial`) |
| `devices` | `protocol`, `transport`, its own modules, `kinds::supply` in `mod.rs`, the IPS3608's `supply.rs` and `demo.rs` and `sim_psu`'s `model.rs`, `driver.rs` and `demo.rs`, and `core::types` and `core::worker` in the scope's and the meter's `runtime.rs` |
| `kinds` | `core::types`, `core::worker` and `transport::serial` in the supply worker; `protocol::modbus` and `transport::serial` in the profile engine (`profile/engine.rs`, `profile/mod.rs`) |
| `app` | `core`, `devices` (the list) and `ui`, which imports `app` too, the one leak: `app/mod.rs` holds the keys' Tab pause (`ConsoleState`), takes the style from `ui::console::theme`, builds the `ScopeInstrument`, the `SupplyInstrument` and the `MeterInstrument` and calls `ui::console::show` |
| `ui/console` | `app`, `core`, `devices` (the list; in its page folders its own device's modules) and `kinds` |
| `core` | nothing |

What each layer knows, above its test modules (no file of `devices`, `kinds` or `core` names egui):

| Layer | Knows | Never knows |
|---|---|---|
| `transport` | bytes over TCP, serial and HID | any protocol or device |
| `protocol` | wire formats: SCPI, Modbus RTU, the IPS3608's frames, the FNB58's reports | what a register holds; nothing of `devices` or `kinds` |
| the supply kind (`src/kinds/supply/`: the contract, the worker, the profile engine) | the supply contract; `protocol` and `transport` for the profile engine and the worker's port scan | egui; any single device |
| a device's folder | its commands, registers, scaling, quirks and timing; a supply's folder also the supply contract, the scope's and the meter's their own worker (`runtime.rs`) | egui; another device; a supply's folder the supply worker, but in its tests |
| `profiles/` | one supply as data | code |
| a kind's page with its instrument | the list's items and the widgets; the supply page the supply contract; the scope's and the meter's their own device's `model`, their instrument also its `runtime` and `demo` | `protocol` and `transport`; another device; the supply page any device |
| the shell (`src/app/`, the console's own files, `src/core/` but `settings.rs`) | the device list, the kinds' instruments | any single device |

## Kinds

A kind is the sort of instrument a page serves: a variant of `Kind` in `src/devices/mod.rs`
(`Scope`, `Supply`, `Meter`, each with its `label`, the Kind cell of a device page's head, and its
`role`, the word in its tab), the instrument `instrument_for` (`src/app/mod.rs`) builds for it, and
its page folder in `src/ui/console/` with the page and, next to it, the instrument. The scope's and
the meter's pages are built from their device's types and serve that one device. One contract, one
worker and one page serve every supply. A supply takes way 1 or 2, unless the contract cannot carry
it; any other instrument takes way 3:

- a profile, `profiles/<id>.toml`, that the profile engine runs: [way 1](contributing/adding-a-device.md#way-1-a-profile);
- a driver, a folder of its own in `src/devices/` behind `SupplyDriver`: [way 2](contributing/adding-a-device.md#way-2-a-driver);
- an instrument of its own, a new kind (a supply the contract cannot carry among them) or a second scope or meter: [way 3](contributing/adding-a-device.md#way-3-an-instrument-of-its-own), whose steps are the central places a new kind touches and whose files are in [AGENTS.md](../AGENTS.md#you-want-to-add-a-device).

## Threads

- One worker thread per active instrument, started outside demo mode by `BenchControlApp::new`
  (`ScopeInstrument::new`, `MeterInstrument::new`, `SupplyInstrument::new`), each behind a
  `WorkerHandle`: two unbounded crossbeam channels, commands to the worker, events back; dropping
  it sends `Shutdown` and joins the thread. The worker does the blocking I/O, sends an event and
  calls `Wake` (`ctx.request_repaint`).
- Each frame, `update` drains the workers' events with `try_recv` (each instrument's `drain`), ticks
  each instrument (`tick`: the scope's refreshes and stepped values, a supply's pending values),
  draws the pages (`ui::console::show`), saves changed settings and steps a pending capture.
- The UI thread never talks to an instrument and does only the file work and the save dialog
  (`Shell::pick_save_file`, `rfd`) of [the hard rules](../AGENTS.md#hard-rules). The workers write
  the screenshot for "Save screenshot to file", the waveform CSV and the FNB58 recording.
- How the workers wait:
  - Rigol: for the next command, while connected at most 1 s, then it reads a status snapshot.
    Every status query opens its own TCP connection, 5 ms apart, because the firmware times out on
    back-to-back queries on one connection; a waveform transfer shares one connection.
  - HM310T and IPS3608: the supply worker (`src/kinds/supply/worker.rs`) keeps the port open,
    polls after 500 ms without a command, drops the driver on a failed poll and reads back every
    write. The HM310T's profile engine caches what a full read got; dropping the IPS3608 driver
    ends its PC session.
  - FNB58: while connected, it checks for commands without blocking and reads the stream in 100 ms
    batches, one reading each; 2 s without data ends the session with an error.

## Demo mode

- `BCP_DEMO` turns it on (`1` or `connected`, `mixed`; the variables are in
  [the manual](manual/README.md#demo-mode)). `BenchControlApp::new` gives every instrument an idle
  handle (`<Device>RuntimeHandle::idle`, `SupplyHandle::idle`): no worker thread, commands go
  nowhere, no event comes; what demo mode never does is a [hard rule](../AGENTS.md#hard-rules).
- `demo::apply` logs its line, then each active instrument applies its demo in tab order
  (`apply_demo`: the scope's from `src/devices/rigol/demo.rs`, the meter's from
  `src/devices/fnb58/demo.rs`, a supply's `SupplyDemo`) and logs its lines; `demo::apply_states`
  gives the `BCP_STATE` states in order to every instrument, those of its kind take it
  (`supply-locked`: every supply in readings only); tokens in `DemoState::ALL` (`capture.rs`).

## Settings

One TOML file, `settings.toml`, in `dirs::config_dir()` plus `benchControlPlatform`; test builds
use a folder of their own under the temporary directory. Outside demo mode every start that finds
no file there copies the file of the old folder `homeControlPlatform`, if it has one (see the
[manual](manual/README.md#settings-and-local-state)), then loads it. No file gives the defaults; a
file that does not load gives the defaults and the warning `Using default settings: ...` on the Logs
page. `read_settings` leaves out an `active_devices` that is not a list of strings, a `devices` that
is not a table and each entry of it that is not one, with a warning line each; a mistyped value
under another top-level key but `rigol_measurement_slots`, such as `rigol_port = "5025"`, fails the
file. A changed setting is saved at the end of the frame, through `settings.toml.tmp` and a rename.

| Keys | Defaults | When the file lacks one |
|---|---|---|
| `rigol_host`, `rigol_port`, `rigol_timeout_ms` | empty, `5555`, `3000` | the file does not load |
| `rigol_measurement_slots` (a mistyped one loads; the scope takes its next value), `rigol_waveform_rate_hz`, `export_dir` | the scope's default slots, `4`, none | its default |
| `hanmatek_port`, `hanmatek_baud`, `hanmatek_slave`, `hanmatek_timeout_ms` | empty, `9600`, `1`, `400` | the file does not load |
| `fnirsi_port`, `fnirsi_timeout_ms` | empty, `1000` | its default |
| `selected_tab`: an old name, `Rigol` (or `Overview`), `Hanmatek`, `Fnirsi`, `Fnb58` or `Logs`, the only values the app writes (`select`, `legacy_tab`), as a build before the device list drops the whole file on any other; read when `tab` names no active page; unknown values open the first page | `Rigol` | its default |
| `tab`: the page's id or `logs`, written with `selected_tab` (`remember_tab`, also by `new` for the page that opens, which marks nothing as changed), one of a device that is not active falls back to `selected_tab`; `active_devices`: ids in tab order, kept as read if it is a list of strings, else left out with a warning | none, none | `selected_tab`, `STARTER` |
| `[devices.<id>]`, a table per device with settings: a supply's `port` and its numbers (`baud`, `slave`, `timeout_ms`), and for an experimental supply `unlocked`, the `mark()` its unlock vouched for, written while it is unlocked (another mark loads as locked and stays until the next unlock); the scope's, `[devices.rigol-dho924s]`, `host`, `port`, `timeout_ms`, `measurement_slots` (filled up to four valid slots) and `waveform_rate_hz` (a value but 2, 4, 8, 12 or 20 kept and used as 4); the tables of other ids, a device that is not active included, are kept as read, and so are its flat keys; 0.7.0 and 0.8.0 (one settings type) keep the scope's table as read and save its changes in its flat keys only, which the next save of this build overwrites with the table's values while the scope is active, and 0.6.0 drops every table (`src/frozen.rs` pins what each loads) | none | the flat key, then the default; a supply locked |

The scope's and each supply's instrument read each value from their table, a missing or mistyped
one from the flat key of the entry's `Legacy::keys` (`flat_value`), else the default. Before a
save, `sync_settings` has each active instrument write its table, keeping other keys, and mirror
each value its flat field can hold (`set_flat_value`; `slave = 300` stays in the table only), so
0.6.0 (`20a0397`), 0.7.0 and 0.8.0 load the file with the same values. Other unknown keys are
ignored and dropped at the next save.

## How a supply reaches the screen: the IPS3608

Its files are `src/protocol/fnirsi.rs` and `src/devices/fnirsi/` (its `ENTRY` with `INFO` and its
driver: `connect`, `demo`, `revision`). Each active supply gets a `SupplyInstrument`
(`src/ui/console/supply/instrument.rs`, no device named there) that loads its settings and starts
a `SupplyHandle` on `connector()`. The worker polls the driver (the `0xFF` state dump) and sends
`SupplyEvent::DataUpdated`; the instrument's `drain` keeps it in `data` and `history` and logs
under the id `fnirsi-ips3608` through the `Shell`. `ui::console::show` calls its `show`, which
draws `supply::show(inst, shell, ctx)`; the page asks the contract, never the name (a test scans
for names): `fnirsi::INFO` gives the field specs, the readout decimals, the CV and CC lamps
(`has_regulation`), energy and charge (`has_totals`), rows, connection params, hint and note;
`data` the values. A click goes to the instrument's `act`, which sends a `SupplyCommand`. This
command lists other files that name it; the table adds two module lines:

```bash
rg -l -e 'IPS3608|ips3608|fnirsi_|Fnirsi|devices::fnirsi|protocol::fnirsi' src | rg -v '^src/(devices/fnirsi/|protocol/fnirsi\.rs)' | sort
```

| File | What names the IPS3608 there |
|---|---|
| `src/core/settings.rs` | the keys `fnirsi_port` and `fnirsi_timeout_ms`, by name in `flat_value` and `set_flat_value` |
| `src/devices/mod.rs`, `src/protocol/mod.rs` | `pub mod fnirsi;`; in devices also `fnirsi::ENTRY` in the list and its id in `STARTER` |
| `src/app/{capture,demo,mod}.rs`, `src/ui/console/{logs,status_bar,tab_bar,testing}.rs`, `src/ui/console/supply/{header,instrument,mod,side,trend,values}.rs` | tests only; `testing.rs`: the test bench's id |
