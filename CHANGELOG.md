# Changelog
## 2026-12-21

### Upstream 1.1.0 in this fork

- This fork takes benchControlPlatform 1.1.0: the version, the icon, the
  credit for contributors and the save dialog as upstream merged it,
  after its review.
- The app's icon is upstream's logo (`assets/icon.svg`). The oscilloscope
  icon (2026-12-12, below) and `assets/icon/` are gone.
  `scripts/app-icon.sh` makes the macOS app's `AppIcon.icns` from
  `assets/icon.svg` and takes no `--icns` any more.
- The shell asks for the save dialog's next poll after the pages drew,
  and `Instrument::save_answered` takes no `ctx`. A supply's Export CSV
  answered in the dialog takes its time from the supply's last frame and
  the time since (`SupplyInstrument::egui_time`). Two tests answer a
  supply's saves later, `a_supply_records_to_the_file_a_later_answer_gives`
  and `a_supply_exports_its_trend_to_the_file_a_later_answer_gives`, next
  to upstream's of the meter and the scope.

### Version 1.1.0

- The version is 1.1.0, was 1.0.0.
- The save dialog that no longer blocks a frame (2026-12-12, below) came
  from gargamel778 as merge request 16, the project's first contribution
  from outside. Thank you.
- The four screenshots are remade, since they show the version.

### The app's icon

- The app shows its own icon, the logo on a dark tile
  (`assets/icon.png`, drawn in `assets/icon.svg`): in the Dock on macOS,
  and as the window's icon where the system shows one. It showed eframe's
  "e", which eframe takes when an app gives it no icon.

### Credit for contributors

- `CONTRIBUTING.md` says how a contribution is credited: the changelog,
  the release notes and the README's Credits name the author as the
  commits do; the website names a contributor only on request, made in
  the merge request. Both merge request templates have a place for that
  request, and the README's Credits list the contributors.

## 2026-12-13

### More bench runs of the DPS-150

- Into the DL24P again, its USB unplugged: in CC at 12 V from 0.5 to 5 A,
  the supply's current was within 4 mA of the load's once each step
  settled, and in CR at 12 ohm and CP at 12 W the same, less the leads'
  drop. In CV at 10 V the load took the supply into CC at its 1.000 A
  limit.
- The most the USB-C input from a 100 W charger gave: 65 W for 17 s and
  67 W for 6 s; 70 W tripped LVP. The device page and the manual say so.

## 2026-12-12

### More bench runs of the DPS-150

- Into an ATORCH DL24P electronic load: CV at 3.3, 5 and 12 V from 1 to
  5 A, up to 60 W. The supply's current stays within 7 mA of the load's,
  and at 0.9728 times the INA226's at every step, so the INA226's
  untrimmed shunt is the one 2.7 % off. OCP tripped at 3 A and OPP at
  24 W; 48 W held for 5.5 minutes, with metering within 0.15 % of the
  supply's own readings; 76 W collapsed the USB-C input and tripped LVP.
  With its sense wires on, the load read 11.76 V at 12 V and 5 A: the
  0.24 V under the setpoint is the drop in the leads.
- With that load also on the computer's USB, the supply's current read
  12 % low: part of the return current went through the USB cables. The
  device page and the manual say so.

- The run against the INA226 into the 33 ohm load, repeated the same
  evening, gave the same numbers: the voltage within 9 mV of the INA226 up
  to 8 V and 15 to 16 mV over it from 12 V, where the leads drop that much.
- Into a 4.7 ohm load: CV up to 4 V and CC up to 1.000 A, the most that
  load takes within its 5 W. The leads drop about 40 mV per ampere, the
  supply's current reads 2.3 to 2.8 % under the INA226's at every step,
  and an OCP trip at 0.800 A was logged once.

### OVP up to the supply's own maximum, and a line for each trip

- `Limits` has an `ovp`: the most OVP a supply takes where it is not the
  voltage limit (`None` for every supply but the DPS-150). The DPS-150's
  OVP field now goes up to the maximum in its dump's tail (30 V), where it
  stopped at the most voltage it gives now (19.96 V on a 20 V input), so
  an OVP of 30 V can be set again from the page.
- A protection that trips writes one warning to the log, `<name> tripped;
  the output is off` (or on); a trip that stays writes no second line.
- Both at the bench with the DPS-150: OVP set to 25.00 V and 30.00 V from
  the page on a 20 V input, and an OPP trip at 4.94 W logged once; the
  same run held 12 V, 12.5 V and 12.8 V into the 33 ohm load, up to 4.94 W
  of its 5 W rating.

### The DPS-150 against its manual

- The device page takes FNIRSI's user manual as a source: the inputs (5 to
  30 V by its precautions, at most 5 A, step-down only), the readback
  accuracy the bench comparisons stay within, and the menu ranges the
  Settings already use. At the bench the supply kept brightness and volume
  levels 0 to 15 and turned a 16 into 0, which confirms the driver's clamp
  at 15.

### A macOS app

- `scripts/macos-app.sh` builds the release into
  `target/macos/benchControlPlatform.app`, with the app icon and an ad hoc
  signature, and with `--install` puts it in `/Applications`.

### An app icon

