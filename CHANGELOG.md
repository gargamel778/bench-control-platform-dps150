# Changelog
## 2026-11-16

### Guides for adding your own instrument

- Each rule is stated once, at its home, and every other place links it or
  names it in one line with the link: the README sums up each way in a
  line or two, `testing.md` alone lists the guards, the two folder
  `AGENTS.md` files hold one line per local rule, `testing.md` links the
  hard rules on outputs, hardware tests and test isolation, and the
  `Device` template points at `AGENTS.md` for the files of every way.
  `src/devices/AGENTS.md` no longer names the scope or the meter, so the
  files of the third way in `AGENTS.md` and the recipe's list of the docs
  that name each kind leave it out, and that list names the sentence on a
  second scope or meter in the testing guide.
- `CONTRIBUTING.md`, the merge request templates and the README point at
  the guides. `CONTRIBUTING.md` leads with adding your own instrument,
  lists the four checks with `--locked` as the pipeline runs them, keeps
  the rules on a device's status, its `revision`, its captured bytes, its
  page and its credits, and links the recipe for the steps and `AGENTS.md`
  for the files each way touches in place of its own lists; it says that
  the recipe's third way covers a new kind, which is still more work than
  a supply and starts in an issue with a maintainer, and that an agent's
  contribution follows the same rules for devices. The `Device` template
  asks for the checks with `--locked`, the status `experimental` until
  review, the device page's eight sections and its credits, unlocking
  control of an `experimental` supply, memory presets, the buzzer and a
  protection trip where the supply has them, the files of the device's
  way as `AGENTS.md` lists them, a supply driver's `revision`, and the
  name of the test built from captured bytes; its hardware list is a
  supply's, and a scope or a meter lists its own operations. It says what
  to write for a device written without the instrument, and it and
  `CONTRIBUTING.md` point at
  `docs/profiles.md` for a profile's debug log, which now says that its
  start also saves your settings when a setting changes. The `Default`
  template asks for the checks with `--locked` and names
  `docs/profiles.md` among the docs to keep true. The README leads each
  way with its step in the recipe, says that a new kind has its guide and
  still needs a maintainer, dates the Linux run (0.6.0), names the worker
  handle in `src/core/` and says that the workers run outside demo mode.
  The README and `CONTRIBUTING.md` give the driver's way to a supply with
  a protocol or timing of its own, and `CONTRIBUTING.md` gives the third
  way also to a supply that the supply contract cannot carry. The code
  style and the reuse catalog link `AGENTS.md` for the files a merge
  request changes, and the recipe asks for the page design in the
  instrument's issue.
- `AGENTS.md` is the short start for agents, at most 150 lines: what the
  project is, led by adding your own instrument; the commands; a map of
  one line per folder; the hard rules, one bullet each, the one on colours,
  fonts, controls and regions linking the UI rules, which now hold the
  egui widgets that remain and the one colour literal; the files each of
  the three ways adds or changes, with the recipe's steps linked; the
  definition of done, which links the testing guide for what each guard
  checks; what an agent cannot do; and a link to every guide. Links to its
  section on adding a device follow its new name. `docs/architecture.md`
  gets a section on the kinds and, under the import table, what each
  layer knows and never knows; its guards row links the testing guide's
  list of them. `docs/platforms.md` dates its results (Linux at 0.6.0,
  macOS at 0.9.0) and links the testing guide for
  the four checks, and the README says that a start without demo mode
  loads and saves your settings. New tests keep `AGENTS.md` and the
  architecture at most 150 lines and each `AGENTS.md` under `src/` at most
  60, check that `AGENTS.md` links every guide, fail on a CLAUDE.md
  anywhere in the checkout (`.gitignore` now keeps out the pipeline's
  `.cargo-home`, which holds the sources of the dependencies), and fail on
  a `cargo run` without a value for `BCP_DEMO=` or a `cargo test` with
  `--ignored` or `--include-ignored` in the guides an agent follows.
- A recipe for adding a device, `docs/contributing/adding-a-device.md`,
  holds the steps of each way, each with its file, what to copy and reuse
  and the check that proves it: which way a device takes; its page in
  `docs/devices/`, written before the code, with the skeleton of its head
  table and its eight sections; a supply profile from the register table
  to the checks; a supply driver from a copy of the simulated supply, with
  its entry in the device list, its port, its `INFO`, its tests over a
  fake port (the test through the worker keeps its fixed name) and its
  demo; and an instrument of a new kind, planned with a maintainer, with
  every place it touches in the code and the docs and a search for the doc
  lines that name the meter's parts or count the kinds. `src/devices/AGENTS.md`
  holds the local rules of the device code, each with a link to its home.
  The profile guide, the simulated supply's page and its module comment
  link the recipe in place of their own steps, the code style guide and
  the testing guide say that the test through the worker keeps its fixed
  name, and the simulated supply's page says that a start without demo
  mode loads and saves your settings.
- UI rules, `docs/contributing/ui-rules.md`, say how a page looks and
  behaves, each rule with the place in the code that holds it: fixed
  regions and breakpoints in each page's `layout.rs`, one job for each
  colour, the font families, numbers that do not jump, values in amber
  until the instrument reports them, named controls of a fixed size, the
  wheel that changes values only over the scope's plot, text that fits or
  is cut with the whole text on hover, the click hold and the two-click
  arming, the fit at every size and scale, and the design of a new kind's
  page, which goes to a maintainer before its code.
  `src/ui/console/AGENTS.md` holds the local rules of the page code, each
  with a link to its home: the instrument next to its page and alone in
  sending to its worker, what a page folder imports, the test bench.
