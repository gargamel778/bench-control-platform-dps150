# Architecture

How the code is built today. `src/main.rs` reads the developer options
(`app::DevOptions::from_env`), opens the window (wgpu, at least 1200 x 740
points) and creates `BenchControlApp`. The rest lives in seven folders.

## Layers

| Folder | Contents |
|---|---|
| `src/transport/` | `tcp.rs`: `TcpConnection`. `serial.rs`: `SerialTransport`, the `Transport` trait and `open_port`. `hid.rs`: `HidPort` and the `ReportPort` trait, so that drivers can be tested with fakes |
| `src/protocol/` | `scpi.rs`: `ScpiClient`, bound to `TcpConnection`. `modbus.rs`: Modbus RTU, `ModbusClient<T: Transport>`, with a `FakeTransport` in test builds. `fnirsi.rs`: the DPS-150 frames of the IPS3608. `fnb58.rs`: the FNB58's 64-byte HID reports |
| `src/devices/<device>/` | `rigol`, `hanmatek`, `fnirsi` (the IPS3608) and `fnb58`, each with `model.rs` (snapshots and values), `driver.rs` (the instrument's operations) and `runtime.rs` (its worker thread); the two supplies also have `supply.rs` (`INFO`, `connect` and the driver behind the supply contract; the HM310T's `Hm310tSupply` keeps model, buzzer and presets between full reads), the FNB58 `recorder.rs` (the CSV recording) |
| `src/kinds/` | `supply/`: the supply kind: the contract `SupplyDriver`, `SupplyInfo`, `SupplyData` (`mod.rs`, with the shared types of `model.rs`) |
| `src/app/` | `mod.rs`: the app state `BenchControlApp`, the commands to the workers, the event draining, the settings save. `supplies.rs`: `SupplyKind`, both supplies in one shape for the supply pages. `demo.rs`: the demo data. `capture.rs`: `DevOptions` from the `BCP_` variables, and the window capture. `consoles.rs`: scope values for the oscilloscope page |
| `src/ui/console/` | The pages (`scope/`, `supply/`, `meter/`, `logs.rs`), `tab_bar.rs`, `status_bar.rs`, the controls (`controls.rs`), small shared pieces (`widgets.rs`), the theme (`theme.rs`) and helpers (`format.rs`, `axis.rs`, `arming.rs`, `plotting.rs`). `testing.rs` drives the app without a window, in test builds only |
| `src/core/` | `settings.rs`: the settings file. `logging.rs`: `LogStore`, the entries of the Logs page and the status bar. `types.rs`: `AppTab`, `ConnectionState` |

The drivers are `Dho900` (Rigol) over `ScpiClient`, `HanmatekHm310t<T:
Transport>` over `ModbusClient`, `FnirsiIps3608<P: Read + Write>` on the
serial port and `Fnb58<P: ReportPort>`. The tests of the last three use fake
ports; one Rigol driver test talks to a fake scope on a local TCP port. Both
supply drivers implement `SupplyDriver`; the workers still call them directly.
`src/devices/mod.rs` also has `supported_devices()`, descriptors with
capability tags that no code calls (`#[allow(dead_code)]`).

### What each layer imports

`rg '^use crate::' src/<layer>` lists it; it leaves out the indented `use`
lines of test modules and counts `src/ui/console/testing.rs`.

| Layer | Imports from the crate |
|---|---|
| `transport` | nothing |
| `protocol` | `transport` (`scpi.rs` takes `tcp`, `modbus.rs` takes `serial`) |
| `devices` | `protocol`, `transport`, its own modules, `kinds::supply` in the supplies' `supply.rs`, and `core::types::ConnectionState` in each runtime |
| `kinds` | nothing |
| `app` | `core`, `devices`, `kinds`, `transport::hid` and `ui` |
| `ui/console` | `app`, `core`, `devices`, `kinds` and `transport::hid` |
| `core` | `core::types`, and `devices::rigol::model` |

Each runtime also takes `egui::Context`, for repaints. The leaks that remain:

- `core/settings.rs` imports `devices::rigol::model` (measurement slots).
- `app` and `ui` import each other: `app/mod.rs` holds the pages'
  `ConsoleState`, takes the style from `ui::console::theme` and calls
  `ui::console::show`; `app/supplies.rs` takes `pending` and `values` from
  `ui/console/supply/`; `app/demo.rs` takes types and helpers of the pages
  for its states.
- The FNB58 page takes `HidDeviceSummary` from `transport::hid` and the
  meter's USB IDs from `devices::fnb58::driver`.

## Threads

- One worker thread per instrument. Outside demo mode `BenchControlApp::new`
  starts all four with `<Device>RuntimeHandle::spawn`. A handle holds two
  unbounded crossbeam channels: commands to the worker, events back.
  Dropping a handle sends `Shutdown` and joins the thread. The worker does
  the blocking I/O, sends an event and asks egui for a repaint.
- Each frame, `update` drains every pending event of the four workers with
  `try_recv`, draws the pages (`ui::console::show`), saves the settings if
  one changed, and steps a pending capture.
- The UI thread never talks to an instrument. It blocks in the native save
  dialog (`pick_save_file`, `rfd`) and does small file work itself: it reads
  `settings.toml` at the start (copying the old one first if it is missing),
  writes it when a setting changed, writes the fetched screenshot (Save PNG)
  and, in demo mode, the `BCP_CAPTURE` PNG. The workers write the screenshot
  for "Save screenshot to file", the waveform CSV and the FNB58 recording.