- The app has an icon, an oscilloscope screen with a green trace and three
  knobs on a graphite tile (`assets/icon/app-icon.svg`); the app embeds it
  at 512 pixels as the window's icon and, on macOS, the Dock's.
  `scripts/app-icon.sh` renders it again, with `--icns` also for a macOS
  `.app` bundle.

### The save dialog no longer blocks a frame

- On macOS 27.2, Record on a supply's page aborted the app as soon as its
  save dialog opened: the dialog ran its own event loop inside the frame,
  and winit 0.30.13 ends the app on the first event that loop hands it
  ("tried to handle event while another event is currently being
  handled"). The dialog now opens as a sheet without waiting
  (`rfd::AsyncFileDialog`); the shell polls it every frame
  (`SaveDialog`), and once the user answered, the instrument that asked
  (`Instrument::save_answered`) calls the same save again, whose
  `Shell::pick_save_file` now gives the file. Each save has its key
  (`SaveKey`: the device and what for); one dialog is open at a time, and
  another save meanwhile opens nothing and says so. This covers every save
  dialog: the scope's Save PNG, screenshot and waveform CSV, the FNB58's
  recording, and a supply's Export CSV and Record. A Record answered after
  the supply disconnected starts nothing and says so. At the bench, with a
  DPS-150, Record and Export CSV then saved their files, and the app ran on
  while their dialogs were open; the sheet's Save button also answers an
  accessibility press, so a tool can drive it.

### This fork on GitHub

- The README names the original project, clones this fork, shows the
  badge of this fork's checks and has a section "Before you connect a
  supply": no warranty, how far the DPS-150 support was tried, and what
  to set before the output goes on. `Cargo.toml` names this fork as the
  repository.
- `.github/workflows/checks.yml` runs the jobs of `.gitlab-ci.yml` on
  GitHub Actions, in the image `rust:1.94.1`: format, clippy, the tests,
  and `cargo deny` for licenses, then advisories, bans and sources.

### Settings a supply declares

- A supply driver can declare settings beyond its setpoints and its OVP,
  OCP and OPP (`SupplyInfo::settings`, a `SettingSpec` each): a number
  with its unit, decimals, step and bounds, a level from 0 to a maximum,
  or an on and off toggle. Each read reports their values
  (`SupplyData::settings`, a `SettingValue` each), each with a maximum the
  supply may report, which lowers the setting's own and never raises it.
  `Write::Setting` writes one; the supply worker gives its notice and reads
  back fast after it, as after a setpoint. A driver without settings
  refuses it with an error that says so, as the Sim PSU, the IPS3608 and
  the profile engine do. The DPS-150 is the one supply of the list that
  declares settings (below).
- The supply page shows a Settings section between Protection and
  Connection for a supply that declares settings, a row per setting. A
  number or a level is stepped or typed with a small stepper, amber with
  an apply and a discard button until applied or Enter, then amber until
  the supply reports it or 3 s pass with one warning, inside its bounds,
  as a protection value is; Enter and Esc act on the setting stepped or
  opened last. A toggle is a switch that sends the opposite of what the
  supply reports. A setting the supply does not report reads "not
  available". The section's controls are off while the supply is not
  connected or in readings only, and no write of a setting switches the
  output. The page tests run it on a made-up supply with a setting of each
  kind (`TEST_SETTINGS` in `src/ui/console/testing.rs`).
- The contract check (`every_supply_entry_passes_the_contract_checks`)
  also checks each setting's key, bounds and step, and that the demo's data
  and wide data have a value per setting. `FieldSpec` has a `min`: 0 for
  the setpoints and the protection values, a setting's own for a setting.

### Supplies: the FNIRSI DPS-150

- A new supply, the FNIRSI DPS-150 (`fnirsi-dps150`), `experimental`, so
  it starts in readings only: the driver `FnirsiDps150` in
  `src/devices/fnirsi_dps150/`, on the frame codec of the IPS3608
  (`src/protocol/fnirsi.rs`, unchanged), and its page
  `docs/devices/fnirsi-dps150.md`. It was written from the community
  reference fnirsi-dps-150 and from FNIRSI's Windows app, analysed
  statically, and nobody has tried it on the instrument; a read-only probe
  at the bench gave its identity, a state dump and what it pushes. It is
  not one of the tabs the app starts with: `BCP_DEVICES` or the settings
  name it.
- Connect opens the session and reads the model, and refuses any model
  but a DPS-150, closing the session again: the USB id `2E3C:5740` is the
  generic one the IPS3608 shares. It then reads the hardware and firmware
  versions and the address, each "unknown" without a reply. The IPS3608's
  Connect now refuses, the same way, a model whose name does not start
  with `IPS` (`is_ips3608`): its tab, one the app starts with, would else
  drive a DPS-150 outside readings only and up to the IPS3608's 36 V,
  8.2 A and 295.2 W. The Device section shows the versions, the input
  voltage and the temperature, three rows so that the column holds them
  under the Settings section at 1200 x 740; the header names the model and
  the limits.
- A poll sends nothing: it takes the readings the supply pushes about
  every 0.6 to 0.8 s, and the output state, the protection code and CC or CV
  that it pushes when they change, over the last state dump. It reads the
  dump after a write, or when no reading came for 1.5 s; Refresh, a store
  and a recall read it too. A write's echo is taken when it comes and not
  needed. A poll with nothing pushed since the poll before repeats it; the
  driver says so (`SupplyDriver::repeats`, false by default), and the
  supply worker reports no such poll, so the trend and a recording get
  each pushed reading once.
- Each write is clamped to the rating, 30 V, 5.1 A and 150 W, lowered to
  the most voltage and current the supply says it gives now and to the
  maxima of its protections in the dump's tail. The driver refuses to send
  any frame but a read, a write or the session: never the firmware upgrade
  type `0xC0` or the baud rate type `0xB0`, which a test checks.
- Its Settings section sets OTP (degrees C in steps of 1) and LVP (V in
  steps of 0.01), each up to its maximum in the dump's tail, the display's
  brightness and the beeper's volume (levels 0 to 15, a range nobody
  confirmed; the Windows app only reads the volume) and the metering (on
  or off), each read back from the dump; none of them switches the output.
  Protection shows OVP, OCP and OPP only. The driver's setters are tested
  against a fake, and at a DPS-150 each setting went one step and back,
  read back from the dump; no echo came for those writes.
