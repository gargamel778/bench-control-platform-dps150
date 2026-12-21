# Testing

How the app is tested without an instrument: the checks, what a new device
gets from the tests that exist, the fakes, the test bench, demo states and
captures, and the few tests that need an instrument. Each rule names its
example in the tree.

Rules that live elsewhere:

- the hard rules for tests (the app starts only in demo mode, hardware
  tests, the settings and the save dialog in tests):
  [AGENTS.md](../../AGENTS.md#hard-rules);
- where a test sits, its name, and which guard scans read the tests:
  [A device's files](code-style.md#a-devices-files) and
  [Names](code-style.md#names) in the code style guide;
- the demo variables and their values:
  [the manual](../manual/README.md#demo-mode);
- the commands of the hardware tests:
  [the manual](../manual/README.md#hardware-tests);
- which tests and captured bytes a device's status needs:
  [CONTRIBUTING.md](../../CONTRIBUTING.md#devices).

## The four checks

The pipeline (`.gitlab-ci.yml`) runs the four as jobs, and each has to pass; in
this fork, GitHub Actions runs the same jobs in the same image
(`.github/workflows/checks.yml`). Run them before every commit, in this form:

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo deny check licenses
```

The pipeline builds in the image `rust:1.94.1` and installs `pkg-config`
and `libudev-dev` for clippy and the tests. `cargo deny` is a tool of its
own (`cargo install cargo-deny --locked`); the pipeline's is 0.20.2.
`cargo test --locked` runs every test but the
[hardware tests](#hardware-tests). A fifth job, `advisories`, runs
`cargo deny check advisories bans sources` and has to pass too: it fails on
an advisory in a dependency that `deny.toml` does not accept under
`[advisories]`. Such a failure comes from the advisory database of the day,
not from your change: say so in the merge request, and a maintainer updates
the dependency or accepts the advisory with its reason.

One test, or a few: `cargo test --locked` and a part of the test's name.
The name starts with its module path, so a folder's path runs every test in
the folder:

```bash
cargo test --locked sim_psu_runs_end_to_end_through_the_worker
cargo test --locked devices::sim_psu
```

## What a new device gets for free

A device's entry in the list (`devices()` in `src/devices/mod.rs`) puts the
device under these tests; none needs a line of test code. A failure names
the device, or the file and the line to change.

The guards of `src/guards.rs`:

- `ids_are_unique_kebab_case_and_sorted`: the id is kebab case and no other
  device has it.
- `every_device_has_its_doc_page_with_a_head_that_agrees`: the page
  `docs/devices/<id>.md` exists, and the table under its README link has
  the entry's maker, model, kind, status and transport.
- `every_device_page_has_the_outline`: the page of a device that is not
  `simulated` has the sections of `OUTLINE` (`src/guards.rs`) in order,
  those of [the skeleton](adding-a-device.md#before-code-the-device-page).
- `every_verified_device_has_its_readme_row`: each device with the status
  `verified` has its row in the README's table, with the entry's maker,
  model, kind, transport and status, and the table has no row of another
  device; a new device is `experimental` and gets no row. This fork's
  table also lists its `experimental` DPS-150 (`LISTED_EXPERIMENTAL` in
  the guard), whose row is checked the same way.
- `the_shell_names_no_device`: the shell (`src/app/`, the console's own
  files and `src/core/` but `src/core/settings.rs`) names no device's id,
  name, maker or folder, in any case.
- `no_device_folder_imports_another`,
  `a_device_page_imports_only_its_own_device`,
  `the_shared_interface_imports_no_device`,
  `ui_imports_neither_protocol_nor_transport` and `no_worker_names_egui`:
  the imports between the layers and the folders. A second scope, meter or
  multimeter in the list fails `a_device_page_imports_only_its_own_device`
  with a message that asks for a page of its own.
- `every_supply_entry_passes_the_contract_checks`: a supply's `SupplyInfo`
  and its demo fit the page (`contract_problems`): at most `MAX_SLOTS`
  slots; only OVP, OCP and OPP missing, each once; each connection key
  once, `port` the key of the port and of nothing else, a parameter
  `beside` only after one that is neither the port nor itself beside; each
  setting key once, a number's bounds in order and its step above 0, a
  level's maximum above 0; no demo trip for a supply without trips; and in
  the demo's data and its wide data as many presets, protection values,
  device values and setting values as the info has slots, rows and
  settings.
- `the_drivers_are_listed_in_id_order_and_named_by_id`: `DRIVERS` in
  `src/devices/mod.rs` has one line per driver folder, in the order of the
  ids, and a new folder is the id with `_` for `-`.
- `every_doc_link_resolves`, `every_path_a_doc_names_exists` and
  `no_tracked_text_cites_an_internal_plan`: the device page's links and its
  paths in backticks lead to what exists, and no line cites a planning
  document.

With the names of every device of the list and every device folder
(`device_names` in `src/guards.rs`), a new one included,
`the_supply_page_and_the_supply_code_name_no_device`
(`src/ui/console/supply/mod.rs`) checks that the supply page, `src/kinds/`
and `src/app/instrument.rs` name no device.

Every supply of the list, with the three test profiles, runs through the
tests that loop over `supply_ids()` (`src/ui/console/testing.rs`), among
them:

- `the_whole_page_fits_in_every_state_at_every_size`
  (`src/ui/console/supply/mod.rs`): the page at every size of `SIZES` and
  every scale of `SCALES` (`supply_benches`) in thirteen sets of supply states,
  and in the mixed demo at every size at scale 1: each region where the
  layout puts it, each control inside its region and over no other, no
  text cut. The region files of `src/ui/console/supply/` run fit tests of
  their own over the same benches.
- `the_page_draws_its_regions_where_the_layout_puts_them` (the same file).
- `only_the_switch_and_all_outputs_off_send_an_output_write`
  (`src/app/mod.rs`): in every demo variant and state, after every event of
  its worker and on every action, locked or not, the supply keeps
  [the hard rule on outputs](../../AGENTS.md#hard-rules).

A profile also runs through `every_profile_runs_through_the_worker`
(`src/kinds/supply/profile/mod.rs`): the supply worker against a
`FakeModbusDevice` that holds the profile's demo registers; the first read
must give the profile's demo data, and each write its notice, the data read
back and the registers written, in order. The build checks the profile
before that (`build.rs`).

Every device of the list, of any kind, runs through
`every_device_has_an_instrument_with_its_tab_and_demo_data`
(`src/ui/console/testing.rs`): alone, as `BCP_DEMO=1 BCP_DEVICES=<id>`
starts it, it has one instrument, and its tab shows its name, a green dot
and the values of its demo data.

`every_doc_link_resolves`, `every_path_a_doc_names_exists` and
`no_tracked_text_cites_an_internal_plan` read every tracked doc, not only
a device's page. The other guards check the docs and the guides:

- `the_profile_reference_shows_the_hm310t_profile_as_it_is` and
  `the_profile_reference_names_every_key_of_the_full_test_profile`:
  `docs/profiles.md` holds `profiles/hanmatek-hm310t.toml` as the file is
  and names every key of the full test profile.
- `the_reuse_catalog_names_what_exists`: each item a row of
  [the reuse catalog](reuse-catalog.md) names is defined in the file the
  row gives, and its example still uses it.
- `the_agent_guides_stay_short_and_link_every_guide`: `AGENTS.md` and
  `docs/architecture.md` have at most 150 lines each, every `AGENTS.md`
  under `src/` at most 60, and `AGENTS.md` links each guide of
  `docs/contributing/`, `docs/profiles.md`, `docs/architecture.md` and each
  `AGENTS.md` under `src/`.
- `there_is_no_claude_md`: the tree has no CLAUDE.md, in any case, so that
  the rules for agents stay in one file.
- `the_agent_guides_show_no_normal_start_and_no_hardware_test`: in
  `AGENTS.md`, the ones under `src/` and `docs/contributing/`, every start
  of the app sets `BCP_DEMO` to a value, and no line runs a hardware test.

## Fakes

What stands in for an instrument, a port or a worker in the tests. All are
built in test builds only.

| Fake | File | Stands in for | Used today by |
|---|---|---|---|
| `FakeTransport` | `src/protocol/modbus.rs` | any `Transport` (`src/transport/serial.rs`), not only Modbus: each `send_and_receive` gets the next reply queued with `with_responses`, an empty reply once they run out; the requests are kept in `requests` | the Modbus client's tests in its file |
| `FakeModbusDevice` | `src/protocol/modbus.rs` | a Modbus RTU slave over a register map, as a `Transport`: it answers reads of holding registers and single-register writes to its address, keeps what is written, reads a register it does not hold as 0, answers a read or a write of a register of `refusing` with exception 0x02 and logs every request in `log`; any other request times out | the profile engine's tests (`src/kinds/supply/profile/engine.rs`), `every_profile_runs_through_the_worker`, the HM310T's pins (`src/devices/hm310t_profile.rs`) |
| `FakePort` in `fake` | `src/devices/fnirsi/mod.rs` | the IPS3608's serial port, as `Read + Write`: it serves queued bytes, reports a timeout once they run out and keeps every byte written (`Written`); each write moves the next of `answers` behind the queued bytes, a reply that arrives only after its request; `fake_device` builds the driver on it | the IPS3608's tests |
| `FakePort` | `src/devices/fnb58/driver.rs`, in its tests | the FNB58's USB HID port, as `ReportPort` (`src/transport/hid.rs`): it serves queued reports and keeps the command byte of each report written | the FNB58 driver's tests |
| `ScriptedPort` | `src/devices/fnb58/runtime.rs`, in its tests | a meter as the meter worker sees it, as `ReportPort`: data reports after the first write, then silence or a read error, and commands it queues for the worker when something happens | the meter worker's tests |
| `FakeScope` | `src/devices/rigol/fake.rs` | a DHO924S on a local TCP port: it takes every connection, logs each line and answers with a function (`demo_answer`: the values of the demo snapshot) | the scope worker's tests in `src/devices/rigol/runtime.rs` |
| `FakeMultimeter` | `src/devices/rigol_dm858/fake.rs` | a DM858 on a local TCP port: it numbers every connection, logs each line and answers it with a closure that keeps its state from one line to the next (`Answer::Line`, `Silent`, `Close`, `Late`; `session` answers as the multimeter did at the bench, a reading after the other, `CONFigure?` before and after each, each number in the unit of the display on its range; `settable` answers as one multimeter that keeps its function, ranges and rates and takes the writes it took at the bench). It serves one client at a time, and `lines()` fails on a connection still open, so a test fails when Disconnect or a second Connect leaves one open | the DM858's driver and worker tests in `src/devices/rigol_dm858/driver.rs` and `src/devices/rigol_dm858/runtime.rs` |
| `StandInDialog` | `src/app/instrument.rs` | the native save dialog that answers in a later frame: its `opener` goes into `save_dialog.opener`, and the dialog stays open until `answer` gives the file, or `None` for Cancel | `the_save_dialog_opens_without_blocking_and_answers_in_a_later_frame` (`src/app/instrument.rs`), and the meter's, the scope's and a supply's tests of the later answer in `src/app/mod.rs` |
| `WorkerHandle::probe()` | `src/core/worker.rs` | a worker: no thread; the test reads the commands sent through the handle and delivers events as the worker would | `Bench`, for every active device |

Which fake a driver's tests take follows how the driver reaches its
instrument:

- A driver that opens a raw serial port with `open_port`
  (`src/transport/serial.rs`), as `FnirsiIps3608::connect` does, takes its
  port as a type parameter (`FnirsiIps3608<P: Read + Write>` in
  `src/devices/fnirsi/driver.rs`) and is tested over a fake port in its
  own folder, as `fnirsi::fake::FakePort`. The fakes of a device folder
  serve that folder's tests alone: the guard scans read the tests too
  ([A device's files](code-style.md#a-devices-files)).
- A driver over a `Transport` (`src/transport/serial.rs`) is tested with
  `FakeTransport`, or with `FakeModbusDevice` where it reads and writes
  Modbus registers, as the profile engine's `ProfileSupply` is.
- A driver over USB HID takes a `ReportPort` (`Fnb58<P: ReportPort>` in
  `src/devices/fnb58/driver.rs`), and its tests use a fake one. The scope's
  driver `Dho900` speaks SCPI over TCP and is tested against an inline
  `TcpListener` in `src/devices/rigol/driver.rs`; `FakeScope` serves the
  scope worker's tests.
- A driver over SCPI that polls, as `RigolDm858`
  (`src/devices/rigol_dm858/driver.rs`), is tested, driver and worker,
  against one fake of its folder whose answers keep state, as
  `FakeMultimeter`: a fake that answers with a plain function, as
  `FakeScope`, gives the same reading at every poll and cannot serve a
  sequence of them.

A fake on a TCP port takes a connection on a thread of its own. A test
that shows that a call sent nothing waits, with a bound, until the fake
has taken the connection (`connections()` of `FakeMultimeter`) before it
reads the lines, since `lines()` waits only for the connections taken so
far: `identifies_and_reads_over_one_connection`
(`src/devices/rigol_dm858/driver.rs`).

Once its queued replies run out, `FakeTransport` returns an empty reply,
where `SerialTransport` (`src/transport/serial.rs`) returns
`SerialError::Timeout` because no byte came before the timeout. So a
driver that sends a command without a reply through `send_and_receive`
passes its test through `FakeTransport` and fails at the instrument. Which
port such a driver builds on: [the reuse catalog](reuse-catalog.md#transports).
A missing reply in a test through `FakeTransport` is a queued
`Err(SerialError::Timeout { .. })`, as in `propagates_transport_timeout`
(`src/protocol/modbus.rs`). The IPS3608's tests queue no reply for a write
on its `FakePort`.

## A supply driver through the worker

A supply driver's tests in `driver.rs` call its methods, on a fake port
where the driver has a port. One more test runs the whole supply through
the one supply worker, as the app does:
`sim_psu_runs_end_to_end_through_the_worker` in
`src/devices/sim_psu/mod.rs`. A new driver's copy takes its folder's name,
`<folder>_runs_end_to_end_through_the_worker`, and no suffix for its
bytes, as [step D5 of the recipe](adding-a-device.md#way-2-a-driver)
decides. Where it sits and how tests are named:
[A device's files](code-style.md#a-devices-files) and
[Names](code-style.md#names). The worker and its test helpers are in
`src/kinds/supply/worker.rs` (the helpers in test builds only):

- `SupplyHandle::spawn(name, info, connect, wake)` starts the worker; a
  test passes the entry's name, its `SupplyInfo`, a `Connector` and
  `Arc::new(|| {})` as `wake`.
- `next_event(&handle)`: the next event; panics after 5 s without one.
- `until_data(&handle)`: the events up to the next `DataUpdated`, that one
  included; after a Connect, `Connecting`, `Connected` and the data.
- `written(&handle)`: the notice of the next write and the data read back
  after it; a poll's data before the notice is skipped.

```rust
let entry = ENTRY;
let Some(supply) = entry.kind.supply() else {
    panic!("{} is no supply", entry.id);
};
let info = supply.info;
let handle = SupplyHandle::spawn(entry.name, info, supply.connector(), Arc::new(|| {}));
let state = SupplyEvent::ConnectionStateChanged;

handle.send(SupplyCommand::Connect(info.defaults()));
let connected = until_data(&handle);
assert_eq!(
    connected[..2],
    [
        state(ConnectionState::Connecting),
        state(ConnectionState::Connected)
    ]
);
handle.send(SupplyCommand::Write(Write::Set(SupplyField::Voltage, 12.0)));
let (notice, data) = written(&handle);
assert_eq!(notice, "Voltage setpoint applied: 12.00 V");
assert_eq!(data.value(SupplyField::Voltage), 12.0);
```

The test sends each kind of write once and checks its notice and the data
read back; a write the supply refuses comes back as a notice with nothing
read back ("The Sim PSU has no buzzer"). The Sim PSU has no port, so the
`connector()` of its entry serves. A driver with a port hands the worker a
driver on its fake port instead, once: the `Connector` of
`the_ips3608_sends_the_pinned_frames_through_the_worker`
(`src/devices/fnirsi/supply.rs`) takes the driver out of a
`Mutex<Option<_>>` and does what `connect` does after opening the port;
after `drop(handle)` the test compares the bytes written with its pinned
frames.

That fake port must be `Send`: the driver runs on the worker's thread,
`SupplyDriver` is `Send` (`src/kinds/supply/mod.rs`) and a `Connector` is
`+ Send` (`src/kinds/supply/worker.rs`). The IPS3608's `FakePort` keeps
the bytes written in `Written`, an `Arc<Mutex<Vec<u8>>>`. A fake that
keeps them in an `Rc<RefCell<_>>`, as the FNB58 driver's `FakePort` does,
is not `Send`, and a driver on it does not compile there.

## Bytes from a document or from the instrument

A driver's tests pin its bytes: what it sends for each command and what it
makes of each reply. The end of the test's name says where its bytes come
from ([Names](code-style.md#names)); which bytes a status needs:
[CONTRIBUTING.md](../../CONTRIBUTING.md#devices). Bytes captured with
nothing known connected pin the form of a reply, not its unit or scale:
[Values against a reference](adding-a-device.md#values-against-a-reference).

## The test bench

`Bench` (`src/ui/console/testing.rs`, test builds) runs the whole app
without a window: demo mode, one page, the demo states asked for, and for
every active device a probe (`WorkerHandle::probe()`) in place of its
handle, so the test reads what the app sends and delivers what a worker
would send. Every frame runs `BenchControlApp::update`. A bench opens with:

- `Bench::supply(id, size, states)`: the starter devices and the supply
  `id`, of the list or a test profile, on its page; a locked supply starts
  unlocked unless `states` hold `DemoState::SupplyLocked`.
- `Bench::with_devices(ids, tab, size, states)`: exactly the devices
  `ids`, as `BCP_DEVICES` gives them; each supply locked or not as the app
  makes it.
- `Bench::with_extra(&TEST_PSU, size, states)`: the starter devices and a
  made-up supply outside the list (`TEST_PSU`, `TEST_BARE`), on its page;
  also a multimeter outside the list, as the experimental copy of the
  DM858's entry in `an_experimental_multimeter_starts_locked`. `TEST_PSU`
  has a setting of each kind (`TEST_SETTINGS`): the tests of the Settings
  section (`src/ui/console/supply/settings.rs`) run on it, and the
  DPS-150's settings run through the tests over `supply_ids()`.
- `Bench::scope(size, states)`, `Bench::meter(size, states)` and
  `Bench::multimeter(size, states)`. The multimeter is not in `STARTER`,
  so its bench opens the starter devices and the multimeter
  (`starter_and`); the bench of every device outside `STARTER` does. The
  DM858 is `verified`, so its page is free; the tests of the lock add
  `DemoState::MultimeterLocked`, as the supply's add `SupplyLocked`.
  `supply`, `with_extra`, `scope`, `meter` and `multimeter` each have a
  form with a display scale (`Bench::supply_at`).

Then:

- `bench.click("supply.output")` clicks the control that was drawn with
  that name (`controls::id`) in the last frame; `click_part`,
  `click_item`, `pick`, `type_into`, `key` and `hold` do the rest (the
  `Driver` trait).
- `bench.sent_to(id)` gives the commands sent to the supply `id` since the
  last call, as text: `["SetOutput(false)"]`. `sent()` gives the scope's,
  `meter_sent()` the meter's, `multimeter_sent()` the multimeter's.
- `bench.deliver(id, event)` hands a `SupplyEvent` to the app as the
  supply's worker would (also `deliver_connection` and `deliver_data`);
  the scope's, the meter's and the multimeter's events go into
  `bench.scope_events`, `bench.meter_events` and
  `bench.multimeter_events`.
- `bench.inst(id)`, `bench.scope_inst()`, `bench.meter_inst()` and
  `bench.multimeter_inst()` give the instrument to read; `with_supply`,
  `with_scope`, `with_meter` and `with_multimeter` call a closure with the
  instrument and the shell, as a frame does.

Examples: `a_click_on_output_sends_the_opposite_of_what_the_supply_reports`
(`src/ui/console/supply/readouts.rs`) clicks and reads `sent_to`;
`a_detected_port_fills_an_empty_one_and_marks_the_settings`
(`src/ui/console/supply/instrument.rs`) delivers events;
`the_meter_bench_opens_on_its_page_and_reads_what_goes_out`
(`src/ui/console/testing.rs`) sends a meter event. `Stage`, in the same
file, draws a single control or two in a 600 x 400 window.
`assert_labels_apart`, in the same file, checks that a trend's value
labels and time labels do not touch; it takes only value labels in V, A
or W. A trend in other units, as the multimeter's, does without it: its
fit tests (`assert_region_fits`) and a test of its widest labels
(`the_widest_value_labels_fit_at_every_size_and_scale` in
`src/ui/console/multimeter/trend.rs`) check that no label is cut.

Tests reach neither the user's settings nor the save dialog
([the hard rules](../../AGENTS.md#hard-rules)), nor a folder of another
test. How a test keeps to that:

- A test that writes or compares a settings file holds `settings_files()`,
  as `the_bench_leaves_the_settings_file_alone` does; `settings_path()` and
  `old_settings_path()` (`src/core/settings.rs`) give the files of its test
  process.
- A test sets `bench.app.save_file_answer` to `Some(Some(path))`, or to
  `Some(None)` for Cancel, before the click, and `Shell::pick_save_file`
  (`src/app/instrument.rs`) takes it, as in
  `a_save_answer_stands_in_for_the_dialog_in_tests` (`src/app/mod.rs`).
  Without an answer the bench, which is in demo mode, saves nothing and
  logs a line. A test of the dialog that answers in a later frame sets
  `save_dialog.opener` to the opener of a `StandInDialog` and answers it
  with `answer`, as
  `a_save_dialog_answers_its_save_in_a_later_frame_without_blocking_one`
  does.
- A test that needs a folder takes `TempDir::new(name)`
  (`src/ui/console/testing.rs`), an empty folder in the temporary folder,
  named with the process id and a counter, and removed on drop.

## Demo states and captures

Demo mode fills every active device with its demo data and reaches no
instrument; the variables and the states each takes are in
[the manual](../manual/README.md#demo-mode). In the code, `DemoState::ALL`
(`src/app/capture.rs`) lists each `BCP_STATE` token with its state, and a
state goes to every active device of its kind: `supply-wide` to every
supply. A new kind of instrument adds its states there, one with every
value at its widest among them, as `wide`, `supply-wide`, `meter-wide` and
`multimeter-wide` are ([Text that fits](ui-rules.md#text-that-fits)).
A kind that writes adds a state for its locked page, as an experimental
device of the kind starts, and one for each part that opens over or
beside it, as the multimeter's `multimeter-locked`, `multimeter-list`
(the function chip's list open) and `multimeter-console` (the console's
drawer open with entries), and its fit test runs each state alone and
with the widest state, each free and locked
(`the_whole_multimeter_page_fits_in_every_state_at_every_size` in
`src/ui/console/multimeter/mod.rs`).

A new supply needs no state of its own: the states show its demo
(`SupplyDemo` in `src/kinds/supply/demo.rs`), which `SupplyEntry::demo`
(`src/devices/mod.rs`) takes from a driver's `demo.rs` and from a
profile's `[demo]` values or the format's defaults
([docs/profiles.md](../profiles.md#demo-values)). No state shows its `data`
and `history`, `supply-wide` its `wide` (every value at its limit),
`supply-trip` its `trip`, and `BCP_DEMO=mixed` its `mixed`. Capture its
page in these four, the wide one at the smallest window, with the new
device's id for `<id>`:

```bash
mkdir -p target/captures
BCP_DEMO=1 BCP_DEVICES=<id> BCP_TAB=<id> BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/<id>.png cargo run
BCP_DEMO=1 BCP_DEVICES=<id> BCP_TAB=<id> BCP_STATE=supply-wide BCP_WINDOW=1200x740 BCP_CAPTURE=target/captures/<id>-wide.png cargo run
BCP_DEMO=1 BCP_DEVICES=<id> BCP_TAB=<id> BCP_STATE=supply-trip BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/<id>-trip.png cargo run
BCP_DEMO=mixed BCP_DEVICES=<id> BCP_TAB=<id> BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/<id>-mixed.png cargo run
```

- The capture cannot create its folder: without the `mkdir` the app prints
  `BCP_CAPTURE: cannot write ...` and exits with 1. It saves the window
  1.5 s after the start (`CAPTURE_AFTER_SECS` in `src/app/capture.rs`) and
  quits.
- The window opens on the active display. The app asks once for
  `BCP_WINDOW` in points (`with_inner_size` in `src/main.rs`), sets no
  size after that but the minimum of 1200 x 740 (`min_window_size` in
  `src/app/mod.rs`), and the capture saves the window as it is. On a
  display that holds `BCP_WINDOW` in points, `BCP_WINDOW=1440x900` gives a
  PNG of 1440 x 900 pixels at scale 1 and 2880 x 1800 at scale 2. Check
  with `file target/captures/<id>.png`. A capture of another size is never
  judged or compared: make a display that holds `BCP_WINDOW` in points, at
  the scale wanted, the active one, or choose a smaller `BCP_WINDOW`, not
  below 1200x740; then capture again.
- Look at each PNG (an agent reads it as an image) before saying a page is
  right. The fit tests find a control outside its region, two controls
  over each other and a cut text; they do not find a wrong value, a wrong
  unit or a page that looks wrong.
- A capture shows the demo values of when it was taken. After a later
  change to the demo values, such as a profile's `[demo]` or a driver's
  `demo.rs`, take the captures again and look at them again.
- `scripts/screenshots.sh` remakes the README's four images in
  `docs/images/`, which show the starter devices; run it only when one of
  them changes. It needs an active display with scale 1 and at least
  1440 x 900 points; `scripts/screenshots.sh --verify docs/images` only
  checks their pixel sizes.

## Hardware tests

A test that needs an instrument is `#[ignore = "<what it needs>"]`, so that
the four checks skip it. There are six: `hardware_round_trip`
(`src/devices/fnirsi/driver.rs`, "needs an IPS3608 on FNIRSI_PORT"),
`fnb58_hardware_stream` (`src/devices/fnb58/driver.rs`) and
`fnb58_runtime_session` (`src/devices/fnb58/runtime.rs`), both "needs an
FNB58 on USB", `dm858_hardware_reads`
(`src/devices/rigol_dm858/driver.rs`, "needs a DM858 on DM858_HOST"), and
`dps150_hardware_reads` and `dps150_hardware_settings_round_trip`
(`src/devices/fnirsi_dps150/driver.rs`), both "needs a DPS-150 on
DPS150_PORT".

What such a test may change and who runs it are
[hard rules](../../AGENTS.md#hard-rules). The commands, with what each
needs: [the manual](../manual/README.md#hardware-tests).

## Worker tests must not flake

A test that runs a real worker thread waits for the worker's events, never
for a time: it blocks on the next event with a bound that only ends a
failed run (`next_event` waits 5 s, `EVENT_WAIT` in the tests of
`src/devices/rigol/runtime.rs` 10 s) and never sleeps and then looks. Where
time is what the test checks, its bound has room:
`a_connected_scope_worker_reads_a_snapshot_every_second` takes 0.9 s to
5 s between two reads. A fake may sleep to stand for a silent instrument
(`ScriptedPort`); the test still waits for events.

A worker that polls takes its interval as a parameter of its loop, so that
its tests run many polls in little time: `spawn` in
`src/devices/rigol_dm858/runtime.rs` runs `worker_loop` with
`POLL_INTERVAL`, its tests with 10 ms through `WorkerHandle::start`. The
scope's worker does the same (`polling` in the tests of
`src/devices/rigol/runtime.rs`); `a_connected_scope_worker_reads_a_snapshot_every_second`
runs it with `POLL_INTERVAL` and waits a second for each poll.

Before its commit, a new test that runs a worker passes 20 times in a row
and 3 times while the whole suite runs beside it, as the pins of
`src/devices/rigol/runtime.rs` did. Run the test binary itself, so that no
cargo lock keeps the runs apart, the test by its whole path with
`--exact`, and count a run only when it says `1 passed; 0 failed`: a
misspelt name runs no test and still exits with 0, and a name that is part
of another runs both.

```bash
BIN=$(cargo test --locked --no-run 2>&1 | sed -n 's/.*Executable unittests src\/main.rs (\(.*\))/\1/p')
TEST=devices::sim_psu::tests::sim_psu_runs_end_to_end_through_the_worker
for i in $(seq 20); do "$BIN" -q --exact "$TEST" | grep -q '1 passed; 0 failed' || { echo "failed in run $i"; break; }; done
for i in 1 2 3; do "$BIN" -q >/dev/null 2>&1 & "$BIN" -q --exact "$TEST" | grep -q '1 passed; 0 failed' || echo "failed in run $i"; wait; done
```

A failure there is fixed in how the test waits, never in what it expects.
