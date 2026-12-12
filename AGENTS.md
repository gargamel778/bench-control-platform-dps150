# AGENTS.md

Add your own bench instruments to benchControlPlatform, a desktop app (Rust 2024, eframe and egui
0.31, wgpu) that controls each on a fixed page of its kind. The maintainer's five are examples: a
Rigol DHO924S scope, the supplies Hanmatek HM310T and FNIRSI IPS3608, the FNIRSI FNB58 USB meter and
the Rigol DM858 bench multimeter.

## Commands

```bash
cargo build --locked
cargo test --locked parses_dev_options   # only the tests whose name contains the text
# The four checks of the pipeline (.gitlab-ci.yml); each has to pass:
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked                      # every test except the hardware tests
cargo deny check licenses                # cargo-deny: cargo install cargo-deny --locked
# Demo mode: fixed sample data, no instrument reached.
BCP_DEMO=1 cargo run                       # runs until you close the window
BCP_DEMO=1 BCP_DEVICES=sim-psu cargo run   # the same, only the tabs named: the simulated supply
mkdir -p target/captures                   # a capture cannot create its folder
BCP_DEMO=1 BCP_TAB=fnirsi-ips3608 BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/fnirsi.png cargo run
```

- A capture saves the PNG and quits; its pixel size follows the display's scale, and each PNG is
  looked at before a page is called right:
  [Demo states and captures](docs/contributing/testing.md#demo-states-and-captures),
  also for the captures a new device needs and `scripts/screenshots.sh`.
- The demo variables, states and their values: [the manual](docs/manual/README.md#demo-mode).

## Map

`src/main.rs` reads the `BCP_` variables (`DevOptions`) and opens the window. Each folder in detail,
the kinds and the threads: [docs/architecture.md](docs/architecture.md); what each layer imports:
[the layers](docs/architecture.md#what-each-layer-imports).

| Folder | Contents |
|---|---|
| `src/transport/` | bytes over TCP, serial and HID: `TcpConnection`, `SerialTransport` and the `Transport` trait, `open_port`, `HidPort` and the `ReportPort` trait |
| `src/protocol/` | wire formats: `ScpiClient`, `ModbusClient` (`FakeTransport` and `FakeModbusDevice` in test builds), the IPS3608's frames, the FNB58's reports |
| `src/devices/` | the device list in `mod.rs` (`Kind`, `DRIVERS`, `devices()`, `find(id)`, `STARTER`) and a folder per driver: `mod.rs` (its `ENTRY`), `model.rs`, `driver.rs`, `demo.rs`, and the scope's, the meter's and the multimeter's `runtime.rs` (their worker) |
| `profiles/`, `build.rs` | a supply profile per file, `<id>.toml`, which the build checks: [docs/profiles.md](docs/profiles.md) |
| `src/kinds/` | `supply/`, the supply kind: the contract `SupplyDriver`, `SupplyInfo` and `SupplyData`, the one worker of every supply (`SupplyHandle`), `SupplyDemo`, and the profile format and engine (`profile/`) |
| `src/app/` | the shell `BenchControlApp`, no device state: one instrument per active device, built by kind in `instrument_for`; the `Instrument` trait and the `Shell` it lends (`instrument.rs`); demo mode and the capture |
| `src/ui/console/` | a page folder per kind (`scope/`, `supply/`, `meter/`, `multimeter/`), each instrument next to its page with its worker's handle, what the worker reported and the page's state; `logs.rs`, `tab_bar.rs`, `status_bar.rs`, `theme.rs`, `controls.rs`, `widgets.rs`; `testing.rs`, the test bench |
| `src/core/` | `settings.rs` (`settings.toml`), `logging.rs` (`LogStore`), `types.rs` (`AppTab`, `ConnectionState`, `Wake`), `worker.rs` (`WorkerHandle`, the one handle of every worker) |
| `src/guards.rs` | test builds: the guards of the definition of done |

## Hard rules

- The UI thread never talks to an instrument: all instrument I/O runs on the instrument's worker
  thread (`runtime.rs`; a supply's: `src/kinds/supply/worker.rs`); its instrument sends it
  commands over a channel and drains its events every frame with `try_recv`. The UI thread does
  local file work (it copies, loads and saves `settings.toml`, writes a fetched screenshot on
  "Save PNG", a supply's CSV on Export CSV and on Record, a flushed row per reading, and, in demo
  mode, the `BCP_CAPTURE` PNG) and opens the native save dialog without waiting (`pick_save_file`;
  the answer comes in a later frame, `save_answered`); add no blocking call to it.
- Protocol details (frames, registers, SCPI commands) stay in `src/protocol/`, `src/devices/`,
  `profiles/` and the profile engine in `src/kinds/supply/profile/`. `src/app/`, `src/ui/` and
  `src/core/` import nothing from `crate::protocol`: they send typed commands (`RigolCommand`,
  `SupplyCommand`, `Fnb58Command`, the multimeter's `Command`), and the two SCPI consoles, the
  scope's and the multimeter's, send the text the user typed.
- Pages draw from their instrument, which `drain` fills from its worker's events, and write its
  fields directly (settings, inputs, view flags). Only an instrument sends to its worker; the
  scope's, the meter's and the multimeter's handle is private: their pages call the instrument.
- The UI takes colours and fonts from `theme.rs`, new controls from `controls.rs` and
  `widgets.rs`, and each page its regions and breakpoints from its `layout.rs`; the exceptions and
  the rest: [the UI rules](docs/contributing/ui-rules.md).
- Demo mode never reaches a device, neither reads nor writes the settings, opens no file dialog:
  `BenchControlApp::new` gives every instrument an idle handle (`WorkerHandle::idle()`, no thread).
- Nothing switches an output without a user action. `Write::Output` is sent only by a click on a
  supply's output switch and by "All outputs off"; a memory recall and each step of a sequence
  set voltage and current only, and switching the output off ends a sequence.
  No write leaves the app for a supply in readings only; "All outputs off" skips it and names it.
  No write and no console line leaves the app for a multimeter while its control is locked, as
  one with the status `experimental` starts (the DM858 is `verified`); a write to it comes only
  from a click on its page or a line typed into its console.
- Hardware tests are `#[ignore]` (six today) and only read or restore what they change: the
  IPS3608 test refuses to run with the output on and restores the voltage it nudges; the two FNB58
  tests only read from the meter, and the DM858's only reads from the multimeter; of the DPS-150's
  two, one only reads and the other refuses to run with the output on and restores the settings
  it nudges. Never run
  `--ignored` or `--include-ignored` without the instrument and its owner; the commands are in
  [the manual](docs/manual/README.md#hardware-tests).
- Tests reach neither the real settings nor the save dialog: test builds keep `settings.toml` in
  the temporary directory; a test answers the dialog with `save_file_answer`, else opening it
  panics.
- Start the app only in demo mode, also with `BCP_DEVICES`. A normal start loads the user's
  `settings.toml`, saves it when a setting changes, and starts the workers of the active devices.

## You want to add a device

Choose the way and follow its steps in
[the recipe](docs/contributing/adding-a-device.md#choose-the-way); a new device is `experimental`
([CONTRIBUTING.md](CONTRIBUTING.md#devices)). The files each way adds or changes, and no others:

| Way | For | Adds | Changes |
|---|---|---|---|
| [1. A profile](docs/contributing/adding-a-device.md#way-1-a-profile) | a power supply over Modbus RTU that keeps what the page shows in plain registers | `profiles/<id>.toml`, `docs/devices/<id>.md` | nothing |
| [2. A driver](docs/contributing/adding-a-device.md#way-2-a-driver) | a power supply with a protocol or timing of its own | `src/devices/<folder>/`, from a copy of `src/devices/sim_psu/`; `docs/devices/<id>.md` | `src/devices/mod.rs`: `pub mod <folder>;` where `cargo fmt` puts it (in the order of the module names) and `<folder>::ENTRY,` in `DRIVERS` (in the order of the ids) |
| [3. An instrument of its own](docs/contributing/adding-a-device.md#way-3-an-instrument-of-its-own) | a new kind, a second oscilloscope, USB power meter or bench multimeter; planned with a maintainer in an issue before any code | `docs/devices/<id>.md`; `src/devices/<folder>/` with `mod.rs`, `model.rs`, `driver.rs`, `runtime.rs`, `demo.rs` and, where its fake has a file, `fake.rs`; `src/ui/console/<kind>/` with `mod.rs`, `layout.rs`, a file per region and `instrument.rs`; `docs/manual/<kind>.md` | `src/devices/mod.rs` (`Kind::<Kind>`, its `label` and `role`, `is_<kind>`, the arm of `Kind::supply`, the two lines of way 2); `src/ui/console/mod.rs` (`pub mod <kind>;`); `src/app/mod.rs` (its arm in `instrument_for`, its demo-mode test); `src/app/capture.rs` (its `DemoState`s); `src/ui/console/testing.rs` (its probe); `src/guards.rs` (its rows in `pages` and `OWN`); the places that name each kind: `Cargo.toml` (its `description`), `src/app/instrument.rs` (its doc comments), `docs/manual/README.md`, `README.md`, `CONTRIBUTING.md`, `docs/architecture.md`, `AGENTS.md`, `src/ui/console/AGENTS.md`, `docs/contributing/{adding-a-device,code-style,ui-rules,testing,reuse-catalog}.md` |

`BCP_DEMO=1 BCP_DEVICES=<id> cargo run` shows the new device. The tests it runs through without a
line of its own: [testing.md](docs/contributing/testing.md#what-a-new-device-gets-for-free).

## Definition of done

- The four checks pass, the guards of `src/guards.rs` among them; what each guard checks:
  [testing.md](docs/contributing/testing.md#what-a-new-device-gets-for-free).
- A capture of every page the change touches, in the demo states it changes, looked at.
- `README.md`, `docs/manual/`, `docs/devices/`, `docs/profiles.md` and `CHANGELOG.md` are true for
  the change; what a new device leaves out of them: [CONTRIBUTING.md](CONTRIBUTING.md#devices).
- New text follows [the text rules](docs/contributing/code-style.md#text), a commit
  [the commit form](docs/contributing/code-style.md#commits-and-merge-requests).

## What an agent cannot do

An agent cannot confirm that a device works. The person with the instrument does, in the merge
request, with everything the template
[.gitlab/merge_request_templates/Device.md](.gitlab/merge_request_templates/Device.md) asks for;
without it the device stays `experimental` ([CONTRIBUTING.md](CONTRIBUTING.md#devices)).
An agent takes no unit, scale or meaning of a register or a reply from a document alone, or from
bytes captured with nothing known connected, as confirmed: a value is confirmed against a
reference at the bench, with the person and the steps of
[Values against a reference](docs/contributing/adding-a-device.md#values-against-a-reference).

## Guides

- [The recipe](docs/contributing/adding-a-device.md): the steps of each way, from the device page
  to the checks.
- [The reuse catalog](docs/contributing/reuse-catalog.md): what the tree has and lacks; look there
  before you write a transport, a protocol client, a fake, a worker or a piece of a page.
- [The UI rules](docs/contributing/ui-rules.md): how a page looks and behaves.
- [The code style](docs/contributing/code-style.md): what `cargo fmt` and clippy do not check.
- [Testing](docs/contributing/testing.md): the checks, the tests a new device gets for free, the
  fakes, the test bench, demo states and captures.
- [The profile format](docs/profiles.md): every key of a supply profile, the reads and the writes,
  the debug log.
- [The architecture](docs/architecture.md): the layers and what each knows, the kinds, the threads,
  demo mode, the settings.
- The local rules of the device code, [src/devices/AGENTS.md](src/devices/AGENTS.md), and of the
  page code, [src/ui/console/AGENTS.md](src/ui/console/AGENTS.md).
- For people: [CONTRIBUTING.md](CONTRIBUTING.md) (status, captured bytes, merge requests) and
  [the manual](docs/manual/README.md) (the pages, the demo variables, the settings, the hardware
  tests).