- A state dump and the identity a DPS-150 gave at the bench are
  fixtures: the model `DPS-150`, hardware V1.0, firmware V1.2 and a dump
  of 139 bytes whose tail reads 30, 5.1, 150, 99 and 30
  (`decodes_the_dump_captured_from_dps150`,
  `accepts_the_model_captured_from_dps150`,
  `the_settings_of_the_dump_captured_from_dps150`). The demo shows those
  versions.
- Two hardware tests, ignored by default: `dps150_hardware_reads` only
  reads, `dps150_hardware_settings_round_trip` refuses while the output
  is on, nudges brightness, volume, metering, OTP and LVP one step each,
  prints each write's echo, and restores them. `AGENTS.md`, the testing
  guide and the manual count six hardware tests now.
- At the bench, the app drove a DPS-150 into a 33 ohm load: CV, CC, and a
  trip of each of OVP, OCP, OPP, OTP and LVP, each shown by its chip, so
  the protection codes 1 to 5 hold as mapped. The device page records the
  readings, and two gaps, both closed since (see the section above): the
  OVP field stopped at the voltage limit (19.96 V on a 20 V input) below
  the supply's own OVP maximum of 30 V, and a trip got no line in the log.
- Against an INA226 in series with that load, the voltage the DPS-150
  reports held to within 10 mV at seven CV and CC points from 1 to 8 V;
  its current to a few percent, the limit of that reference. The device
  page has the table.
- An 8-minute run recorded to CSV tried the rest at the bench: the step
  list, the voltage and current sweeps, a preset stored and recalled, and
  metering; over 14 steady stretches the reported voltage stayed within
  11 mV of the INA226. The device page has the numbers.
- The README's table of supported instruments lists the DPS-150 as
  `experimental`, and the guard `every_verified_device_has_its_readme_row`
  takes this fork's DPS-150 row as well (`LISTED_EXPERIMENTAL`), checked
  like the others.

### Sequences on every supply page

- Every supply page has a sequence drawer under the trend, opened by
  `Sequence` in the trend's header: a list of up to 50 steps (voltage,
  current, dwell of 0.1 s to 86400 s) with 1 to 9999 cycles, the first and
  the last step to run and a manual mode that steps on Next, or a sweep of
  the voltage at a fixed current or of the current at a fixed voltage.
  Start, Pause, Resume, Stop and Next; the drawer shows the step, the
  cycle and what is left of the dwell, the trend's header whether a
  sequence runs. Every value is kept to the limits the supply reports.
- The supply worker runs it (`src/kinds/supply/sequence.rs`): it waits for
  the next step or the next poll, whichever comes first, so the polls go
  on; each step writes the current and the voltage in the order of a
  recall and is read back. A sequence never switches the output; it ends
  on Stop, Disconnect, a lost connection, a reported trip, the output
  switched off and the output reported off. While it holds the voltage and
  current, Set, Limit, the memory tiles and their store buttons are off,
  and the worker refuses a write of the voltage or the current setpoint
  and a recall; a store goes out. Start is off in readings only.
- Start, Pause or Resume, and Next hold a click for 0.5 s, so that a
  double click counts once (`run_click`); Stop takes every click. "All
  outputs off" also ends a sequence on a supply whose output is off
  already, or that it skips in readings only (`Instrument::stop_sequence`),
  with Stop, which writes nothing.
- `SupplyCommand::Run`, `SupplyEvent::Run` and `SupplyAction::Run` carry
  it; the demo state `supply-sequence` shows the drawer with a list
  running. The guard test `only_the_switch_and_all_outputs_off_send_an_output_write`
  takes every sequence action and event.

### A supply's readings in CSV files

- Every supply page has Export CSV and Record in the trend's header. Export
  CSV saves the readings the trend holds, the last 15 minutes, to a file
  named in the save dialog; Record writes a row per reading from the click
  on, each flushed as it is written, until Stop recording or the end of
  the connection. A file has the header
  `time,t_s,voltage_V,current_A,power_W,output,regulation,protection`: the
  local time in RFC 3339 with milliseconds, the seconds since the first
  row, the readings with the decimals of the readouts, `on` or `off`, `CV`,
  `CC` or `unknown`, and `OK`, the trips or `unknown`; a field with a comma
  or a quote is quoted. The log names the file and the rows, or the error;
  a recording ends at its first failed write.