- A reuse catalog, `docs/contributing/reuse-catalog.md`, leads from a need
  to the piece of the tree that serves it, the file that defines it and one
  place where it is used: the transports and which port a new serial driver
  builds on, the protocol clients, the fakes, the supply kind, the workers
  and the shell, the pieces of a page, and what the tree lacks (SCPI over
  serial, USBTMC, VISA, Bluetooth LE, a line-based text client over
  serial). A new test checks that each file defines the items its row names
  and that each example still names one of them. `AGENTS.md` links the
  catalog in place of its own list.
- A testing guide, `docs/contributing/testing.md`, says how the app is
  tested without an instrument: the four checks and how to run one test,
  the tests a new device runs through without a line of its own, the fakes
  and what each stands in for, a supply driver's test through the worker,
  where a test's bytes come from, the test bench, the demo states and
  captures a new supply needs, the hardware tests, and how a test that runs
  a worker is kept from failing at random. `CONTRIBUTING.md` asks a test
  built from captured bytes of every `verified` driver, no longer of every
  driver of a real instrument; an `experimental` driver written without the
  instrument tests the bytes of its protocol document and says so in its
  tests' names.
- A code style guide, `docs/contributing/code-style.md`, holds what
  `cargo fmt` and clippy do not check, each rule with its example in the
  code: the files of a device's folder and what goes in each, names (ids,
  no device prefix inside a device's folders, units, tests as sentences that
  say where their bytes come from), error texts and log lines, comments, the
  text rules, and the form of a commit and a merge request.
- New tests check the docs and the device list: every link of the guides,
  the manual, the device pages and the templates leads to a file of the
  repository, and an anchor to a heading as GitLab names it; every path they
  name in backticks exists, in the same case; the page of each device that is
  not simulated has the sections Status, What was tested, Transport
  parameters, Protocol, Quirks and timing, Limits, Not supported or not
  confirmed and Sources and licenses, in this order; and `DRIVERS` in
  `src/devices/mod.rs` has one line per driver folder, in the order of the
  ids, and a new driver's folder is its id with `_` for `-`. The profile
  guide's example of a build error names `profiles/<id>.toml` instead of a
  file that does not exist.
- Comments in the code and in the HM310T profile say their reasons in words
  instead of citing the numbers of planning documents that are not part of
  the repository, and point at no design file a clone does not have. A new
  test fails on any line of the code, `build.rs`, the profiles, the guides or
  this changelog that cites such a number again. What the app shows and sends
  stays the same.

### Version 0.9.0

- The version is 0.9.0, was 0.8.0.

### Guard rails for the shell and the device pages

- New tests keep the instruments where they belong: the shell (`src/app/`,
  the console's own files and `src/core/` but the settings) names no device,
  in any case; each device page takes only its own device's modules (the
  scope's and the meter's their model, their instrument also its worker and
  demo data; the supply page none); `src/app/` takes no device, transport or
  protocol; and no file of `src/devices/`, `src/kinds/` or `src/core/` names
  egui. Every device of the list, started alone in demo mode, gets its
  instrument and a tab with its name, a green dot and its values; a start
  outside demo mode starts exactly the workers of the active devices, and the
  scope's opens no connection before Connect. An instrument's `apply_state`
  returns nothing any more. What the app shows and sends stays the same.

### The scope's settings in a table of its own

- The oscilloscope keeps its settings in the table `[devices.rigol-dho924s]`
  of `settings.toml` (`host`, `port`, `timeout_ms`, `measurement_slots`,
  `waveform_rate_hz`), as the supplies do: each value comes from the table,
  then from the older key (`rigol_host` and the like), then from its default,
  and every save while the oscilloscope is active writes both with the same
  values, so that a build of 0.8.0 or older loads the file as before. A
  build of 0.7.0 or 0.8.0 keeps the table and saves a change of the scope's
  settings in the older keys only, which this app then does not see and
  overwrites while the oscilloscope is active; the manual says how to keep
  such a change. A
  `rigol_measurement_slots` of the wrong type no longer costs the whole
  file: the scope takes its next value. The settings code (`src/core/`)
  holds no type of a device any more.

### The supplies' instrument next to their page

- A supply's instrument (`SupplyInstrument`) and its tab's summary
  (`supply::summary`) live next to the supply page, in
  `src/ui/console/supply/`, as the scope's and the meter's do; `src/app/`
  holds the shell alone. What the app shows and what it sends to the
  supplies stay the same.

### The scope as an instrument

- The oscilloscope and the FNB58 are instruments of the app's shell, as
  the supplies are: the scope's worker handle, its readings, waveforms,
  screenshot, console, stepped values, settings and the state of its page
  live in `ScopeInstrument`, next to its page, which draws from it; the
  shell keeps no device state. What the app shows and what it sends to the
  scope stay the same.
- In demo mode the scope's "Waveform CH1, CH2 updated" now comes with the
  scope's other lines: the Logs page lists each device's lines in tab
  order, after the demo's own line.

### The meter as an instrument

- The FNB58 is an instrument of the app's shell, as the supplies are: its
  worker's handle, its readings, trend and recordings and the state of its
  page live in `MeterInstrument`, next to its page, which draws from it;
  the shell lends every instrument the save dialog. What the app shows and
  what it sends to the meter stay the same.

### One handle for every worker

- The workers of the oscilloscope, the FNB58 and the supplies share one
  handle (`WorkerHandle`, `src/core/worker.rs`), and the oscilloscope's and
  the FNB58's wake the UI through a callback, as the supplies' did, instead
  of egui's `Context`. What they send to the instruments, in which order
  and how often stays the same.