- How the workers wait:
  - Rigol: for the next command, while connected at most 1 s, then it
    reads a status snapshot. Every status query opens its own TCP
    connection, 5 ms apart, because the firmware times out on back-to-back
    queries on one connection; a waveform transfer shares one connection.
  - HM310T and IPS3608: the port stays open and is polled every 500 ms
    while connected; a failed poll drops the device. Dropping the IPS3608
    driver closes its PC session.
  - FNB58: while connected, it checks for commands without blocking and
    reads the stream in 100 ms batches, one reading each; 2 s without data
    ends the session with an error.

## Demo mode

- `BCP_DEMO` (`1` or `connected`, `mixed`) turns it on; `BCP_TAB`,
  `BCP_WINDOW`, `BCP_CAPTURE` and `BCP_STATE` are refused without it.
- `BenchControlApp::new` gives every instrument an idle handle
  (`<Device>RuntimeHandle::idle`): no worker thread, commands go nowhere,
  no event comes. Nothing in demo mode reaches an instrument. Demo mode
  neither copies, loads nor saves the settings, and opens no file dialog.
- `demo::apply` fills the app state with the fixed data of `src/app/demo.rs`;
  `demo::apply_states` then puts it in the states that `BCP_STATE` names, in
  their order (the tokens are in `DemoState::ALL`, `src/app/capture.rs`).
- `BCP_CAPTURE` asks for a screenshot of the window 1.5 s after the start,
  saves it as a PNG and closes the app.

## Settings

One TOML file, `settings.toml`, in `dirs::config_dir()` plus
`benchControlPlatform`; test builds use a folder of their own under the
temporary directory. Outside demo mode every start that finds no file there
copies the file of the old folder `homeControlPlatform`, if it has one (see
the [manual](manual/README.md#settings-and-local-state)), then loads it. No
file gives the defaults; a file that does not load gives the defaults and the
warning `Using default settings: ...` on the Logs page. A changed setting is
saved at the end of the frame, through `settings.toml.tmp` and a rename.

| Keys | Defaults | When the file lacks one |
|---|---|---|
| `rigol_host`, `rigol_port`, `rigol_timeout_ms` | empty, `5555`, `3000` | the file does not load |
| `rigol_measurement_slots`, `rigol_waveform_rate_hz` | the default slots, `4` | its default |
| `hanmatek_port`, `hanmatek_baud`, `hanmatek_slave`, `hanmatek_timeout_ms` | empty, `9600`, `1`, `400` | the file does not load |
| `fnirsi_port`, `fnirsi_timeout_ms` | empty, `1000` | its default |
| `selected_tab` | `Rigol` | the file does not load |
| `export_dir` | none | none |

Keys the app does not know are ignored and dropped at the next save;
`selected_tab = "Overview"` loads as `Rigol`.

## How a supply reaches the screen: the IPS3608

Its own files are `src/protocol/fnirsi.rs` and `src/devices/fnirsi/`. The
worker polls the `0xFF` state dump and sends `FnirsiEvent::SnapshotUpdated`;
`drain_runtime_events` keeps it in `fnirsi_snapshot`; the supply page reads it
as `SupplyData` through `SupplyKind::Fnirsi`, and its IPS3608-only rows read
`fnirsi_snapshot` directly. A click goes back through `supply_act`, which
calls `connect_fnirsi`, `set_fnirsi_output` and the like or sends a setpoint
itself; each ends in a `FnirsiCommand`. This command lists other files that
name it; the table adds two module lines:

```bash
rg -l -e 'IPS3608|ips3608|fnirsi_|Fnirsi|devices::fnirsi|protocol::fnirsi' src | rg -v '^src/(devices/fnirsi/|protocol/fnirsi\.rs)' | sort
```

| File | What names the IPS3608 there |
|---|---|
| `src/core/types.rs` | `AppTab::Fnirsi`, its page |
| `src/core/settings.rs` | the keys `fnirsi_port` and `fnirsi_timeout_ms` |
| `src/app/mod.rs` | its handle, connection, ports and snapshot; spawn or idle handle; the commands (`connect_fnirsi` and the like); its events |
| `src/app/supplies.rs` | `SupplyKind::Fnirsi`: name, `info()` (`fnirsi::INFO`), its limits rule, `SupplyData::from_fnirsi`, a `FnirsiCommand` per `SupplyAction` |
| `src/app/capture.rs` | `BCP_TAB=fnirsi` |
| `src/app/demo.rs` | its demo data and states |
| `src/devices/mod.rs`, `src/protocol/mod.rs` | `pub mod fnirsi;`; in devices also `TransportKind::SerialFnirsi` and its entry in `supported_devices()`, which no code calls |
| `src/ui/console/mod.rs` | its page: `supply::show(app, ctx, SupplyKind::Fnirsi)` |
| `src/ui/console/tab_bar.rs` | its tab: `fnirsi_summary` and Connect |
| `src/ui/console/supply/readouts.rs` | the CV and CC lamps, energy and charge |
| `src/ui/console/supply/side.rs` | OTP and LVP, its Device rows, the port and timeout fields |
| `src/ui/console/supply/header.rs` | the header without data, the saved port |
| `src/ui/console/supply/mod.rs` | the module comment, and tests |
| `src/ui/console/testing.rs` | the test bench's handle and events (test builds only) |
| `src/ui/console/meter/mod.rs`, `scope/mod.rs`, `supply/trend.rs` | tests only |