- Both work in readings only and send nothing to the supply; Export CSV
  also works while the supply is not connected. Demo mode opens no save
  dialog, so both are off there, with the hover text `Demo mode saves no
  file`. Record and Stop recording hold a click for 0.5 s, as the meter's
  do.
- The history of a supply (`SupplySample`) keeps the output, the
  regulation mode and the trips of each reading besides voltage, current
  and power. The UI thread writes both files (`src/ui/console/supply/csv.rs`),
  which `AGENTS.md` and the architecture page now say.

## 2026-12-04

### Version 1.0.0

- The version is 1.0.0, was 0.12.0.

### The README's table of instruments

- The README's table of supported instruments lists every `verified`
  device and has the Rigol DM858's row; it listed only the four the app
  starts with. The guard `every_verified_device_has_its_readme_row`
  replaces `every_starter_device_has_its_readme_row`: a device set to
  `verified` without its row fails the tests, and so does a row of a
  device that is not `verified`. `CONTRIBUTING.md` and the guides say that
  the merge request that sets a device to `verified` adds the row.

### The pipeline's advisories job

- The job `advisories` has to pass now. `deny.toml` accepts seven
  advisories, each with its reason, all in crates that come with eframe
  0.31: two in `quick-xml` 0.30.0, which runs only when `atspi-common` is
  built for Linux, and the unmaintained `paste`, `ttf-parser`,
  `zbus_names`, `zvariant` and `zvariant_derive`. An advisory that is not
  accepted there fails the pipeline.

### Dependencies

- The lock file takes `url` 2.5.9 and `form_urlencoded` 1.2.3, for the
  advisory RUSTSEC-2026-0592 in `url` 2.5.8, a stack overflow in
  `Url::origin()`. `url` comes with eframe's `webbrowser`; the app opens
  no link.

### The oscilloscope's firmware

- The README and the DHO924S's page name firmware 00.01.05, the firmware
  of the scope's reply to `*IDN?` on 2026-11-15, 2026-11-16 and
  2026-11-19; they named 00.01.02, from a code comment of 2026-04-03. The
  page says that the rule of one query per connection was found with
  00.01.02 and that nobody recorded whether 00.01.05 still needs it.

### The first four instruments and the comparison rule

- `CONTRIBUTING.md` says that the four instruments the project started
  with were `verified` before the rule that a page compares each value
  with a reference, and what their pages record of such a comparison so
  far.

### What a 1.x version keeps

- `CONTRIBUTING.md` says what every 1.x version keeps: profiles of format
  1, settings files written by 1.x, the `BCP_` variables and the ids of
  the repository's devices.

### The website

- The README and the package (`homepage` in `Cargo.toml`) name the
  website, https://benchcontrolplatform.com, and the package description
  leads with adding your own instruments. `AGENTS.md`, `CONTRIBUTING.md`
  and the README count the maintainer's five instruments, the DM858 among
  them, as examples.

### Merge requests for instruments

- The guides ask for every instrument back as a merge request, also when
  it is not finished, and no longer wait for 1.0: `README.md`,
  `CONTRIBUTING.md`, `docs/profiles.md`,
  `docs/contributing/adding-a-device.md` and the `Instrument-request` issue
  template. They no longer link the roadmap on the website.

### The multimeter: the Rigol DM858 is verified

- The Rigol DM858 is `verified`: each value its page shows was compared
  with a reference on every range on 2026-11-18, and each write the page
  offers was read at the multimeter. At the bench on 2026-12-04, on the
  same DM858 (firmware 00.01.00.00.22, system version 1.5.5 as it shows
  it), nothing on its leads, the app on macOS 26.7.3: the 30 fixed ranges
  of the page's lists that had not been picked in the check below were
  each picked, and the display's range and the range chip agreed, without
  a notice, so all 37 fixed ranges the page offers have been read at the
  multimeter. In remote, its keys locked, `*IDN?` with Query showed its
  reply, and `VOLTage:DC:NPLC 0.4` and `20` with Send made the display's
  rate go to Fast and back, without a beep, the keys staying locked. The
  app quit while connected: the display showed "unlocked", the keys were
  free, and a new start of the app connected again.
- The DM858's page has no lock any more: it sets function, range and rate
  and sends the console's lines from the first click, and the block
  Control has no Unlock. A multimeter with the status `experimental` still
  starts locked, behind Unlock, and the unlock is still kept until
  `WRITES_REVISION` changes. What the app sends to the multimeter, and
  when, has not changed.
- The demo state `multimeter-locked`, the page locked as an experimental
  multimeter starts, replaces `multimeter-unlocked`; `multimeter-list`
  and `multimeter-console` no longer unlock, and the demo's page itself
  is free.
- Still open: whether hold and relative stay on after a write, and what
  `DATA:LAST?` answers in hold and with relative on.

### The multimeter: the Rigol DM858's control at the bench

- At the bench on 2026-12-04 the app, version 0.12.0 started normally,
  set one DM858 from its page, nothing on its leads. Locked, the chips
  opened no list, and two clicks on Unlock unlocked. Each of the eight
  functions, `AUTO` in each of the six functions with a range, the fixed
  ranges 10 V, 750 V, 100 uA, 1 mA, 100 Ohm, 50 MOhm and 1 nF, and FAST,
  MEDIUM and SLOW in DC voltage, DC current and resistance were each
  taken and showed on the display, the functions without a beep, the
  functions and ranges without a notice; these were the first
  `<node>:RANGe <value>` lines to reach the multimeter. The display calls
  the rates Fast, Medium and Slow.