### The scope and the meter in the log

- The Logs page and the status bar name the oscilloscope and the FNB58 by
  their device ids, `rigol-dho924s` and `fnirsi-fnb58`, were `rigol` and
  `fnb58`; every device's lines now carry its id, as the supplies' did.

## 2026-11-15

### Version 0.8.0

- The version is 0.8.0, was 0.7.0.

### The profile reference

- `docs/profiles.md` explains supply profiles: what a profile is and what
  it cannot say, how to add one, every key of the format with its default
  and its check, what the engine reads when, how it writes, what connect
  sends, the demo values, and the HM310T's profile as the worked example.
  Two tests keep it true: it shows `profiles/hanmatek-hm310t.toml` as it
  is, and it names every key of the full test profile.
- `README.md`, `AGENTS.md`, `CONTRIBUTING.md` and `docs/architecture.md`
  point at the profile first: a Modbus RTU supply with plain registers is
  a profile and its page in `docs/devices/`, a supply with a protocol of
  its own a driver folder like `src/devices/sim_psu/`. `CONTRIBUTING.md`
  says that an `experimental` supply starts in readings only until the
  user unlocks control at the bench, and that the unlock is kept until the
  profile's values or the driver's `revision` change.
- The guides that say to copy a supply also say to set the copy's status to
  `experimental` (`status = "experimental"` in a profile,
  `Status::Experimental` in a driver's `ENTRY`): the HM310T's profile is
  `verified` and `sim-psu` is `simulated`, so a copy left as it is would
  not start in readings only.
- The `Device` merge request template asks for "Captured bytes": a
  driver's test, or a profile's debug log of one session with the
  instrument; its checklist has a line for a profile's two files.
- `docs/architecture.md` lists `src/ui/console/logs.rs` among the files
  that name the IPS3608 (in a test), which it left out before.

### The supply page in readings only

- The page of a supply in readings only says so: the line `Readings only.
  All outputs off skips it.` in the Connection section and the caption
  `readings only` on the output switch. Every control that writes is
  disabled (the output switch, the setpoint and protection rows, the memory
  tiles and their store buttons, the buzzer), with the hover text
  `Readings only: unlock control in the Connection section`; its readings
  show as on any other supply. No value of such a supply becomes pending,
  so no "did not confirm" warning follows a value it was never sent.
- Unlock, right of Connect, unlocks control with the page's two-click
  arming (`Click again`, a second click 0.5 to 3 s after the previous one)
  while the supply is connected and has reported; then it reads `Unlocked`
  and the line `Control unlocked.` Nothing on the page moves on unlock; the
  Device section of such a supply sits one line lower than on a free one.
- The demo state `supply-locked` puts every active supply into readings
  only.

### Readings only for an experimental supply

- A supply whose device nobody has confirmed on the instrument
  (`experimental`) starts in readings only: no write leaves the app for it,
  whatever asks for one (output, set values, memory, buzzer); Refresh, Scan,
  Connect and Disconnect still go out. It is unlocked only while its
  settings table holds `unlocked` with the mark of what it runs on now
  (`profile` and 16 hex digits, or `revision` and a number for a driver); a
  mark that no longer matches locks it again and stays in the table until
  the next unlock writes the new one.
- "All outputs off" skips a supply in readings only, never silently: its
  hover text names whom it would skip, and its one log line, which the
  status bar shows, names whom it skipped (`All outputs off; skipped
  <names>: readings only`, or `All outputs off switched nothing; skipped
  <names>: readings only` when no other output was on). It stays enabled
  while such a supply's output is on.
- No supply of the list is experimental, so nothing changes for them.

### The HM310T runs from its profile

- The HM310T runs from its profile `profiles/hanmatek-hm310t.toml` through
  the profile engine; its hand-written driver (`src/devices/hanmatek/`) is
  gone. The build finds each file in `profiles/` and checks it: a profile
  that fails a check fails the build with its file and key. Every write is
  the same as before, byte for byte; its settings, its tab names and its
  `BCP_TAB` name `hanmatek` stay.
- The checks bound the limits to what the supply page can show:
  `limits.voltage` and `limits.current` below 100, also as a memory tile
  shows them (99.995 V at a preset scale of 100 is `100.00 V` and refused),
  and every limit in at most seven characters as each of its set fields
  shows it, the set voltage and current, OVP, OCP and OPP (below 10000 W at
  an OPP scale of 100). The two offsets of a preset slot span at most 125
  registers, the most one read gets. The HM310T's profile passes them as it
  is.
- The supply page's header shows a name or a line of maker and limits too
  long for its place cut, with the whole text on hover; one that fits is
  drawn as before. Every other text that a slot cuts still fails the page's
  fit tests.
- Its poll no longer reads the comm address. The full read (on connect, on
  Refresh and after a buzzer or preset command) reads it right after the
  model, and the Device section shows it as read, also above 255, where the
  driver failed the read.
- Connect no longer reads the output register first: the first exchange is
  the full read.

### Supplies that lack a part

- A supply's contract (`SupplyInfo`) can say that the supply lacks OVP, OCP
  or OPP (`missing`), memory slots (`slots` 0) or a protection status
  (`has_trips`). Its page keeps everything in its place: a missing
  protection field keeps its row with "not available" in place of the
  stepper and its readout's bar goes up to the supply's limit (`max 30 V`
  under the digits), a supply without slots shows "not available" in the
  memory strip, and one without a protection status shows no protection
  chip.
  Nothing is sent for a field or a slot the supply lacks. No supply of the
  list lacks anything, so their pages stay as they were.

### Version 0.7.0

- The version is 0.7.0, was 0.6.0.

### Merge requests for an instrument

- The guides say that the project is on its way to 1.0 and that a merge
  request for an instrument makes sense from 1.0 on, since until then the
  code an instrument builds on changes with every step. Until then an
  instrument request as an issue is welcome (`README.md`, `CONTRIBUTING.md`,
  the `Instrument-request` issue template).

### The simulated supply sim-psu

- `sim-psu` is a power supply in memory, with no instrument and no port:
  voltage and current setpoints, OVP, OCP and OPP, an output, six presets
  and a fixed 10 ohm load, in CV or CC, and a trip when a reading goes above
  a protection value. It is `simulated`, has its page
  `docs/devices/sim-psu.md`, and gets a tab only when `BCP_DEVICES` or
  `active_devices` names it, for example
  `BCP_DEMO=1 BCP_DEVICES=sim-psu cargo run`.
- The guides point at `src/devices/sim_psu/` as the supply to copy: a new
  supply is its folder, its page in `docs/devices/` and two lines in
  `src/devices/mod.rs` (`README.md`, `AGENTS.md`, `CONTRIBUTING.md`,
  `docs/architecture.md`). Tests check the device list against the device
  pages' head tables, the README rows of the four starter devices, the
  names the shell may not mention, the imports between the layers and each
  supply's contract. The `Device` merge request template asks for the
  device page.
- `CONTRIBUTING.md`: a change to the registers or writes of a `verified`
  device needs the `Device` template's evidence again, or sets the device
  back to `experimental`. The maintainer adds a new device's line here when
  merging.

### The active devices

- `BCP_DEVICES` names the devices that get a tab, by id and in tab order,
  for example `BCP_DEVICES=fnirsi-ips3608,fnirsi-fnb58`, also in a normal
  start. Without it the app takes `active_devices` from `settings.toml`, else
  the four of before. A device that is not active has no tab, no worker, no
  port scan and no demo data, and "All outputs off" leaves it alone; its
  settings stay as they are.
- In `BCP_DEVICES` an unknown or repeated id, commas without any id or more
  than five ids end the start with exit code 2 and one line; an empty
  `BCP_DEVICES` counts as unset. In `active_devices` an unknown or
  repeated id, and any after the fifth, is left out with a warning on the
  Logs page.
- A mistyped `active_devices` (anything but a list of strings, the device
  ids), an entry of `devices` that is not a table, and a `devices` that is
  not one, no longer cost the whole `settings.toml`: each is left out with a
  warning on the Logs page and the rest of the file loads. The next save does
  not write a left-out value back; an active supply writes its own table in
  its place.
- `BCP_TAB` takes a device id, and still the old names (`rigol`, `hanmatek`,
  `fnirsi`, `fnb58`) and `logs`. A page of a device that is not active ends
  the start with exit code 2, and so does a `BCP_STATE` state that no active
  device takes.
- `settings.toml` gets the key `tab`, the open page's id or `logs`, which the
  app reads before `selected_tab`; a `tab` of a device that is not active
  falls back to `selected_tab`, then to the first page. `selected_tab` keeps
  the old names for builds of before.
- `scripts/screenshots.sh` names its pages by id.

### A settings table per supply

- `settings.toml` keeps each supply's connection settings in a table of its
  own: `[devices.hanmatek-hm310t]` with `port`, `baud`, `slave` and
  `timeout_ms`, `[devices.fnirsi-ips3608]` with `port` and `timeout_ms`. The
  app reads the table first, a missing or mistyped value from the older keys
  (`hanmatek_port` to `fnirsi_timeout_ms`), then the default, so a file of
  before loads with every value. It writes the older keys alongside with the
  same values, so a build of before still loads the file. Tables with other
  names are kept as read. A build of before drops the tables when it saves,
  and with them every value only a table holds, such as `slave = 300`.

### One supply instrument per supply

- The Logs page and the status bar name a supply by its device id,
  `hanmatek-hm310t` and `fnirsi-ips3608`, were `hanmatek` and `fnirsi`; the
  oscilloscope keeps `rigol`, the FNB58 `fnb58`. The Logs page cuts no
  source: the space for it grows with the widest one.
- Connect without a port logs "Choose a serial port for the HM310T first."
  and "Choose a serial port for the IPS3608 first.", were "Choose a Hanmatek
  serial port first." and "Choose an IPS3608 serial port first.".
- The app keeps each supply's state, worker handle and connection settings in
  one supply instrument (`src/app/supply.rs`), and each supply's demo data
  comes from its device folder (`demo.rs`). `settings.toml` keeps its keys
  and values.

### The device list

- `src/devices/mod.rs` lists the devices, one entry per device folder. The
  tabs are those of its starter list, in the order of before, and a page is
  selected by the device's id.
- A `settings.toml` without `selected_tab`, or with a value no build writes,
  loads and opens the first page, the oscilloscope; before, the whole file
  gave way to the defaults. The app still writes only `Rigol`, `Hanmatek`,
  `Fnirsi`, `Fnb58` or `Logs` there, which a build of before reads.

### One worker for both supplies

- The HM310T and the IPS3608 run on one supply worker
  (`src/kinds/supply/worker.rs`), a thread per supply, instead of a worker
  of their own each. What they send, in which order and how often stays the
  same: a poll after 500 ms without a command while connected, a read-back
  after every write. A Connect while connected, which no control sends,
  ends the HM310T's old connection before it opens the new one, as for the
  IPS3608.
- A command that reaches the HM310T's worker without a connection logs
  "HM310T is not connected", was "Hanmatek is not connected".

## 2026-11-14

### Version 0.6.0

- The version is 0.6.0, was 0.5.0. `Cargo.toml` has the package metadata:
  description, license (`MIT OR Apache-2.0`), repository, keywords and
  categories, and `publish = false`.

### Classic interface removed

- The Classic interface is gone: its movable cards, the layout presets and
  profiles, its sidebar, and the "Classic UI" button of the status bar. The
  fixed pages are the app's only interface.
- `BCP_UI` is not read any more, and `BCP_TAB=overview` is an error. `HCP_UI`
  still ends the start; its line names no new variable.
- `settings.toml` has no `card_layouts`, `layout_profiles` and `ui_mode` any
  more. In an older file they are ignored and dropped at the next save; a
  stored Overview tab opens the oscilloscope page.
- The latest log entry in the status bar has the room the button had.
- `egui_plot` is no longer a dependency.

### Renamed to benchControlPlatform

- The project is called benchControlPlatform, was homeControlPlatform. The
  package and the binary are `bench-control-platform`, were
  `home-control-platform`.
- The settings folder is `benchControlPlatform`, was `homeControlPlatform`.
  Every start outside demo mode that finds no `settings.toml` in the new
  folder copies the one from the old folder, if there is one; the old file
  stays as it is.
- The environment variables are `BCP_DEMO`, `BCP_UI`, `BCP_TAB`,
  `BCP_WINDOW`, `BCP_CAPTURE` and `BCP_STATE`, were `HCP_...`. Each of the
  six old variables ends the start with exit code 2 and a line that names
  the new one; other names that start with `HCP_` are left alone.

### FNB58: write gap across connections

- Every write to the meter comes at least 100 ms after the previous one,
  also when that one went to an earlier connection: before a Disconnect, a
  Connect that replaces the running connection, a stream error, or a
  connect that sent its start and failed. Before, the gap held within one
  connection only, so Classic and the tab bar could send a start right
  after the last keepalive or a failed start. A connect waits for the gap
  before it drops the reports left from the earlier connection, so a quick
  reconnect takes up to 100 ms longer; Connecting, Connected and errors are
  reported as before.
- The two hardware tests wait 200 ms before their first write: each starts
  without knowing the last write of the test run before it.

### New interface, stage 4: FNB58 page

- The FNB58 has its own page in the new interface, in place of the pinned
  cards: a header with the connection, the REC chip, Record or Stop
  recording and Connect or Disconnect; readouts of voltage, current and
  power with D+, D- and the temperature; a trend of three strips; and a
  column with Session totals, Recording and Device. All regions sit in
  fixed places.
- The stand-in pages are gone: all four instruments have their own pages.
- Voltage and current show four decimals, power three. From 1360 px page
  width the readouts use their large digits.
- Voltage, current and power are three strips over one time axis, the
  meter's own sample time, each with its own value axis of three rows:
  voltage around its data, at least 0.1 V high; current and power from
  zero. The window (30 s, 1 min, 5 min, 10 min) is the same setting as
  Classic's trend.
- The strips show no values under the pointer, unlike Classic's trend; a
  click or the wheel on them does nothing.
- One click on Clear empties the trend of both interfaces and leaves the
  totals and the recording alone.
- Reset needs two clicks, where Classic resets on one: the first arms it
  ("Click again") for 3 s, and a second click at least 0.5 s and at most
  3 s after the previous click on it resets the totals; a click less than
  0.5 s after it arms it anew, so a burst of clicks never resets. Leaving
  the page or losing the connection disarms it.
- A click on Connect or Disconnect, or on Record or Stop recording, less
  than 0.5 s after the previous click on the same button does nothing. A
  double click on Disconnect does not connect again, and one on Stop
  recording opens no save dialog.
- "Connect" is off while connecting, where Classic leaves it on; Record
  and Reset need a connection. While the meter is not connected and no
  recording runs, only Connect, Scan, Clear and the window work.
- When the meter goes away during a recording, its last readings and
  totals stay, dimmed. Once the recording has ended, the header has no
  REC chip, Record is off until the meter is connected again, and the
  Recording section keeps the ended recording's file, elapsed time and
  rows, marked "Stopped" and dimmed.
- Tab reaches nothing on the page; Space and Enter after Tab send nothing.
- `HCP_STATE` has five meter states: `meter-off`, `meter-idle`,
  `meter-wide`, `meter-cleared`, `meter-armed`.

### New interface, stage 3: supply pages

- The HM310T and the IPS3608 have their own pages in the new interface,
  in place of the pinned cards: a header, readouts of voltage, current and
  power with the output switch and the Set and Limit rows, six memory
  tiles, a trend, and a column with Protection, Connection and Device. All
  regions sit in fixed places.
- Each readout has a headroom bar against OVP, OCP or OPP.
- Set, Limit and the protection values go up to the HM310T driver's 30 V,
  10 A and 300 W, and on the IPS3608 to what it reports, at most its
  driver's 36 V and 8.2 A.
- A click on - or + steps a value (Shift ten steps, Alt one resolution
  step). A stepped value is amber with apply and discard; nothing is sent
  until apply or Enter. Discard or Esc drops it.
- A typed value is sent on Enter at once.
- A typed value outside 0 and the field's limit, or text that is no
  value, is refused, not clamped; nothing is sent.
- The new page rounds a typed value to 0.01 V and 0.001 A as its fields
  show it, while Classic sends an IPS3608 value as typed, so a finer value
  can only be set in Classic.
- A sent value stays amber until the supply reports it; after 3 s without
  that, the field falls back and the log gets one warning.
- Enter applies only the field stepped or opened last, and not after a
  press outside its row, or while a text or number field or the Port list
  has the keyboard. On a stepped value Enter and Esc do nothing in the
  frame in which a mouse button is pressed.
- Leaving the page drops what was not sent; a sent value keeps its 3 s
  check. The end of the connection drops every pending value, a sent one
  too, without a warning. A recall drops the Set and Limit values that
  were stepped or not yet confirmed, and leaves OVP, OCP and OPP alone.
- The output switch ignores a click less than 0.5 s after the previous
  click on it, so a double click counts once.
- One click on a memory tile recalls it, unless the output is on or the
  page switched it on less than 2 s ago. Then the first click arms the
  tile for 3 s, and a second click recalls if it comes at least 0.5 s and
  at most 3 s after the previous click on that tile; a click less than
  0.5 s after it does not recall and arms it anew. A click on another
  tile arms that tile instead.
- The store button writes the setpoints the supply reports, with one
  click.
- Until a supply is connected and has reported since, only these controls
  work: Connect or Disconnect in the header and in the Connection section
  (Connect is off while connecting), the Connection section's fields and
  Scan ports, the trend controls, and Refresh once the supply is
  connected. While it is not connected its last values are dimmed.
- "Connect" is disabled while connecting, "Refresh" unless connected.
- The trend shows voltage and current, or power, over the last 1, 5 or 15
  minutes, and draws no line across more than 5 s without a sample.
- Tab reaches only the page's text and number fields, and the Port list
  while it is open.
- From 1440 px page width the readouts use their large digits.
- `HCP_STATE` has six supply states: `supply-wide`, `supply-off`,
  `supply-trip`, `supply-pending`, `supply-armed`, `supply-power`.

### Linux

- The app builds and passes its checks on Linux, tried in the Docker image
  `rust:1.94.1` (Debian 13.4, aarch64): `cargo fmt --check`, `cargo build
  --locked`, `cargo clippy --locked --all-targets -- -D warnings` without a
  warning, and `cargo test --locked` with 401 passed, 0 failed, 3 ignored
  (the hardware tests). The build needs `pkg-config` and `libudev-dev`. No
  change under `src/` was needed. The app was not started on Linux.
- `docs/platforms.md` describes macOS, Linux and Windows; every statement
  says whether it was tried.

## 2026-11-13

### New interface, stage 2: fixes

- Measurement values and the dT, 1/dT and dV cells no longer cut values
  of 9 to 11 characters on a display with scale 2 or 1.5 (Retina).
- The window minimum is sent again on every zoom change, so the new
  interface keeps its 1200 x 740 points at any zoom.
- The tab bar and the status bar are no longer in the keyboard focus
  order: after Tab, Space or Enter no longer selects a tab, connects,
  switches all outputs off or switches the interface.
- The oscilloscope shortcuts wait one frame after each Tab, until the
  focus has settled: a key right after Tab out of the SCPI field no longer
  reaches the scope.
- A plot drag ends when a new time axis arrives while the button is down;
  no view of the old axis is left.

### Classic

- The Fit view of the oscilloscope plot keeps the waveform's time axis
  while the trigger channel is shown; the "T" label at its left edge
  pushed the axis out on every frame.

## 2026-11-12

### New interface, stage 2: oscilloscope page

- The oscilloscope has its own page in the new interface, in place of the
  pinned cards: a toolbar (run control, timebase, trigger, view, live,
  capture, export, SCPI), the plot, four channel tiles and an inspector
  with measurements, cursors, acquisition and the tabs Screen, Export and
  Device. All regions sit in fixed places; the toolbar has one row from
  1409 px window width, two below.
- New "Screen" view: every channel is drawn in its own V/div and offset,
  as on the scope's screen. "Fit" puts all traces on one volt axis. The
  trigger level is a dotted line where it is on screen, or the "T" tag at
  the top or bottom edge.
- Channel tiles with switch, coupling, V/div, offset, BW 20M and Invert. A
  click on a tile makes its channel the focus channel for the wheel, the
  volt labels and the voltage cursors; the chip shows or hides the trace.
- Values can be typed with or without a prefix and unit (`200u`,
  `1.5 ms`, `500 mV`); Enter sends, Esc cancels.
- A changed value is amber until the scope confirms it. A failed read
  shows `--`, with the read error on hover.
- Stepper buttons repeat while held.
- When the focus channel is switched off, the focus moves to the
  lowest-numbered channel that is on and shown.
- Measurements and cursors show four significant digits.
- SCPI console as a drawer under the plot; the field keeps the keyboard
  after Enter, Query and Send, and Up and Down recall earlier commands.
- `HCP_STATE` puts the demo data in states such as `scope-off`, `wide` or
  `drawer` (see README).
- Demo mode fetches no waveform or screenshot and opens no file dialog.
- Classic is unchanged apart from the demo-mode rule above.
- A measurement shows `--` after its kind or channel is changed, until the
  scope reports a result for the new setting.
- Enter on a value field that was not changed closes it and sends nothing.
- Picoseconds can be typed (`500p`, `500 ps`).
- The window cannot be made smaller than the new interface needs, also
  when it is zoomed with Cmd and + or -.
- The focus channel moves only when the scope reports it off, not after a
  failed read.
- Tab no longer reaches the buttons of the oscilloscope page.
- A plot view moved by dragging goes back to the scope screen when the
  time axis changes or the scope disconnects.

## 2026-11-11

### New interface, stage 1

- A second interface, "New", next to the card UI ("Classic"). "Classic UI"
  in the status bar and "New UI" in the Classic sidebar switch between
  them at runtime; instruments stay connected. The choice is stored as
  `ui_mode`, and New is the default.
- Tab bar on every page: connection, state and key values of all four
  instruments (run state, timebase, trigger level and sample rate of the
  scope; V, A, W and output state of the supplies, CV/CC for the IPS3608;
  V, A, W and recording time of the FNB58). A tab without a connection
  offers Connect, or Scan when no FNB58 is found, and shows a connection
  error in place of the values.
- "All outputs off" switches off every connected supply whose output is
  on.
- Status bar with the latest log entry (a click opens the log), the
  oscilloscope shortcuts and the version; Logs page with Copy All and
  Clear.
- Instrument pages show the existing cards pinned in fixed places, all
  open: nothing to drag, resize or collapse. They are stand-ins until each
  instrument gets its own page.
- Inter and JetBrains Mono are bundled for the new interface (SIL Open
  Font License, see `assets/fonts/README.md`). Classic keeps its fonts.
- The window cannot be made smaller than 1200 x 740.
- Classic builds its Standard layout for the real window size when it is
  first shown, also after a start in the new interface.
- Demo mode for looking at the UI without instruments: `HCP_DEMO` with
  `HCP_UI`, `HCP_TAB`, `HCP_WINDOW` and `HCP_CAPTURE` (see README). It runs
  without the instrument workers, so none of its controls reaches a device.

## 2026-10-18

### FNIRSI FNB58 USB power meter

- New "FNB58 Meter" page and overview card. The meter is found by USB ID
  (`2E3C:5558`) at startup and by "Scan"; "Connect" opens its HID interface
  through the `hidapi` crate.
- Live voltage, current, power, D+, D-, and temperature as 100 ms averages
  of the 100 samples/s stream; trend plot of voltage, current, or power over
  30 s to 10 min (0 s is the latest reading).
- Energy, capacity, duration, and peak current/power integrated from every
  10 ms sample, with a Reset button; they restart on connect.
- "Recording" card: Record asks for a CSV file (in the last export folder)
  and writes every raw 10 ms sample to it, not the 100 ms averages; columns
  `t_s,voltage_V,current_A,power_W,dp_V,dn_V,temp_C`, with `t_s` the sample
  time since the recording started. The card shows file name, elapsed time
  and rows. The worker thread writes the file through a buffer; Stop, a
  disconnect, or a stream error ends the recording and logs its rows and
  path.
- Protocol: one `0x82` start request, a `0x83` keepalive every second, every
  write at least 100 ms after the previous one, reports CRC-8 checked. The
  `0x81` probe is never sent; together with unpaced writes it froze the
  meter's firmware during bring-up.
- Overview presets place the FNB58 card next to the IPS3608 (two columns) or
  below the Rigol (three columns), with Quick Actions and Recent Activity
  beside it.

### Timebase and trigger level steppers

- The control bar's Time and Trig readouts are now steppers:
  `Time - 50 ms/div +` steps the timebase through 1-2-5 (1 ns/div to
  1000 s/div), `Trig CH1 - 150 mV +` steps the trigger level in tenths of a
  division of the trigger channel, snapped to that grid and kept within
  5 divisions of the screen centre.
- Horizontal scroll over the plot (or Shift+wheel) steps the timebase;
  vertical scroll still steps V/div.
- The plot shows the trigger level as a dotted line with a "T" marker in
  the trigger channel's color while that channel is visible.
- V/div, timebase and trigger level share one debounce: each is sent 250 ms
  after its last step and shown until the readback replaces it.
- The Focus and Rate combos in the waveform toolbar no longer widen the
  card when the toolbar wraps.

## 2026-10-17

### V/div from the waveform plot

- The waveform toolbar has a `- 50 mV/div +` stepper for the Focus channel.
  Scrolling over the plot steps it too (scroll up for a smaller V/div).
  Steps follow the 1-2-5 sequence within 500 uV/div to 10 V/div times the
  probe ratio, and are sent to the scope 250 ms after the last step, since
  every scope write reconnects and reads the whole state back.
- New "Screen" view (on by default): the plot shows the scope screen,
  8 divisions of the Focus channel's V/div around its offset and the
  timebase divisions across, with grid lines on the divisions. Turn it off
  to fit the data as before; panning or middle-click work as before.
- Dragging to place an armed cursor no longer counts as panning the plot.

### Scope control bar and keyboard shortcuts

- The oscilloscope page has a slim control bar above the cards: connection
  dot, host and Connect/Disconnect; a Run/Stop toggle that shows the scope's
  run state (green RUN/AUTO, orange SINGLE, red STOP); Single, Auto(set) and
  Force; and sample rate, timebase per division and trigger source, level and
  slope.
- All presets now start Connection and Acquisition collapsed, since the bar
  covers their everyday use, and place the oscilloscope cards below the bar.
  Cards from older saved layouts are moved below the bar as well.
- Keyboard shortcuts on the oscilloscope page: Space Run/Stop, S Single,
  F Force trigger, R refresh waveform, 1-4 show or hide a channel, Esc
  disarms the cursor. They are ignored while a text field (or any other
  widget) has keyboard focus, with Cmd/Ctrl held, and on key repeat; scope
  commands only fire while connected. Button tooltips name the shortcuts.

### Layout presets and oscilloscope page

- Replaced "Reset Layout" with an "Apply preset" menu: Standard, Scope Focus,
  and Scope + Tools. Presets are built for the current window size; the
  oscilloscope page differs per preset, the other pages share one arrangement.
- New Standard default: waveform plot fills the left side, Acquisition,
  Timebase, Trigger, and Measurements are open in a right column, rarely used
  cards are stacked collapsed below. On short windows the least important
  cards collapse first; on tall, wide windows Channels opens below the plot.
- The startup layout follows the real window size (the OS can shrink the
  initial 1440x1080 viewport after the first frame).
- Cards now render at their stored size, so columns line up on the grid.
  Applying a preset or loading a profile now also restores card sizes.
- Smaller card title bars (collapsed cards are 40 px tall).
- Waveform plot fills its card and resizes with it; cursor values sit in the
  cursor buttons with dT, 1/dT, and dV next to them; waveform details moved to
  the status tooltip. Axes show units (us, mV, ...).
- Channel colors match the Rigol front panel everywhere (CH1 yellow, CH2 cyan,
  CH3 magenta, CH4 blue).
- Live Measurements is a compact table; the measured kind and channel, or the
  error, show on hover.
- Narrow-card fixes: Rigol identity split into Model/Serial/Firmware rows,
  connection status no longer widens its card, SCPI input fills the row,
  long Recent Activity lines are truncated.

### FNIRSI IPS3608 power supply

- Added an FNIRSI IPS3608 driver, runtime, and page over USB CDC, using
  FNIRSI's DPS-150 binary protocol (session open/close, `0xFF` state dump,
  float32 register writes).
