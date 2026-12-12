# Adding a device

The steps for adding your own instrument, from the choice of the way to
the checks before a merge request. Each step names its file, what to copy,
what to reuse and the check that proves it. Every command here is one an
agent may run: the app starts in demo mode only (`BCP_DEMO=1`), and no
hardware test runs.

Rules that live elsewhere, each linked where a step needs it:

- which files each way adds or changes:
  [AGENTS.md](../../AGENTS.md#you-want-to-add-a-device);
- the hard rules (threads, layers, demo mode, outputs, tests):
  [AGENTS.md](../../AGENTS.md#hard-rules);
- the profile format, what the engine reads and writes, the debug log:
  [docs/profiles.md](../profiles.md);
- a device's status, its `revision`, the captured bytes, the credits and
  the `CHANGELOG.md` line: [CONTRIBUTING.md](../../CONTRIBUTING.md#devices);
- the fakes, the test bench, the demo states, the captures and the tests a
  new device runs through for free: [testing.md](testing.md);
- what to reuse before you write: [the reuse catalog](reuse-catalog.md);
- a device's files, names, errors, log lines and comments:
  [the code style](code-style.md);
- how a page looks and behaves: [the UI rules](ui-rules.md).

## Choose the way

1. A power supply that speaks Modbus RTU over a serial port and keeps what
   the supply page shows in plain holding registers is a profile:
   [way 1](#way-1-a-profile). It needs no code. The profile engine reads
   with `0x03` and writes with `0x06` only
   ([what a profile can say](../profiles.md#what-a-profile-can-say-and-what-it-cannot)):
   a supply whose sources say it refuses `0x06` needs what format 1 does
   not have, and one whose sources do not say is a profile whose page
   names it (P3). A required key whose value the sources do not settle,
   such as the output's register or the baud rate, is asked of you, or the
   work stops there. A supply that needs what
   [format 1 does not have](../profiles.md#what-format-1-does-not-have) is
   a driver over `ModbusClient`
   ([Protocol clients](reuse-catalog.md#protocol-clients)), way 2, and the
   gap goes into an issue for the format.
2. A power supply with a protocol of its own (text commands, binary
   frames), or with timing a profile cannot say (a session to open at
   connect, a wait, a sequence of steps, a keep-alive: D3), is a driver:
   [way 2](#way-2-a-driver). It runs behind the supply contract, on the one
   supply worker and the one supply page.
3. Every other instrument is an instrument of its own:
   [way 3](#way-3-an-instrument-of-its-own). That is a new kind, such as
   an electronic load, and also a second oscilloscope, USB power meter or
   bench multimeter: the scope's, the meter's and the multimeter's page
   each serve one device. It brings its own worker and page, and it starts
   with a maintainer.

What the supply contract or the profile format cannot carry faithfully is
left out and named on the device's page, under "Not supported or not
confirmed":

- presets that cannot be read back: no `[presets]` in a profile,
  `slots: 0` in a driver's `INFO`;
- no bit for a trip: no `[protection]` in a profile, `has_trips: false` in
  a driver; a bit whose meaning the sources disagree on is left out as
  [What the sources leave open](#what-the-sources-leave-open) says;
- a protection level the supply has no register or command for: no `ovp`,
  `ocp` or `opp` in `[set]`, or the field in `missing`;
- CV and CC, energy and charge, a buzzer the supply does not report or
  switch: left out the same way (`has_regulation`, `has_totals`,
  `has_buzzer`; a profile has no CV and CC and no totals at all).

A supply that the contract cannot carry at all is a new kind: way 3.

## What the sources leave open

A profile or a driver is written from its sources: the maker's manual and
protocol document, other projects that talk to the supply, bytes captured
from it ([how each is credited](../../CONTRIBUTING.md#devices)). Where the
sources leave a point open, these rules decide it, for a profile and a
driver alike; "the page" is the device's page. A scale or a unit may come
from a document or another project; the page names each as taken from
that source and not compared with the instrument, until
[the bench](#values-against-a-reference) compares it:

- **What the sources do not settle is left out** and named on the page
  under "Not supported or not confirmed": a register or command whose
  values the sources do not state; a value they disagree on, also where
  one source disagrees with itself; a register or command that one
  source's list of the device has and another source's list lacks.
  Otherwise a register or command stays where the sources give it and
  what its values mean, also where they do not confirm that a write to it
  works; the page names that write as not confirmed, and a `verified`
  device offers it only once it was read at the instrument. A status bit
  whose meaning they disagree on is such a value: a driver leaves it out of
  `trips` and has `has_trips: false` only when no confirmed trip bit is
  left. A profile's `bits` count by position and cannot skip one
  ([the format](../profiles.md#the-format-version-1)): the list ends
  before a disputed bit that no confirmed bit follows, which then shows
  as `UNKNOWN` when set; a disputed bit before a confirmed one gets the
  label `UNKNOWN`; and the profile has no `[protection]` only when no
  confirmed trip bit is left.
- **The limits are the rating** the sources state for the model:
  `[limits]` in a profile, `limits` in a driver's `INFO`. A span that only
  a reply's format or an example shows, such as the largest number a
  reply's digits can hold, is no limit. The page's "Limits" holds the
  rating; what the supply takes above it is named under "Not supported or
  not confirmed".
- **A number is sent in the form** the sources' examples of that command
  show, with their count of digits before and after the point, no shorter
  and no longer; only where they give no example of it, in the form of
  their replies. The step of the form's last digit is the resolution, as
  `12.34` has the step 0.01: a profile's scale has a zero for each digit
  after the point (two digits are scale 100), and a driver's `fields` take
  that step as their resolution, to which the page rounds a value before
  it sends it.
- **Presets.** The tiles take the supply's groups from its group 1 on, as
  many as it has, at most six: the tile M`n` shows the group the supply
  itself numbers `n`. That number is `count` in a profile, whose `base` is
  where the supply's group 1 starts, slot 0 of
  [the format](../profiles.md#the-format-version-1), and `slots` in a
  driver, whose slot 0 of `Write::Store` and `Write::Recall` is its
  group 1. The groups left out, such as a group 0 or a seventh, are named
  on the page.
- **Power.** A supply without a power reading, or whose power reading the
  sources do not settle, gives the measured voltage times the measured
  current of the same read: a profile leaves out `[measured] power` and
  the engine multiplies
  ([What the engine reads, and when](../profiles.md#what-the-engine-reads-and-when)),
  a driver multiplies in `supply_data`. The power's readout then has the
  larger of the voltage's and the current's decimals, as a profile's has
  ([the format](../profiles.md#the-format-version-1)): in a driver, the
  third of `readout_decimals` is the larger of the first two. The page
  says under "Protocol" that the power is calculated.
- **The reply deadline.** Where the sources give none, it is 1000 ms: in a
  profile `[serial] timeout_ms = 1000` (the format takes 100 to 5000), in
  a driver the connection value `timeout_ms` with the IPS3608's default
  1000 and range 200 to 5000. Where they give one, it is the default, and
  a driver's range stays 200 to 5000; a deadline outside the range is
  brought to its nearer end (100 ms in a profile and 200 ms in a driver
  below it, 5000 ms above it), and the page names that.

What only a driver meets has its rule at its step of
[way 2](#way-2-a-driver): what `connect` sends and the wait after a set
command without a reply, both in D3.

## Values against a reference

A value is confirmed only against a reference: the instrument's own
display or menu, or a source whose value is known, such as a supply's
setpoint read on its display, a marked resistor or capacitor, a
generator's setting or a second meter. Bytes captured with nothing known
connected confirm the form of a reply, not its unit or its scale, and an
example in a maker's document is no reference. Two devices show why:

- The [DM858](../devices/rigol-dm858.md)'s replies were first captured
  with nothing on its leads, so the tests built from them proved the
  parsing, not the meaning. It sends each number in the unit its display
  uses on the range, Rigol's programming guide gave examples that looked
  like base units, and 45 mV showed as 45 V. It took a second bench
  session with a known source on every range to find and fix; no reply
  gives the unit of a frequency, so the page shows it as sent.
- The [HM310T](../devices/hanmatek-hm310t.md)'s profile offered OPP, a
  write to two registers that another project names as OPP. The supply's
  menu has no OPP, so nothing at the supply showed what the write did, and
  the app read it back at the same assumed scale. A trip test showed that
  it did not act, and OPP was removed.

With the instrument at hand, the bench comes first:

- before the design, the device page, the profile or the driver, every
  value the page will show is read with a known source, at least once on
  every range or setting that can change its scale or unit, and the log
  holds the display's value and unit next to the reply; the design then
  uses the queries and reads that were tried, and the page names under
  "Not supported or not confirmed" each one it uses that was not;
- once the code exists, every value the app writes is checked at the
  instrument itself, on its display or in its own menu, not read back
  through the app, which uses the same assumed scale. You start the app
  for that in a normal start, as
  [docs/profiles.md](../profiles.md#from-experimental-to-verified)
  describes for a profile, and the same for a driver or an instrument of
  its own; the agent never starts it outside demo mode.

Before the code exists, the agent reads with a throwaway script of its
own under `target/`, outside the tracked tree and never committed. You and
your agent take the readings this way:

1. The script only reads, and sends each query or read only after you
   agreed to that one.
2. One setting per step: the agent names the source, the jacks, the
   function and the range; you set it and say go; the agent takes one
   short reading with the script and says what came.
3. One connection per step where an open connection locks the
   instrument's panel, as the DM858's does.
4. A log of every step: the setting, the source, what the display showed,
   what the script sent and what it got.
5. Your safety first: the agent names the jack each lead goes into when
   the function changes, and asks for a load's power rating before a step
   that puts power into it (a 100 Ohm resistor at 2.5 W overheated in one
   of these sessions).
6. Nothing switches an output but you.

What the bench cannot confirm:

- a value whose unit or scale the instrument does not reveal is shown as
  sent, without a unit, and named on the device page, as the DM858's
  frequency;
- a write whose effect cannot be seen at the instrument is not offered by
  a `verified` device, as the HM310T's OPP is not.

Without the instrument,
[What the sources leave open](#what-the-sources-leave-open) decides. Where
the comparison goes:
[From experimental to verified](#from-experimental-to-verified).

## Before code: the device page

1. **Pick the id.** The maker and the model in lower case, in kebab case,
   such as `acme-ps2405`. It never changes once used
   ([Names](code-style.md#names)). A profile's file and a driver's folder
   are named by it.
2. **Write `docs/devices/<id>.md` from the skeleton below**, before the
   profile or the driver, and fill it as you learn. Examples: the
   [HM310T's page](../devices/hanmatek-hm310t.md) for a profile, the
   [IPS3608's page](../devices/fnirsi-ips3608.md) for a driver, the
   [DM858's page](../devices/rigol-dm858.md) for an instrument of its own.
   Until the device is in the list (P5, D2, K4), `cargo test --locked`
   fails with `no device of the list has the id <id>`. A value that no code
   holds yet has "not written yet" in its "In the code" cell; the commit
   that writes the code names the item there.
3. **The head table** under the README link holds the device as the
   profile or the `ENTRY` has it: Maker is `maker`, Model is `name`, Kind
   is the kind's text of `Kind::label` in `src/devices/mod.rs`
   (`power supply`, `oscilloscope`, `USB power meter`, `bench multimeter`;
   a new kind adds its own), Status is the status in backticks, Transport
   is `transport`.
   Check: `every_device_has_its_doc_page_with_a_head_that_agrees`.
4. **The eight sections**, in the order of the skeleton, each with what
   its line says. Other sections may stand between them. Check:
   `every_device_page_has_the_outline` (`OUTLINE` in `src/guards.rs`).
5. **A device written without the instrument** is `experimental`. Its
   "What was tested" says "Not tried on the instrument." and names the
   tests that check it against its protocol document; its "Sources and
   licenses" credits every source with its license as read, or "not
   stated". A source that another source only cites, and that nobody
   read, is named in the entry of the source that cites it as "not read",
   with no license claim. The rules:
   [CONTRIBUTING.md](../../CONTRIBUTING.md#devices);
   what an agent cannot confirm:
   [AGENTS.md](../../AGENTS.md#what-an-agent-cannot-do). What the person
   with the instrument tries at the bench is the list "Tried on the
   hardware" of the
   [`Device` template](../../.gitlab/merge_request_templates/Device.md#tried-on-the-hardware),
   not a list of your own.
6. **A device whose replies were captured from the instrument**, by a
   script or a tool, but whose app nobody has run against it, is
   `experimental` too. Its "What was tested" has the table, with the
   hardware tests, and under it "The app has not been tried on the
   instrument.", what was captured and when, and the tests built from the
   captured replies, as the [DM858's page](../devices/rigol-dm858.md) did
   until the app was first connected to it.

The skeleton, with `<...>` to replace and each section's line to replace
by its content. For a device written without the instrument, the Status
line names the sources it was written from and says that nobody has
confirmed it on the instrument, not who wrote the device; the page claims
nothing about who has or runs the instrument.

```markdown
# <Maker> <Model>

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| <Maker> | <Model> | power supply | `experimental` | <transport> |

<What it is, over which link and protocol, which code runs it (the driver
type and its file, or the profile and the profile engine), and where the
manual describes its page.>

## Status

`experimental`: <the sources it was written from, and that nobody has
confirmed it on the instrument; a supply starts in readings only until
unlocked>.

## What was tested

<A table of the hardware revision, the firmware, the operating system and
the hardware tests; or "Not tried on the instrument." and the tests that
check it against the bytes of its protocol document; or, for replies
captured without the app, the table and "The app has not been tried on
the instrument." with the tests built from them. A `verified` device adds
the comparison with a reference, a row for each value and each range or
setting, a row for each write:>

| Value | Range or setting | Source | Display | Sent |
|---|---|---|---|---|
| <DC voltage> | <100 mV> | <a bench supply at 45 mV> | <the value and unit shown> | <`4.51280214E+01 VDC`> |

| Write | Value | Read at the instrument |
|---|---|---|
| <OVP> | <12.00 V> | <in the supply's menu: the value shown> |

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| <Link, line, baud rate, timeout, connect, polling, writes> | <value> | <the constant or key that holds it> |

## Protocol

<The commands, frames or registers the code uses, their encoding, and
what each reply means.>

## Quirks and timing

<What the instrument does that a reader would not expect: waits, writes
without a reply, replies without a line ending, frames sent unasked.>

## Limits

| Limit | Value | In the code |
|---|---|---|
| <Voltage, current, power, presets> | <value> | <the constant or key> |

<What the app does with a value above a limit.>

## Not supported or not confirmed

<Each thing the code leaves out and why, each point the sources disagree
on or do not confirm, and each scale or unit not compared with the
instrument.>

## Sources and licenses

- <Source> (<link>): <what was taken from it>. License: <as the source
  states it, or not stated> (read <date>).
```

## Way 1: a profile

A profile is one TOML file that the build checks and the profile engine
runs. Every key, the reads and the writes are in
[docs/profiles.md](../profiles.md).

- **P1. Copy the HM310T's profile.** With the supply at hand,
  [the bench](#values-against-a-reference) comes first, and the page
  starts from the skeleton of [Before code](#before-code-the-device-page),
  not from the `verified` HM310T's page. Copy
  `profiles/hanmatek-hm310t.toml` to `profiles/<id>.toml` and set `id` to
  `<id>`, the file name without `.toml`. Rewrite every comment of the copy for your supply: the first
  lines name the supply, its link and the source of its register map with
  that source's license, as the HM310T's name theirs. Check: P5.
- **P2. Set the status.** `status = "experimental"`: the copy says
  `verified`, which lets the app write from the first click; an
  `experimental` supply starts in readings only
  ([CONTRIBUTING.md](../../CONTRIBUTING.md#devices)). Check: P5.
- **P3. Write every value from the register table**, table by table, with
  the keys, ranges and checks of
  [the format](../profiles.md#the-format-version-1): `name`, `maker`,
  `transport` (the Transport cell of the page's head table) and `note`;
  `[serial]`, the defaults of the connection; `[limits]`, the constants of
  the supply; `[output]`; `[measured]`; `[set]`; `[protection]`;
  `[presets]`; `[buzzer]`; `[[info]]`, with `expect` only where the
  sources state the value every unit reports
  ([Connect](../profiles.md#connect)); and `[demo]`, values the supply can
  show ([Demo values](../profiles.md#demo-values)). Leave out each
  optional key the supply lacks, as [Choose the way](#choose-the-way)
  lists, and name it on the page.
  [What the sources leave open](#what-the-sources-leave-open) decides the
  reply deadline, the limits, the scales, the presets, the power and each
  key the sources do not settle. The engine writes with `0x06` only
  ([How it writes](../profiles.md#how-it-writes)): where the sources do
  not say that the supply takes it, name that on the page; where they say
  it does not, the supply needs what
  [format 1 does not have](../profiles.md#what-format-1-does-not-have).
  Check: P5.
- **P4. Fill the page** `docs/devices/<id>.md`: the head table from the
  file, the transport parameters and the registers as on the
  [HM310T's page](../devices/hanmatek-hm310t.md), the limits of
  `[limits]`, placed as
  [What the sources leave open](#what-the-sources-leave-open) says, each
  key left out under "Not supported or not confirmed",
  and the source of the register map under "Sources and licenses". Check:
  P5.
- **P5. Build and test.** `cargo build --locked` checks the file and lists
  every problem at once, one line each with the file and the key path;
  fix them until it builds. Then the profile is in the list, and
  `cargo test --locked every_profile_runs_through_the_worker` runs it
  through the supply worker against a fake that holds its demo registers;
  `cargo test --locked every_device` checks its page's head and outline
  and its tab in demo mode. What else it runs through:
  [What a new device gets for free](testing.md#what-a-new-device-gets-for-free).
- **P6. Capture its page and look.** The four captures of
  [Demo states and captures](testing.md#demo-states-and-captures), with
  your id for `<id>`. Check the pixel size with
  `file target/captures/<id>.png` before you judge one, then look at each
  PNG: the readings, units and decimals, the rows the profile has, "not
  available" where it lacks one. An `experimental` supply shows in
  readings only, with Unlock right of Connect, as it starts. To look
  without a capture:

  ```bash
  BCP_DEMO=1 BCP_DEVICES=<id> cargo run
  ```

- **P7. The four checks** of [The four checks](testing.md#the-four-checks):
  each has to pass.

The files a profile touches are exactly `profiles/<id>.toml` and
`docs/devices/<id>.md`; `git status --short` shows these two. What a
profile does not do:

- no line in `src/devices/mod.rs`: `build.rs` finds every file in
  `profiles/`, and `devices()` takes an entry for each;
- no row in the README: its table has the `verified` devices
  (`every_verified_device_has_its_readme_row`), and a new device is
  `experimental`;
- no `CHANGELOG.md` line: the maintainer adds it when merging
  ([CONTRIBUTING.md](../../CONTRIBUTING.md#devices));
- no test of its own: `every_profile_runs_through_the_worker` runs every
  profile;
- no change to the format or the engine: what format 1 lacks goes into an
  issue ([docs/profiles.md](../profiles.md#what-format-1-does-not-have)).

## Way 2: a driver

A supply driver is a folder in `src/devices/` that starts as a copy of the
simulated supply `src/devices/sim_psu/`. Its folder, the files in it and
their names: [A device's files](code-style.md#a-devices-files) and
[Names](code-style.md#names). Below, `<folder>` is the id with `_` for
`-` and `<Type>` the maker and the model in CamelCase: the id `acme-ps2405`
has the folder `acme_ps2405` and the driver type `AcmePs2405`.

- **D1. Copy the simulated supply.** With the supply at hand,
  [the bench](#values-against-a-reference) comes first, and the page
  starts from the skeleton of [Before code](#before-code-the-device-page),
  not from a `verified` device's page. Copy `src/devices/sim_psu/` to
  `src/devices/<folder>/`. In the copy, replace `sim_psu` by `<folder>` in
  every path and in the name of the test in `mod.rs`, which becomes
  `<folder>_runs_end_to_end_through_the_worker`, and rewrite the `//!` of
  each file and the doc comment of `ENTRY` for your supply
  ([Comments and doc comments](code-style.md#comments-and-doc-comments)).
  Check: `rg -n sim_psu src/devices/<folder>/` finds nothing.
- **D2. Put it in the list.** In `src/devices/<folder>/mod.rs` the `ENTRY`
  takes your device, its id as a literal on a line of its own:

  ```rust
  pub const ENTRY: DeviceEntry = DeviceEntry {
      id: "<id>",
      name: "<Model>",
      maker: "<Maker>",
      kind: Kind::Supply(SupplyEntry {
          info: &INFO,
          source: Source::Driver {
              connect,
              demo: demo::demo,
              revision: 1,
          },
      }),
      transport: "<the Transport cell of its page's head table>",
      status: Status::Experimental,
      legacy: None,
  };
  ```

  `revision` starts at 1 and rises with each change to the driver's writes
  ([CONTRIBUTING.md](../../CONTRIBUTING.md#devices)). Then two lines in
  `src/devices/mod.rs`: `pub mod <folder>;` beside the other `mod` lines,
  where `cargo fmt` moves it into the order of the module names, and
  `<folder>::ENTRY,` in `DRIVERS`, one line, in the order of the ids.
  From here on the folder is built and the device runs through every test
  of [What a new device gets for free](testing.md#what-a-new-device-gets-for-free).
  Check: `cargo fmt`, then `cargo test --locked devices::<folder>` (the
  copy's tests under the new name),
  `cargo test --locked the_drivers_are_listed_in_id_order_and_named_by_id`
  and `cargo test --locked every_device` (the page's head and outline, its
  tab in demo mode).
- **D3. The port and the protocol** (`driver.rs`, `model.rs`). Take the
  port that [Transports](reuse-catalog.md#transports) gives for your
  protocol, and the client that
  [Protocol clients](reuse-catalog.md#protocol-clients) gives where one
  fits. In `driver.rs` the driver type holds the port as a type
  parameter, as `FnirsiIps3608<P: Read + Write>` in
  `src/devices/fnirsi/driver.rs`
  (`<Type><T: Transport>` over a `Transport`): `new(port, timeout)`, one
  method per command that writes its bytes and parses its reply, and a
  `connect` that opens the real port: a raw one with `open_port`, as the
  first line of `FnirsiIps3608::connect` does, or a `SerialTransport`, as
  [Transports](reuse-catalog.md#transports) says for a protocol whose
  every command gets a reply. In that file:
  - `connect` opens the port and sends only what the protocol needs to
    open a session, never a write that changes the supply, such as a
    setpoint or the output. It sends an identity query only where the
    sources state where its reply ends and the text every unit gives, and
    refuses the connection when the reply differs, as `expect` does in a
    profile ([Connect](../profiles.md#connect)); otherwise the worker's
    first read is the first exchange. The IPS3608's `connect` also reads
    the model, which it checks against nothing: do not copy that; a model
    the page shows is read in a full read (`Depth::Full`);
  - each number a command sends has the form that
    [What the sources leave open](#what-the-sources-leave-open) gives;
  - a query reads until its reply's length or its deadline, as
    `read_register`; a set command without a reply is written and not
    read (`write`), and the worker's read after it shows what the supply
    kept;
  - input the driver does not want, such as a byte a reply may carry
    beyond its length, is dropped by a read up to a short deadline that
    throws away what comes; in a test, the fake port reports a timeout
    once its bytes run out, as a quiet port does. The bound stays
    `P: Read + Write`, with no trait of its own. The example is
    `TcpConnection::drain` in `src/transport/tcp.rs`, which reads and
    throws away what comes until a read of 100 ms times out;
  - a command and its line ending leave in one write, as
    `TcpConnection::send` sends them: an instrument may take a line ending
    that arrives in a packet of its own as an empty command and fault it
    (the DM858 beeps at each);
  - where nothing in a command, such as a line ending or a length, marks
    where it ends, a set command without a reply is followed by a wait: the
    time the sources give, else 50 ms, the value of `WRITE_GAP` in
    `src/devices/fnirsi/driver.rs`; the page names a wait the sources do
    not give under "Quirks and timing" as not confirmed;
  - a keep-alive is sent inside the driver's `read`, which the one supply
    worker calls at each poll, every 500 ms (`POLL_INTERVAL` in
    `src/kinds/supply/worker.rs`), and the page names that dependency
    under "Quirks and timing"; a rate that poll cannot meet is a question
    for an issue, not a thread in the driver;
  - the baud rate and each wait the protocol needs are named constants
    (`BAUD`, `WRITE_GAP`, `SESSION_SETTLE`), each frame sent is traced at
    debug, and the driver's error type turns into `SupplyError` with
    `From` ([Errors and log lines](code-style.md#errors-and-log-lines)).

  `model.rs` holds the values a reply gives and their decoding, no I/O.
  The contract code replaces the Sim PSU's in `driver.rs`, next to the
  protocol, and moves to a `supply.rs` only when the protocol code is
  large, as in the IPS3608's folder ([A device's files](code-style.md#a-devices-files)):
  - `connect(values)` reads the connection values (`values.port`,
    `values.number("timeout_ms")`) and calls the driver's `connect`, as
    `connect` in `src/devices/fnirsi/supply.rs`;
  - `impl<P: Read + Write + Send> SupplyDriver for <Type><P>`, as there:
    `read` answers both depths with one read unless a full read costs more
    requests (then `Depth::Fast` reads what the poll needs); `write` takes
    every `Write` and returns `Written::Value` with the value it wrote
    after clamping to the limit, `Written::Done` or `Written::Preset`; a
    recall sets voltage and current only and never the output
    ([AGENTS.md](../../AGENTS.md#hard-rules)), and so does
    `Write::Setting`, which never switches the output either; what the
    supply lacks is refused with a `SupplyError` that says so, as the Sim
    PSU's `"The Sim PSU has no buzzer"` and `"The Sim PSU has no settings"`;
  - `supply_data`, the one conversion of a reading into `SupplyData`, the
    power of a supply without a power reading included
    ([What the sources leave open](#what-the-sources-leave-open)).

  What each item of the contract is: [The supply kind](reuse-catalog.md#the-supply-kind).
  Check: `cargo build --locked`, and the tests of D5.
- **D4. `INFO` from what the supply has** (`driver.rs`, as `INFO` in
  `src/devices/fnirsi/supply.rs`; the fields are documented on
  `SupplyInfo` in `src/kinds/supply/model.rs`), with the limits, the
  resolutions, the presets, the power's decimals, the reply deadline and
  what is left out as
  [What the sources leave open](#what-the-sources-leave-open) decides:
  - `limits`, the most the driver writes, and `limits_reported` only for a
    supply that reports its own limits in a read;
  - `fields`, the resolution, step and decimals of the set voltage,
    current, OVP, OCP and OPP, and `readout_decimals` of the readings;
  - what it lacks, as [Choose the way](#choose-the-way) lists: `missing`,
    `slots`, `has_regulation`, `has_totals`, `has_buzzer`, `has_trips`;
  - `protection_rows` and `device_rows`, with as many values in
    `supply_data`, in the same order;
  - `settings`, what the supply lets you set beyond its setpoints and its
    OVP, OCP and OPP and the page's Settings section edits (a `SettingSpec`
    each: a number with its unit, decimals, step and bounds, a level or an
    on and off toggle), with a `SettingValue` each in every read of
    `supply_data`, the fast one too, and the maximum the supply reports
    for it where it reports one; `&[]` for none. A label is at most as wide
    as a Device row's, or the fit tests fail;
  - `connection`: `port` first (`ParamKind::Port`), then the numbers the
    page offers, each with its default and range, the reply deadline
    `timeout_ms` among them;
  - `usb_ids` only where the document gives the vendor and product id
    (then a port scan marks the port as detected), else `None`;
    `connection_hint` and `note` or `None`.

  Check: `cargo test --locked every_supply_entry_passes_the_contract_checks`
  and the copy's `the_data_fits_the_info` in `driver.rs`, rewritten for
  your supply: its `INFO` against a decoded reply, its demo data and its
  wide data.
- **D5. The tests.** Over a fake port, never the instrument. The fake
  that goes with your port, where it sits and what it must be:
  [Fakes](testing.md#fakes) and
  [A supply driver through the worker](testing.md#a-supply-driver-through-the-worker).
  Replies the tests share, such as a status reply, are built in the
  folder's `fake` module next to its fake port, as `device_frame` in
  `src/devices/fnirsi/mod.rs`.
  - In `driver.rs`: for each command, the bytes the driver writes and what
    it makes of the reply, with the bytes of its protocol document, or of
    the instrument (which a status needs:
    [CONTRIBUTING.md](../../CONTRIBUTING.md#devices)). A set command
    without a reply gets no queued reply. Each name ends with where its
    bytes come from, as [Names](code-style.md#names) says. The copy's
    `writes_are_clamped_and_reported`, and for a supply with presets
    `a_recall_sets_voltage_and_current_only`, become such tests over the
    fake port, and `model.rs`'s tests become tests of the decoding.
  - In `mod.rs`: the end-to-end test through the one supply worker, named
    exactly `<folder>_runs_end_to_end_through_the_worker`, with no bytes
    suffix, whatever bytes its fake serves: its name says what it runs,
    and the tests in `driver.rs` say where the bytes come from. Its
    `Connector` hands the worker a driver on the fake port, as in
    `the_ips3608_sends_the_pinned_frames_through_the_worker`
    (`src/devices/fnirsi/supply.rs`); then Connect, each write the supply
    takes once with its notice and the data read back, each write it
    lacks refused with its notice, and Disconnect
    ([A supply driver through the worker](testing.md#a-supply-driver-through-the-worker)).

  Check: `cargo test --locked devices::<folder>`, and the worker test runs
  as [Worker tests must not flake](testing.md#worker-tests-must-not-flake)
  asks before its commit.
- **D6. The demo** (`demo.rs`, data only, no I/O): `demo()` gives the
  `SupplyDemo` of `src/kinds/supply/demo.rs`, as the copy does. `data`
  holds values the supply can show, built through `supply_data`; `wide`
  every value at its limit; `port` a port name as the system shows it and
  `wide_port` as long as one gets; `trip` empty for a supply without
  trips; `mixed` `None` (disconnected) or the error text a failed connect
  gives; `history` from `history(curve)`. Nothing of the Sim PSU is left
  now. Check:
  `cargo test --locked every_supply_entry_passes_the_contract_checks`,
  `cargo test --locked the_whole_page_fits_in_every_state_at_every_size`,
  and `rg -n -i 'sim.psu|simsupply' src/devices/<folder>/` finds nothing.
- **D7. Fill the page** `docs/devices/<id>.md` from the code: each
  "In the code" cell names the constant or the item that holds the value
  (`BAUD`, `WRITE_GAP`, `INFO`), the limits are those of `INFO`, and
  "What was tested" names the tests of D5. Check:
  `cargo test --locked every_device` and
  `cargo test --locked every_path_a_doc_names_exists`.
- **D8. Capture its page and look**, as in P6: the four captures of
  [Demo states and captures](testing.md#demo-states-and-captures), each
  PNG's size checked with `file` first.
- **D9. The four checks**, as in P7.

The files a driver touches are its folder, its page and the two lines in
`src/devices/mod.rs`; `git status --short` shows the folder, the page and
`src/devices/mod.rs`, and `git diff src/devices/mod.rs` shows two added
lines. What a driver does not do:

- no `runtime.rs`: the one supply worker (`src/kinds/supply/worker.rs`)
  runs every supply through its contract;
- no change to the supply contract, the worker or the supply page: what
  they cannot carry is left out and named on the page;
- no file in `src/protocol/`: a protocol only this device speaks stays in
  its folder ([A device's files](code-style.md#a-devices-files));
- no other device's fake, no row in the README, no `CHANGELOG.md` line
  ([CONTRIBUTING.md](../../CONTRIBUTING.md#devices)).

## Way 3: an instrument of its own

A new kind of instrument, or a second oscilloscope, USB power meter or
bench multimeter, gets a `Kind` of its own, a worker and a page of its
own, with the instrument next to the page. It is planned with a
maintainer before any code. The model to follow is the FNB58: its device
folder `src/devices/fnb58/` and its page folder `src/ui/console/meter/`;
for an instrument on the network that is polled over SCPI, the DM858:
`src/devices/rigol_dm858/` and `src/ui/console/multimeter/`. Below,
`<kind>` is the kind's name in snake case and `<Kind>` in CamelCase.

The steps are in the order of their content, not of the commits. The
guards check a device folder as part of the list: `device_folders`
(`src/guards.rs`) fails on a folder whose `mod.rs` has no `id:` line,
`the_drivers_are_listed_in_id_order_and_named_by_id` on one without its
`DRIVERS` line, and once the entry is in the list, the doc page guards,
`every_device_has_an_instrument_with_its_tab_and_demo_data`, the matches
on `Kind` and `a_device_page_imports_only_its_own_device` want its page,
its instrument and its rows. So the first commit that passes the checks
holds K2, the folder's `mod.rs`, `model.rs` and `demo.rs` with the
worker's command and event types, and K4 to K10 together; the driver and
the worker can follow as commits of their own. What has no production
caller until a later commit, such as a method only the driver calls or
an event only the worker sends, takes the code style's `expect(dead_code)`
until then ([Comments and doc comments](code-style.md#comments-and-doc-comments)).

- **K1. An issue and the page design, before any code.** With the
  instrument at hand, [the bench](#values-against-a-reference) comes
  first, and the design takes its log. In the instrument's issue, or a
  new one from `.gitlab/issue_templates/Instrument-request.md`, add a
  section with the page's design, everything
  [A page for a new kind](ui-rules.md#a-page-for-a-new-kind) lists. Ask
  the maintainer there about that design and, besides it:
  - the kind's name, named by what the instrument is and not by the
    device (it stands in the shell: K5 to K7), its `label` (the Kind cell
    of the head table) and its `role` (the word in its tab); for a second
    oscilloscope, USB power meter or bench multimeter, a name that tells
    it from the kind there is, decided here, before K4 uses it;
  - the `BCP_STATE` token of each of its demo states, one with every value
    at its widest among them
    ([Text that fits](ui-rules.md#text-that-fits)), and what the mixed
    demo shows of it;
  - what it keeps in the settings, if anything;
  - what its worker sends on its own and how often (a poll, a keep-alive),
    what a failed poll, or a failed part of one, does to that schedule and
    to the connection, and what reading does to the instrument (a remote
    mode, a locked front panel), settled in the issue from its documents,
    or else asked there as a question for the person at the bench;
  - a transport or a client that the catalog lists as
    [missing](reuse-catalog.md#missing-welcome-as-a-contribution-of-its-own):
    that comes first, as a merge request of its own.

  The first version of a new kind writes nothing to its instrument. A
  kind that writes keeps every write behind an unlock of its own, modelled
  on the supply's readings only (`Control` in
  `src/ui/console/supply/instrument.rs`), and brings a test that no write
  leaves while it is locked, as
  `a_locked_supply_disables_every_control_that_writes` (`src/app/mod.rs`);
  the supplies' lock does not reach another kind. The multimeter is the
  kind that writes so far: `Control` in
  `src/ui/console/multimeter/instrument.rs`, kept in its settings for
  `WRITES_REVISION`, and
  `a_locked_multimeter_sends_no_write_and_no_console_line`
  (`src/ui/console/multimeter/mod.rs`). Check: the maintainer's
  answer in the issue. Without one, for your own bench or in a fork, you
  decide each point of K1, and the design goes into the issue or the
  merge request's description.
- **K2. The device page** `docs/devices/<id>.md`, from the skeleton, with
  the kind's `label` in the head table.
- **K3. The device folder** `src/devices/<folder>/`, the folder named as
  in way 2, after `src/devices/fnb58/` (after `src/devices/rigol_dm858/`
  for an instrument that speaks SCPI over TCP):
  - `mod.rs`: the module lines, the `ENTRY` with `kind: Kind::<Kind>`, the
    id line, `Status::Experimental` and `legacy: None`, and the fake of
    its tests in a `#[cfg(test)] pub(crate) mod fake`;
  - `model.rs`: the values and snapshots and their decoding, no I/O;
  - `driver.rs`: the protocol over its port or client, chosen in
    [Transports](reuse-catalog.md#transports) and
    [Protocol clients](reuse-catalog.md#protocol-clients), with its tests
    named as in D5. Its `connect` opens the connection and sends what
    the protocol needs to open a session, never a write. An identity
    query goes out only where the sources or captured bytes give the
    form of its reply, and a reply that names another model ends the
    connect as an error, as D3 says for a supply (`RigolDm858::identify`
    and `Error::OtherModel` in `src/devices/rigol_dm858/driver.rs`). A
    driver keeps every text it sends on its own in one list that a test
    pins, and sends through one method that refuses any other (`QUERIES`
    and `query` there). A driver that writes formats every typed write in
    one function whose every line a test pins, beside that list (`line`
    and `every_typed_write_is_one_of_the_pinned_lines` there). Over `ScpiClient`, `query_text` drops
    what arrives within its short wait after a deadline, and a reply that
    comes later still is read as the next query's
    ([Protocol clients](reuse-catalog.md#protocol-clients)), so every reply
    after it is one behind, unless the driver reads lines with `read_line`
    until the one it waits for and drops the rest with `drain`, as
    `prove_in_step` there does after a line of the console. A driver that
    polls checks each refused reply for the form of another query's reply
    and ends the session on it with an error that asks to connect again,
    as `in_step` and `Error::OutOfStep` there do; its device page says
    under "Quirks and timing" what a late reply does to a session;
  - `runtime.rs`: its worker on `WorkerHandle` (`src/core/worker.rs`): a
    command enum with a `Shutdown` command (`impl Shutdown`), an event
    enum with `ConnectionStateChanged(ConnectionState)` and a typed error
    event for a failure the user has to see
    ([Errors and log lines](code-style.md#errors-and-log-lines)), the
    alias `pub type <Kind>Handle = WorkerHandle<..>` with its
    `spawn(wake)`, as `Fnb58RuntimeHandle` in
    `src/devices/fnb58/runtime.rs`
    ([Workers and the shell](reuse-catalog.md#workers-and-the-shell)). A
    worker that polls takes its interval as a parameter of its loop, which
    `spawn` gives the real one, so that its tests run many polls in little
    time (`worker_loop` in `src/devices/rigol_dm858/runtime.rs`). Its
    tests against a fake wait for events, never for a time
    ([Worker tests must not flake](testing.md#worker-tests-must-not-flake));
  - the fake: one that fits its port ([Fakes](testing.md#fakes)); for an
    instrument that is polled, one whose answers keep state, so that it
    serves a sequence of readings, as `FakeMultimeter` in
    `src/devices/rigol_dm858/fake.rs`;
  - `demo.rs`: its demo data, for each demo state, data only.
- **K4. The kind and the list** (`src/devices/mod.rs`): the variant
  `Kind::<Kind>`; its texts in `Kind::label` and `Kind::role`; a method
  `is_<kind>` as `is_meter`, which the demo states and the guards call
  (the guards are tests: until the arm of `is_for` (K7) calls it, it takes
  `expect(dead_code)`); the variant in the arm of `Kind::supply` that
  gives `None`; and the two lines of D2, `pub mod <folder>;` and
  `<folder>::ENTRY,`. Check:
  `cargo build --locked --all-targets` names each `match` on `Kind` that
  lacks the variant, `instrument_for` (K6) and the test bench's (K8)
  among them, so it builds once those are done; a plain `cargo build`
  does not build the bench, which is in test builds only.
- **K5. The page folder and its instrument** `src/ui/console/<kind>/`,
  after `src/ui/console/meter/`:
  - `mod.rs`: `show`, which draws the regions, and `summary`, what the
    tab shows ([Workers and the shell](reuse-catalog.md#workers-and-the-shell));
  - `layout.rs`: the regions and breakpoints, pure, with their tests
    ([Fixed pages](ui-rules.md#fixed-pages));
  - a file per region, from the [page pieces](reuse-catalog.md#page-pieces).
    A page for an instrument on the network copies the scope's connection
    fields (`connection_fields` in `src/ui/console/scope/mod.rs`, copied
    in `src/ui/console/multimeter/side.rs`), which take the scope's
    instrument and are not shared ([Controls](ui-rules.md#controls)); a
    note of more than one line is drawn as fixed lines with
    `controls::fitted` ([Text that fits](ui-rules.md#text-that-fits));
  - `instrument.rs`: `<Kind>Instrument`, which implements `Instrument`
    (`src/app/instrument.rs`) as `MeterInstrument` in
    `src/ui/console/meter/instrument.rs` does: `new(entry, wake)` spawns
    the worker with a `Wake` and holds `WorkerHandle::idle()` without one
    (demo mode); the handle is a private field that `set_handle` replaces
    in test builds; `drain` records the worker's events through
    `Shell::record` with the device's id as the source; `apply_demo` takes
    both `DemoVariant`s, and what `DemoVariant::Mixed` shows of the kind,
    such as the multimeter's failed connect (`apply_demo` in
    `src/ui/console/multimeter/instrument.rs`), is part of its page design
    (K1); `apply_state` takes its own states;
    `load_settings` and `store_settings` keep its values in its table
    `[devices.<id>]` (`AppSettings::devices` in `src/core/settings.rs`)
    as the scope's instrument does, or nothing, as the meter's;
    `has_worker` in test builds, as `MeterInstrument::has_worker`;
  - the line `pub mod <kind>;` in `src/ui/console/mod.rs`.

  The folder's name stands in the shell (`src/ui/console/mod.rs`), so
  `<kind>` holds no id, name, maker or folder of a device, in any case
  (`the_shell_names_no_device`). Above its test modules, the page folder
  takes an item of the list (`DeviceEntry`) and its device's `model`, its
  instrument also its device's `runtime` (and may take its `demo`), and
  nothing of another device
  ([src/ui/console/AGENTS.md](../../src/ui/console/AGENTS.md)):
  `a_device_page_imports_only_its_own_device` (`src/guards.rs`) also fails
  a page folder without a path into the list or into its device's
  `model`, and an instrument without one into its `runtime`. Check: its
  own fit test over `SIZES` and `SCALES`, after the meter's
  `the_whole_meter_page_fits_in_every_state_at_every_size`
  ([Every page fits](ui-rules.md#every-page-fits)).
- **K6. One arm in `instrument_for`** (`src/app/mod.rs`):
  `Kind::<Kind> => Box::new(<Kind>Instrument::new(entry, wake)),`. No other
  line of the shell names the kind's device; `Kind::<Kind>` and
  `<Kind>Instrument` stand in the shell, so they hold no id, name, maker
  or folder of a device either (`the_shell_names_no_device`).
- **K7. Its demo states** (`src/app/capture.rs`): a `DemoState` variant
  for each, its token in `DemoState::ALL` (the array's length raised), and
  an arm of `is_for` with `kind.is_<kind>()`; and the tokens in the
  `BCP_STATE` row of the manual's table
  ([Demo mode](../manual/README.md#demo-mode)). The variants and tokens
  stand in the shell: no id, name, maker or folder of a device in them
  (`the_shell_names_no_device`). A token parses only while a device that
  takes it is active, so a kind outside `STARTER` adds its device to the
  `BCP_DEVICES` of `parses_state_tokens` and its rows to
  `a_state_for_no_active_device_is_an_error` (both in
  `src/app/capture.rs`), as the multimeter did. Check:
  `cargo test --locked parses_state_tokens`.
- **K8. Its probe in the test bench** (`src/ui/console/testing.rs`), as
  the meter's: a `Probe` variant for its commands, its arm in the `match`
  of `Bench::open_with`, a sender for its events,
  `Bench::<kind>(size, states)`, an accessor of its instrument and one of
  the commands sent, as `Bench::meter`, `meter_inst`, `meter_sent` and
  `meter_events`
  ([The test bench](testing.md#the-test-bench)). A device that is not in
  `STARTER` gets a bench of the starter devices and itself
  (`starter_and`), as `Bench::multimeter`. The device folder's `Command`
  and `Event` carry no prefix ([Names](code-style.md#names)), and the
  bench imports egui's `Event`: it takes the worker's module under the
  kind's name, as `rigol_dm858::runtime::{self as multimeter, MultimeterHandle}`,
  and writes `multimeter::Command` and `multimeter::Event`.
- **K9. Its rows in the guards' lists of page folders** (`src/guards.rs`):
  `pages` in `a_device_page_imports_only_its_own_device` gets
  `("src/ui/console/<kind>", Some(own(Kind::is_<kind>, "<kind>")))`, and
  `OWN` in `the_shared_interface_imports_no_device` gets
  `"src/ui/console/<kind>"`, with the array's length raised by one.
  Without its row in `OWN`, its page's import of its device's `model`
  fails as shared interface; without its row in `pages`, no guard checks
  that the page imports only its own device.
  `a_second_scope_or_meter_asks_for_a_page_of_its_own` gets no row: it
  checks the message of `the_one`, which the row in `pages` calls for the
  new kind too, so a second device of the kind fails
  `a_device_page_imports_only_its_own_device` with that message. Check:
  `cargo test --locked guards`.
- **K10. The guards it must pass, and one test it brings**:
  `every_device_has_an_instrument_with_its_tab_and_demo_data` (alone in
  demo mode it has one instrument, and its tab shows its name, a green dot
  and values), `a_device_page_imports_only_its_own_device` (K5),
  `no_worker_names_egui` (no line of its device folder above the test
  module names egui), `the_shell_names_no_device` (K5 to K7), and the
  rest of
  [What a new device gets for free](testing.md#what-a-new-device-gets-for-free).
  `demo_mode_runs_no_instrument_workers` (`src/app/mod.rs`) checks only
  the starter devices and needs no branch for a kind outside `STARTER`; a
  new kind adds a test beside it that starts its device alone in demo
  mode (`DevOptions` with `devices`) and asserts that its instrument's
  `has_worker()` is false, as `demo_mode_runs_no_multimeter_worker`.
  Check: `cargo test --locked`.
- **K11. The places that name each kind.** Each place below names the
  scope's, the supply's, the meter's and the multimeter's parts, or counts
  them, and gets the new kind's beside them:
  - the manual: a page for the kind in `docs/manual/`, as
    `docs/manual/meter.md` and `docs/manual/multimeter.md`, and its line in
    the list of pages under "Every page" in `docs/manual/README.md` (its
    tokens: K7);
  - `README.md`: "What it does" (a line for its page) and "How it is
    built" (the worker threads of `src/devices/<device>/`);
  - `CONTRIBUTING.md`: its first sentence, the kinds of instrument the
    app controls;
  - `Cargo.toml`: the package's `description`, the same kinds;
  - `src/app/instrument.rs`: its `//!`, the instruments the active devices
    get, and the doc comment of `Instrument::start`, each instrument's
    first commands;
  - `src/app/capture.rs`: the doc comments of `DemoVariant`, what each
    demo shows of each kind (the search below leaves this file out: its
    tokens and tests name the meter on many lines);
  - `docs/architecture.md`: the rows `src/devices/<device>/`,
    `src/ui/console/` and `src/core/` (the worker handles) of "Layers"; the
    `devices` row (the `runtime.rs` of the scope, the meter and the
    multimeter) and the `app` row (the instruments that `src/app/mod.rs`
    builds) of "What each layer imports", and the rows of the table below
    it that name their worker and page; "Kinds" (the variants of `Kind`,
    the pages that serve one device, a second device of a kind); "Threads"
    (the instruments that start a worker, how each worker waits); "Demo
    mode" (where each instrument's demo comes from). The file is held to
    150 lines by `the_agent_guides_stay_short_and_link_every_guide`
    (`src/guards.rs`): keep these additions short, or make room;
  - `AGENTS.md`: the Map's rows `src/devices/` and `src/ui/console/`, the
    hard rules that list the typed commands and the private handles, and
    the row of way 3 (a second device of a kind); the same guard holds it
    to 150 lines;
  - `src/ui/console/AGENTS.md`: the instruments under "An instrument and
    its page"; the same guard holds it to 60 lines (`NESTED_MOST_LINES`);
  - `docs/contributing/code-style.md`: under "A device's files" the job of
    `runtime.rs`; under "Errors and log lines" the notices and the typed
    errors each instrument's `drain` records, and the count of the
    instruments whose connection errors are logged ("in all four
    instruments");
  - `docs/contributing/ui-rules.md`: its opening sentence (the pages there
    are); under "Fixed pages" the `regions` of each page's `layout.rs` and
    each page's breakpoints; under "Text that fits" each kind's demo state
    with every value at its widest; under "Every page fits" each page's
    fit test;
  - `docs/contributing/testing.md`: under "What a new device gets for
    free" the sentence on a second scope, meter or multimeter, its fake in
    the table under "Fakes", its bench items beside the meter's
    (`Bench::meter`, `meter_sent`, `meter_events`, `meter_inst`,
    `with_meter`) under "The test bench", and its widest demo state under
    "Demo states and captures";
  - `docs/contributing/reuse-catalog.md`: its fake beside the meter's in
    the table under "Fakes" of the fakes that serve their own folder;
  - `CONTRIBUTING.md`, the last paragraph of "Devices", and this recipe,
    under [Choose the way](#choose-the-way) and at the head of way 3: the
    second device of a kind that takes way 3;
  - for a kind that keeps settings (K1, K5): its keys beside the scope's
    in the manual's
    [Settings and Local State](../manual/README.md#settings-and-local-state)
    and in the architecture's [Settings](../architecture.md#settings);
  - for a device with a hardware test: the count and the line in the hard
    rules of `AGENTS.md`, the list under
    [Hardware tests](testing.md#hardware-tests) and the command under the
    manual's [Hardware tests](../manual/README.md#hardware-tests).

  Where its page has them, also the lists of `ui-rules.md` that name the
  pages that have them today: the readout decimals and the sizes of large
  readings ("Numbers"), a size of text the page draws itself ("Fonts"),
  the two ways values are sent ("Values sent to the instrument"), egui's
  own widgets in its connection fields ("Controls"), the controls that
  hold a click and the actions that arm ("Clicks"), and the trends' series
  colours and the values kept after a disconnect ("Colours").

  Check: this search lists the lines of these places, but this recipe,
  that name the multimeter, the kind added last, which every list of the
  kinds names, or that count the kinds. Each hit that names the kinds, or
  counts them, names the new kind beside them; a hit about the multimeter
  alone, as an example or a fact of the DM858, stays as it is:

  ```bash
  rg -n -i 'multimeter|all four|four there are|two pages' --glob '!adding-a-device.md' README.md CONTRIBUTING.md Cargo.toml src/app/instrument.rs AGENTS.md docs/architecture.md docs/contributing/ docs/manual/README.md src/ui/console/AGENTS.md
  ```

  Then `cargo test --locked every_doc_link_resolves` and
  `cargo test --locked every_path_a_doc_names_exists`.
- **K12. Capture each of its demo states and look**, as in P6, with its
  `BCP_STATE` tokens, then the four checks, as in P7.

## From experimental to verified

- The person with the instrument brings, in the device's merge request,
  everything the template `.gitlab/merge_request_templates/Device.md`
  asks for, and the status is set to `verified` in review
  ([CONTRIBUTING.md](../../CONTRIBUTING.md#devices)). An agent cannot:
  [AGENTS.md](../../AGENTS.md#what-an-agent-cannot-do).
- The merge request that sets the status to `verified` adds the device's
  row to the README's table of
  [supported instruments](../../README.md#supported-instruments); the guard
  `every_verified_device_has_its_readme_row` fails without it.
- Its page's "What was tested" holds the comparison of
  [Values against a reference](#values-against-a-reference), in the
  skeleton's two tables: for each value and each range or setting, the
  source, what the display showed and what the instrument sent; for each
  write, where it was read at the instrument. Captured bytes and a debug
  log do not replace it.
- A driver's captured bytes are a test built from bytes read from the
  instrument, named as [Names](code-style.md#names) says.
- A profile's captured bytes are the app's debug log of one session with
  the supply: [docs/profiles.md](../profiles.md#from-experimental-to-verified).
- Why to send an instrument back as a merge request, also unfinished:
  [CONTRIBUTING.md](../../CONTRIBUTING.md#your-instrument).