- Remote brought the remote icon and the key lock back after Local, and
  the page kept its statistics and its trend. After Local, `*IDN?` and
  `VOLTage:DC:NPLC 0.4` and `20` from the console did what they say, and
  the proof's `*IDN?` gave no beep and left the keys free. The
  multimeter's error queue was empty after the check; before it, it held
  eight `-108,"Parameter not allowed"` of unknown origin. A range picked
  while hold was on at the multimeter, and a function while relative was
  on, showed nothing unusual on the display and the page.
- Left open by this check and closed later the same day, in the section
  above: the other fixed ranges of the lists and the console in remote.
  Still open: whether hold and relative stay on after such a write, and
  what `DATA:LAST?` answers in hold and with relative on.

## 2026-11-19

### Version 0.12.0

- The version is 0.12.0, was 0.11.0.

### The multimeter: control of the Rigol DM858

- The chips of the multimeter's function, range and rate are lists while
  control is unlocked: the eight functions; `AUTO` and the function's
  ranges; SLOW, MEDIUM and FAST, 20, 5 and 0.4 power line cycles, in DC
  voltage, DC current and resistance. A pick sends `FUNCtion "<name>"`,
  `<node>:RANGe:AUTO ON`, `<node>:RANGe <value>` or `<node>:NPLC <cycles>`
  at once, between two polls, and the app reads the setup back right
  after it; the chip shows what the multimeter reports and is never
  amber. A setting the multimeter did not take is a line after the chips,
  `The multimeter did not take ...`, and a warning on the Logs page. A
  test pins the 60 lines the page can send.
- Every write and every line of the console waits behind a lock of the
  multimeter's own while the DM858 is `experimental`: the page starts
  locked and only reads, and Unlock in the block Control, which replaces
  Read only, unlocks it with two clicks. The settings keep the unlock in
  `[devices.rigol-dm858]` as `unlocked = "revision 1"` until
  `WRITES_REVISION` changes. A test shows that no write and no console
  line leaves while it is locked.
- Remote, right of Connect and Disconnect, closes the connection and opens
  it again, which locks the multimeter's keys after Local: no command
  does that, since the firmware does not know `SYSTem:REMote`. It works
  while locked, keeps the statistics and the trend, and a second click
  within 0.5 s does nothing.
- Console, at the right of the trend's head, opens a SCPI console under
  the trend: Query, Send and Enter, the lines sent on Up and Down, and a
  log of each line with its reply, its late replies and its error. It
  refuses a line break, a question mark with Send and `SYSTem:REMote`.
  After each line the app asks `*IDN?` and reads until the multimeter's
  identity comes, dropping late replies, so that no reply of the console
  is taken for a reading; without the identity the connection ends.
- Three demo states: `multimeter-unlocked`, `multimeter-list` with the
  function chip's list open and `multimeter-console` with the console's
  drawer and four entries. The demo's page itself is locked.
- At the bench on 2026-11-19 a script that polled as the app does sent the
  multimeter `FUNCtion "VOLTage:DC"`, `VOLTage:DC:RANGe:AUTO ON`,
  `VOLTage:DC:NPLC 0.4` and `20`, besides `CONFigure` writes that the app
  does not send; each was taken, showed on the display and left no error.
  Never sent at the bench: every `<node>:RANGe <value>`, `FUNCtion` with
  the seven other names, `RANGe:AUTO ON` and `NPLC` on the other
  functions, and 5 PLC. The app itself had not written to the multimeter
  then; what the app's own writes, Remote and console did at the bench
  is under 2026-12-04.
- The DM858 stays `experimental`. Its device page and the manual describe
  the control, the console and what the bench has not confirmed.
- The shared controls gain `chip_menu`, a chip that opens a list; the
  scope's console and the multimeter's share the two keyboard helpers of
  `widgets.rs`; `ScpiClient` reads a line without a send (`read_line`)
  and drops what arrives within 100 ms (`drain`).

### Oscilloscope: Rigol DHO924S

- +Duty, -Duty, Overshoot and Preshoot show in percent: the scope answers
  them as a ratio, and the app showed the ratio as a percentage, so a duty
  of 50 % read "0.50 %". The driver now multiplies the four by 100; a
  reply the scope marks as no value still shows as `--`. Compared against
  the scope's Result panel for +Duty, Overshoot and Preshoot.
- A scope that goes away no longer stays "Connected": a status read stops
  and fails at the first query whose connection does not open, and at its
  first query when that gets no reply within the timeout; it also fails
  when no query got a reply. Three failed reads in a row end the session
  with the error; only the next Connect opens it again. A read that
  reaches the scope sets the count back to zero. During Live no status
  read runs, so a scope that goes away then shows as failed waveform
  fetches, and the session ends only once Live is off and three reads
  have failed.
- While connected, the status is read after one second without a
  command, as before: each waveform fetch puts the next status read off,
  so during Live the measurements, run state, trigger and timebase stand
  still. A command sent during a slow read is taken when the read ends,
  before the next one. Reading the status also between live waveform
  fetches, one second after the end of the read before, was taken back
  the same day: in the first session with it the scope crashed; the cause
  was not established.