- Added live V/I/P, CV/CC mode, protection state, output toggle, V/I setpoints,
  OVP/OCP/OPP, memory presets M1-M6, and device details (temperature, Ah/Wh,
  OTP/LVP, limits).
- Auto-detect the IPS3608 port by USB ID `2E3C:5740` when no port is set.
- Added an IPS3608 overview card, quick actions, and sidebar status.
- Renamed the Hanmatek tab to "HM310T PSU" to tell the two supplies apart.
- Added an ignored hardware round-trip test (`FNIRSI_PORT=... cargo test
  hardware_round_trip -- --ignored`).

## 2026-04-03

### Hanmatek OPP, memory presets, and buzzer control

- Added OPP (over-power protection) settings to the Hanmatek driver, runtime, and UI.
- Added support for memory presets M1–M6: save and recall device state from the UI.
- Added buzzer control with optional buzzer handling in the driver.
- Enhanced device detail interactions and expanded the Hanmatek model with new fields.

### Hanmatek driver and runtime refactor

- Refactored Hanmatek runtime to cache device extras, reducing redundant queries.
- Made buzzer read/write optional to handle devices that don't support it gracefully.
- Improved refresh logic for better performance and UI accuracy.

### Rigol pop-out control windows and waveform interaction

- Added pop-out windows for Channels, Timebase, Trigger, and Measurements controls.
- Added auto-fit functionality to the waveform view.
- Added user panning state tracking and middle-click to reset auto-fit.