- After Disconnect and after a failed Connect, nothing reaches the scope:
  the worker forgets its address and answers each command with "Rigol is
  not connected", stepped values not sent yet are dropped, and the SCPI
  console's Query, Send and Enter are disabled, with a hover text that
  says why. The console still opens to read its log.
- The SCPI console sends one command at a time: a pasted text with a line
  break stays in the field, and the log says why.
- A reply line longer than 64 KiB, or one that does not arrive whole
  within the timeout, is an error; so is a screenshot block longer than
  8 MiB or a waveform block longer than 64000 bytes, before any of it is
  read. Before, a peer on the LAN could make the app wait or allocate
  without a bound. The multimeter shares the line limit and the deadline.
- An instrument whose `*IDN?` model does not start with `DHO9` ends the
  connect with an error that names it, and gets no other command.
- With channels on but none shown, the empty plot names the chips that
  show them, instead of asking to switch a channel on.
- After a failed waveform fetch, the traces of the last good one are drawn
  dimmed until the next good one, and the age of the last waveform reads
  in seconds from 1 s on, no longer in milliseconds up to 99999.
- A test of the identity reply uses the made-up serial number of the other
  tests.

### Supplies: Hanmatek HM310T, FNIRSI IPS3608 and every profile

- "All outputs off" is disabled while every supply with its output on is
  in readings only; its hover text names them and says to switch them off
  at the supply itself. While no connected supply has its output on, the
  hover says so and names each supply whose connection ended while its
  output was last reported on. The tab of a connected supply in readings
  only carries the chip `R/O`.
- One failed poll no longer ends a supply's connection: it is logged as
  `Poll failed: <error>` and the page dims the readings of the last good
  poll; the third failed poll in a row ends the connection with its error.
  The IPS3608's driver drops what is left of a failed read, in the port and
  in its parser, before the next request, so a reply that arrives after
  its deadline is no longer taken for the next read and every later
  reading stays in step.
- The output switch of a supply that is not connected reads
  `last reported state` under the state it showed last.
- A memory recall writes the current first when the preset's current is
  below the present current setpoint, so the new voltage never comes out
  under the old, higher limit; else the voltage first. A profile reads the
  current setpoint for that. If the second write fails, the log says which
  of the two the supply got.
- A profile refuses `words = 2` on a value of `[set]`: two single-register
  writes would leave the supply between them with a mix of the old and the
  new value. `[measured]` keeps two words.
- The HM310T's profile expects model 3010 in its Model row, the model the
  supply at the bench showed on 2026-11-18: connect refuses another.
- A connection number from `settings.toml` outside the range of its field
  loads as the nearer end of it, for the supplies (slave 0, the Modbus
  broadcast address, loads as 1) and the scope's timeout; the scope's port
  0 loads as its default.

### Pages and tab bar

- A tab never loses the instrument's name: where a trip's bits do not fit
  beside it, as five bits at 1200 px, the tab shows one chip `TRIP`
  without the regulation mode, and the page shows the bits. The test of
  five tabs at 1200 px now covers a trip, also in readings only.
- A tab whose connection failed shows the cause of the error first, such
  as `No such file or directory (os error 2)`, cut at its end; the whole
  text stays on hover and in the log.
- At the bench on 2026-11-19 the USB plugs of both supplies were pulled
  while the app was connected. The same event read differently: the
  IPS3608's tab showed `Broken pipe`, the HM310T's `No such device or
  address`, and the HM310T's header showed `serial I/O on` and the port,
  cut before the cause. A failed serial read or write now reads `serial
  I/O failed: <cause>` on every supply, without the port's name, and
  where the system says the port's device is gone, as for these two
  texts, the cause reads `the port is gone (<system text>)`, such as
  `serial I/O failed: the port is gone (Broken pipe)`. The headers of the
  supply and meter pages and the multimeter's line under Connect show the
  cause of an error first, as the tab does, cut at its end, with the whole
  text on hover; before, they showed the whole text and cut it at its end.
- A supply in readings only says why under its connection buttons, in two
  lines: `Readings only: nobody has confirmed yet that the` / `app sets
  this supply right. All outputs off skips it.` Unlocked, the lines read
  `Control unlocked. Check each value you set at` / `the supply: nobody
  has confirmed them yet.` Unlock says on hover what it allows and to
  check each value at the supply.
- An armed memory tile keeps its voltage and current, in amber with a
  thicker amber outline, and says `Click again within 3 s to recall ...`
  on hover; before, "Click again to recall" took the place of the values.
- The multimeter says in its band, after the chips, that a reading shown
  as sent is not counted, and for a frequency that its unit, Hz or kHz, is
  read on the multimeter's display. While such a reading is shown and
  nothing was counted, Samples reads `not counted` and the trend `A
  reading shown as sent is not counted`.
- The multimeter's note under "Read only" says that Local at the
  multimeter or Disconnect frees its keys, and that the page follows the
  function and range set there; before, it said to set them before
  Connect. At the bench on 2026-11-19, Local freed the keys while the app
  stayed connected and read on.
- One form for one thing: the FNB58's tab writes the recording's time as
  its header does (`REC 00:03:12`, `REC 123:45:59`); the IPS3608's Device
  section writes its limits as its header does (`36 V / 8 A`); while no
  meter was found the meter's tab offers Connect, as its header, in place
  of Scan; the IPS3608's line `Disconnect hands control back to the front
  panel.` shows only while it is connected; the supply's empty trend reads
  "No readings yet", as the meter's and the multimeter's; a narrow scope
  channel tile labels the offset "Ofs", no longer "Off".

### Guides, docs and the pipeline

- The recipe (`docs/contributing/adding-a-device.md`) says with what the
  agent reads at the bench before the code exists: a throwaway script of
  its own under `target/`, never committed, that only reads and sends each
  query only after you agreed to it. The reads come before the design;
  the writes are checked once the code exists, by you in a normal start.
  Way 1 and way 2 start with the bench and the device page's skeleton.
- The recipe also says what happens to a Modbus supply that format 1
  cannot describe, where a keep-alive goes in a supply driver, who decides
  the design of a new kind without a maintainer's answer, that the first
  version of a new kind writes nothing and how a kind that writes locks
  its writes, and who names the kind of a second oscilloscope, meter or
  multimeter. Its search of the places that name each kind is narrower.
- Sentences that were no longer true were fixed: the recipe's demo start
  (`BCP_DEMO=1`), the DM858 page it cites and who sets the status
  `verified`; the code style's `_as_<source>_documents` form, which a
  DM858 test has; `CONTRIBUTING.md` on captured bytes, which the
  oscilloscope's driver has none of yet.
- `docs/platforms.md` and the README say that the pipeline runs the four
  checks on Linux at every push, and `docs/platforms.md` says which run
  gave the 401 tests of 0.6.0 and which the 394.
- The `Bug` template asks to mask serial numbers, hosts and port names in
  the log lines.
- The pipeline has a fifth job, `advisories`, which runs
  `cargo deny check advisories bans sources` and is allowed to fail: it
  shows an advisory in a dependency without blocking a merge request.
- The lock file takes `anyhow` 1.0.104, `webbrowser` 1.2.7, and
  `quick-xml` 0.41.0 with `wayland-scanner` 0.31.11, which clears the
  advisories on `anyhow` and `webbrowser` and those on that copy of
  `quick-xml`. Seven advisories stay, all on crates that come with eframe
  0.31: `quick-xml` 0.30.0 (two) and the unmaintained `paste`,
  `ttf-parser`, `zbus_names`, `zvariant` and `zvariant_derive`.
- This changelog files the changes of 2026-11-18 under that date, no
  longer under version 0.11.0 of 2026-11-17.

## 2026-11-18

### The multimeter's units per range

- The multimeter's reading is in its base unit on every range. The DM858
  sends the number in the unit its display uses on the current range, not
  in V, A, Ohm or F: 45 mV on the 100 mV range came as `4.51280214E+01 VDC`
  and the page showed 45 V. Each poll now asks `CONFigure?`, `DATA:LAST?`
  and `CONFigure?` again. It drops the reading when the two setups differ,
  or when the function of the reading's token and the function of the
  setup are both known and differ; it scales the reading by the unit of
  the range when both are known and the same, measured at one DM858 for
  every range of DC and AC voltage, DC and AC current, resistance and
  capacitance; when either is unknown, it shows the reading as sent. A
  poll that drops its reading shows nothing new and is no failed poll. A
  range the bench did not measure is shown as sent.
- Capacitance is shown in nF, uF or mF and enters the statistics and the
  trend. A frequency is shown as sent, without a unit, and enters neither:
  the multimeter sends it in the unit of its display, Hz or kHz, and no
  reply says which.
  Its hover text says to read the unit there. `multimeter-raw` shows a
  frequency.
- The range chip follows auto range within one poll, and the largest
  resistance range reads `50 MOhm`, as the panel names it; `CONFigure?`
  answers it as `1.00000000E+08`. A reply that comes so late that the
  replies are out of step now ends the connection at the next poll, or
  the one after for a late reply to a range switch or a rate, not within
  ten polls.
- The DM858 stays `experimental`. The app was connected to it, its
  hardware test, `dm858_hardware_reads`, passed there, and the page was
  compared with its display in ten settings, which matched; a cable
  pulled while connected behaved as intended; a closed app while
  connected is not tried yet.

### The HM310T without OPP

- The HM310T no longer offers OPP: its OPP row reads "not available", the
  power readout's bar goes up to 300 W, and the app neither reads nor
  writes registers `0x0022` and `0x0023`, which pyHM310T names as OPP. At
  the bench, OPP set from the app to 2.00 W did not trip the supply at a
  load of 2.55 W; the supply's own menu has no OPP setting to compare.
  Whether the registers act at another scale is not known. OVP and OCP set
  from the app showed the same values in the supply's menu.

### Values against a reference

- The recipe (`docs/contributing/adding-a-device.md`) says how a value is
  confirmed: against the instrument's display or menu or a source whose
  value is known, on every range or setting that can change its scale or
  unit, with the steps you and your agent take at the bench. A `verified`
  device's page holds that comparison; `CONTRIBUTING.md`,
  `docs/profiles.md`, the `Device` template and the agent guides ask for
  it. The DM858's units per range and the HM310T's OPP are its two cases.

## 2026-11-17

### Version 0.11.0

- The version is 0.11.0, was 0.10.0.

### The first multimeter: Rigol DM858

- A new kind of instrument, the bench multimeter, with the Rigol DM858
  (`rigol-dm858`) as its first device and a page of its own: the reading
  in large digits with chips of its function, range and rate as the
  multimeter reports them; minimum, maximum, average and the number of
  samples, kept by the app and restarted by a Reset of two clicks; and a
  trend of the last 1, 5 or 15 minutes. `docs/manual/multimeter.md`
  describes the page, `docs/devices/rigol-dm858.md` the device.
- The app reaches the multimeter over LAN only, SCPI over TCP on port 5025
  by default: one connection from Connect to Disconnect and a poll twice a
  second; three failed polls in a row end the connection, and a reply that
  shows the multimeter's replies out of step ends it at once. Host, port
  and reply deadline are kept in the table `[devices.rigol-dm858]` of
  `settings.toml`.
- The app only reads. It sends the multimeter twelve queries and nothing
  else, all from one list that a test pins. While the app is connected,
  the multimeter locks its keys and shows its remote icon; Disconnect
  frees them, so the function and the range are set at the multimeter
  before Connect or after Disconnect.
- The page names eight functions: DC and AC voltage, DC and AC current,
  2-wire resistance, continuity, capacitance and frequency. A reading in
  any other function is shown as the multimeter sent it, number and token,
  and so is a capacitance, whose scale is not confirmed; neither enters
  the statistics or the trend. The multimeter's value for no reading shows
  `--` for up to ten polls after Connect or a change of function, then
  OVERLOAD, or OPEN in continuity.
- The DM858 is `experimental`: written from Rigol's programming guide and
  from replies a script captured from one DM858; nobody has tried the app
  on the instrument yet. Its hardware test, `dm858_hardware_reads`, only
  reads and is ignored by default; the manual gives its command.
- The multimeter is not among the devices the app starts with and has no
  row in the README's table: it gets a tab when `BCP_DEVICES` or
  `active_devices` in the settings names `rigol-dm858`, for example
  `BCP_DEMO=1 BCP_DEVICES=rigol-dm858 cargo run`.
- In demo mode it is connected and shows five minutes of a DC voltage near
  10 V; `BCP_DEMO=mixed` shows its failed connect. Its `BCP_STATE` tokens:
  `multimeter-off`, `multimeter-overload`, `multimeter-ac`,
  `multimeter-ohm`, `multimeter-raw`, `multimeter-waiting`,
  `multimeter-wide` and `multimeter-armed`.
- The recipe's way for an instrument of its own
  (`docs/contributing/adding-a-device.md`) was walked for the first time.
  It gained the DM858 as the example of an instrument on the network that
  is polled over SCPI; which of its steps the first commit that passes the
  checks holds together; a device page for replies captured without the
  app; a driver that checks the model at connect and sends only the texts
  of one pinned list, and whose device page says what a late SCPI reply
  does to a session; a polling worker that takes its interval as a
  parameter, and a fake whose answers keep state; the widest demo state
  and the mixed demo in the page design; and the steps for a device
  outside the starter devices (its state tokens, its test bench) and for
  one with a hardware test.
- `README.md`, `AGENTS.md`, `CONTRIBUTING.md`, `docs/architecture.md`, the
  manual and the other guides name the multimeter beside the oscilloscope,
  the supplies and the meter.
- Over LAN, a command and the line feed the app adds to it leave in one
  write, for the oscilloscope as for the multimeter: the DM858 beeped at
  every query whose line feed arrived in a packet of its own.

## 2026-11-16

### Version 0.10.0

- The version is 0.10.0, was 0.9.0.

### Guides for adding your own instrument

- A recipe, `docs/contributing/adding-a-device.md`, takes each of the three
  ways from the device's page to the checks, and settles what the sources
  leave open.
- `docs/contributing/code-style.md` holds what neither `cargo fmt` nor
  clippy checks.
- `docs/contributing/testing.md` says how to test without an instrument.
- `docs/contributing/reuse-catalog.md` lists what to reuse, and what the
  tree lacks.
- `docs/contributing/ui-rules.md` says how a page looks and behaves.
- The folder guides `src/devices/AGENTS.md` and `src/ui/console/AGENTS.md`
  hold the device and page code's local rules.
- `AGENTS.md` is the agents' short start, with the files each way touches.
- New tests check the docs' links and paths, each real device page's eight
  sections, the drivers' order and folder names, the reuse catalog, the
  length of `AGENTS.md`, the folder guides and the architecture, and that
  `AGENTS.md` links every guide. They refuse an internal plan number, a
  CLAUDE.md, and a normal start or a hardware test in `AGENTS.md`, the
  folder guides and `docs/contributing/`.
- `CONTRIBUTING.md` asks a test from captured bytes of a `verified` driver
  only; an `experimental` one written without the instrument tests its
  protocol document's bytes. It and the merge request templates write the
  checks with `--locked`. The `Device` template also has a supply try
  unlocking control and, where it has them, presets, the buzzer and a trip;
  other kinds list their own operations. The `AGENTS.md` section on adding
  a supply is now "You want to add a device". `docs/profiles.md` says the
  debug log's start loads and saves your settings, and `docs/platforms.md`
  gives both results a version and a date.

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