### Rigol snapshot performance

- Skip disabled channel queries during snapshots to reduce unnecessary SCPI traffic.
- Reduced inter-query delay for faster snapshot reads.
- Clarified SCPI connection model handling in the driver.

### UI icon updates

- Refined Rigol and Overview page icons for better visual clarity.

### Advanced Rigol acquisition controls

- Added controls for trigger slope, bandwidth limit, memory depth, acquisition
  type, and averaging.
- Improved measurement formatting for more readable numeric displays.

### Rigol measurement and waveform improvements

- Added Variance as a measurement statistic.
- Improved waveform decoding to handle voltage offset correctly.
- Refined SCPI command validation and error reporting.

### Rigol snapshot and UI refinements

- Simplified bandwidth limit options to a practical subset.
- Added inter-query delay to prevent response scrambling during snapshot reads.
- Refined UI interactions across configuration sections.

### Hanmatek UI refactor

- Modularized Hanmatek UI into discrete sections for cleaner rendering.
- Optimized layout and improved control interactions.

## 2026-04-02

### Rigol waveform visualization

- Added in-app waveform rendering for the Rigol oscilloscope, including raw data
  capture, waveform decoding, downsampling, and inline/pop-out plots.
- Added live waveform refresh controls with configurable polling rate.
- Added interactive time and voltage cursors with readouts and click-to-place
  behavior.
- Added multi-channel visibility controls so users can compare enabled channels
  in one plot view.
- Added waveform plot centering and reset behavior for quicker inspection.

### Internal waveform/runtime improvements

- Refined the Rigol waveform runtime flow so fetching, caching, and plot updates
  work more predictably.
- Improved waveform rendering logic and supporting helpers in the Rigol model,
  runtime, and UI layers.

## 2026-04-01

### Initial application baseline

- Created the initial Rust/egui desktop application structure.
- Added the shared app shell, overview page, logs page, settings persistence,
  logging store, protocol helpers, and transport layers.
- Added support for the Rigol DHO924S over TCP/SCPI and the Hanmatek HM310T
  over serial/Modbus RTU.

### UI and screenshot preview improvements

- Added a richer visual theme and improved layout across overview, Rigol,
  Hanmatek, and logs pages.
- Added Rigol screenshot capture, PNG decoding, in-app preview, and save/export
  workflows.
- Improved page organization and presentation details for both devices.

### Rigol configuration and acquisition controls

- Expanded Rigol support with typed editing flows for timebase, channel, trigger,
  and measurement configuration.
- Added acquisition actions such as run, stop, single, force trigger, and autoset.
- Improved measurement formatting and compact numeric display for more readable
  controls and status displays.
