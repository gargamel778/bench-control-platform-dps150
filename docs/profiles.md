# Supply profiles

[README](../README.md)

A supply profile is one TOML file in `profiles/` that describes a power
supply which speaks Modbus RTU over a serial port and keeps what the app
needs in plain holding registers. It names the registers, their scales,
the supply's limits, the defaults of the connection and the values of demo
mode. It holds no code: one engine, `ProfileSupply` in
`src/kinds/supply/profile/engine.rs`, runs every profile behind the supply
contract, and the supply page draws it as it draws every supply. The
Hanmatek HM310T runs from its profile,
[profiles/hanmatek-hm310t.toml](../profiles/hanmatek-hm310t.toml).

The build finds every file in `profiles/` and checks it with
`src/kinds/supply/profile/format.rs`; a profile that fails a check fails
the build. The device list gets an entry per profile, with the id, name,
maker, transport and status of the file.

## What a profile can say, and what it cannot

A profile says which register switches the output; which registers hold
the measured voltage, current and power and the set voltage, current, OVP,
OCP and OPP, each in one register or two, at a scale; the protection
status as a bit field; the memory presets as slots at a fixed distance; a
buzzer; up to six registers that the Device section shows as numbers, one
of which can be an identity the supply has to report at connect; the
defaults of the connection; and the values of demo mode. The engine reads
with function `0x03` (read holding registers) and writes with `0x06`
(write single register), nothing else.

What a profile cannot say, by construction: a write at connect, a wait, a
repeat, a sequence of steps, a timer or a poll rate, another Modbus
function than `0x03` and `0x06`, a value above a limit. The engine writes
only what the user asks for, and never more than a limit. What format 1
does not have yet is [at the end](#what-format-1-does-not-have).

## Add a supply with a profile

1. Copy `profiles/hanmatek-hm310t.toml` to `profiles/<id>.toml`. The id is
   the maker and the model in lower case, in kebab case, for example
   `acme-ps3005`, and it is the file name without `.toml`. It never
   changes once used: the settings keep the supply's values under it.
2. Set `status = "experimental"` (the copy says `verified`, which would
   let the app write from the first click) and change every value to your
   supply's: its registers, scales and limits, the defaults of the
   connection and the demo values. Leave out what your supply does not
   have: OVP, OCP and OPP, `[protection]`, `[presets]`, `[buzzer]`,
   `[[info]]` and `[demo]` are optional (see
   [the format](#the-format-version-1)).
3. Write its page `docs/devices/<id>.md`: the head table under its README
   link, as on [the HM310T's page](devices/hanmatek-hm310t.md), then what
   you know of its protocol, its limits and the sources of its register
   map. A test compares the head with the file.
4. `cargo build` checks the file. It lists every problem at once, one line
   each, with the file and the key path, for example
   `profiles/acme-ps3005.toml: serial.slave: 0 is not in 1 to 247`.
5. `BCP_DEMO=1 BCP_DEVICES=<id> cargo run` shows its page with its demo
   values. Demo mode reaches no instrument.

That is all: no line in `src/devices/mod.rs`, no README row (only the
devices the app starts with have one), and the maintainer adds the
`CHANGELOG.md` line when merging. `BCP_DEVICES` or `active_devices` in the
settings give the supply a tab.

The tests a profile gets without writing one, in `cargo test`:

- `every_profile_runs_through_the_worker` (`src/kinds/supply/profile/mod.rs`)
  runs the profile through the supply worker over a fake that holds its
  demo registers: Connect, a read that shows the demo, each write the
  profile allows once (the output on and off, each set value, a store and
  a recall of M1, the buzzer off and on) with its notice and its read-back,
  and no other write.
- For every supply of the list: the supply page fits at every window size
  and display scale and keeps its regions; the generic code names no
  device; the contract checks; and the output safety test, which allows an
  output write only from the output switch and "All outputs off".
- The head of its page in `docs/devices/` against the file.

### Readings only

A supply whose status is `experimental` starts in readings only. The app
connects, reads and shows it as any other supply, and sends it no write:
the output switch, the setpoints, the protection values, the memory tiles
and the buzzer are disabled, and "All outputs off" skips it and names it.
Unlock, right of Connect on its page, unlocks control with two clicks
while the supply is connected and has reported (see the
[manual](manual/supplies.md)). The settings keep the unlock in the
supply's table, `[devices.<id>]`, as `unlocked = "profile <16 hex digits>"`:
a checksum of the profile's values, in which comments, blank lines and the
order of keys do not count and every value does. A profile whose values
changed starts in readings only again, until the next unlock.

### From experimental to verified

A profile is `verified` when its merge request has everything the `Device`
template asks for, as [CONTRIBUTING.md](../CONTRIBUTING.md#devices) says:
what was tried on the hardware, a capture of its page with the real
supply, the source of the register map and the captured bytes. A profile
has no test of its own, so its captured bytes are the app's debug log of
one session with the supply. With the supply on its port, start the app
with a tab for the profile (`BCP_DEVICES` gives it one, as
`active_devices` in the settings does):

```bash
RUST_LOG=bench_control_platform::protocol::modbus=debug BCP_DEVICES=<id> cargo run
```

Then connect, unlock control, try what the template lists and add the log
to the merge request. Each exchange that completes is one line with the
request and the response in hex bytes. This is a normal start: it loads
your settings and talks to the instrument.

### For yourself today, a merge request from 1.0 on

A profile is for your own bench today. The project is on its way to 1.0;
the steps are on its [roadmap](https://benchcontrolplatform.com/roadmap/).
Until then the code an instrument builds on changes with every step, so a
merge request for an instrument makes sense from 1.0 on. Before that,
please request an instrument in [an issue](../CONTRIBUTING.md#issues); a
link to your profile there is welcome. From 1.0 on, please send your
profile back as a merge request, also when it is not finished: it is
welcome as `experimental`, and nobody has to describe the same supply a
second time.

## The format, version 1

One file `profiles/<id>.toml` per supply. Every table and every inline
table refuses keys it does not know. Each problem a check finds is one
line that starts with the key path it is about, such as
`limits.voltage: -1 is not a finite number above 0`, and the build lists
every problem of every file. A file that does not parse (a key the format
does not know, a missing key, a value of the wrong type) has one problem:
toml's message, with the key path as far as the file's lines tell, and
the line.

A register is an integer from `0x0000` to `0xFFFF`, in hex as here or in
decimal. A scale is one of `1`, `10`, `100`, `1000` and `10000`: the
register holds the value times the scale, so scale 100 is steps of 0.01.
A value is an inline table `{ register, scale, words }` and a set value
`{ register, scale, words, step }`, for example
`voltage = { register = 0x0010, scale = 100 }`. The limit of a value is
the voltage limit for the voltage and OVP, the current limit for the
current and OCP, the power limit for the power and OPP.

| Key | Type | Default | Check and meaning |
|---|---|---|---|
| `format` | integer | required | `1` |
| `id` | string | required | kebab case, `^[a-z0-9]+(-[a-z0-9]+)*$`, equal to the file name without `.toml` |
| `name` | string | required | 1 to 10 characters; the model, as the tab, the header and the log show it; a name longer than its place in the header shows there cut, with the whole name on hover |
| `maker` | string | required | 1 to 12 characters; the header shows it with the limits, `Acme, 60 V / 10 A`, and a line longer than its place cut, with the whole line on hover |
| `status` | string | required | `"verified"` or `"experimental"` |
| `protocol` | string | required | `"modbus-rtu"` |
| `transport` | string | required | 1 to 60 characters; the transport of the head of its page in `docs/devices/` |
| `note` | string | none | 1 to 80 characters; the hover text of the protection chips and of the OPP label |
| `[serial]` `baud` | integer | required | 1200 to 115200, the range of the page |
| `[serial]` `slave` | integer | required | 1 to 247 |
| `[serial]` `timeout_ms` | integer | required | 100 to 5000 |
| `[limits]` `voltage`, `current` | float | required | finite, above 0 and below 100, also as a memory tile shows it: rounded to the scale of `[presets]` and written with two decimals (voltage) or three (current), so `99.995` at scale 100 is `100.00` and refused; and as each of its set fields shows it (see every set value) |
| `[limits]` `power` | float | `voltage * current` | finite, above 0; as the OPP's field shows it (see every set value) |
| `[output]` `register` | register | required | writes 1 (on) or 0 (off); any value but 0 reads as on |
| `[measured]` `voltage`, `current` | value | required | |
| `[measured]` `power` | value | none: the measured voltage times the current | |
| `[set]` `voltage`, `current` | set value | required | |
| `[set]` `ovp`, `ocp`, `opp` | set value | none: the supply lacks it | |
| value: `register` | register | required | |
| value: `scale` | integer | required | a scale |
| value: `words` | integer | `1` | `1` or `2`; `2`: the high word at `register`, the low word at `register + 1` |
| set value: `step` | float | `10 / scale` | the step of its stepper: finite, at least `1 / scale`, at most its limit |
| every value and set value | | | its limit times its scale fits its words (65535 or 4294967295) |
| every set value | | | its limit as its field shows it, rounded to its scale and written with its decimals, at most 7 characters: the voltage limit in the set voltage and OVP, the current limit in the set current and OCP, the power limit in OPP; below 10000 at scale 100 (`9999.99`), below 100 at scale 10000 (`99.9999`); a problem names the limit |
| `[protection]` `register` | register | none: no trips | |
| `[protection]` `bits` | array of strings | required with the table | 1 to 16 labels of 1 to 8 characters; bit n set shows label n, any set bit beyond the list one `UNKNOWN` |
| `[presets]` `count` | integer | none: no slots | 1 to 6, the tiles of the memory strip |
| `[presets]` `base`, `stride` | register, integer | required with the table | slot n (from 0) starts at `base + n * stride`; `stride` at least the distance of the two offsets plus one; the last slot's registers at most `0xFFFF` |
| `[presets]` `voltage`, `current` | `{ offset, scale }` | required with the table | the two `offset` values differ, each below `stride`, and span at most 125 registers (the higher minus the lower plus one): a slot is one read, which takes the registers between them too; each `scale` a scale, and the voltage or current limit times it fits one register (65535) |
| `[buzzer]` `register` | register | none: no buzzer | reads 0 as off, else on; a failed read shows "not available"; writes 1 or 0 |
| `[[info]]` `label`, `register` | string, register | none: no Device rows | at most 6 rows; `label` 1 to 14 characters; the value shown as a decimal number |
| `[[info]]` `expect` | integer | none | 0 to 65535, at most one row has it; checked at connect |
| every register of a file | | | no two keys share a register: the output, protection, buzzer and info registers, each word of every value and set value, and the two registers of each preset slot are all different |
| `[demo]` `port`, `wide_port` | string | `"/dev/cu.usbserial-1420"`, `"/dev/cu.usbserial-A50285BI"` | 1 to 40 characters |
| `[demo]` `output`, `buzzer` | bool | `true`, `true` | |
| `[demo]` `measured` | `{ voltage, current, power }` | voltage: the demo's set voltage; current: 5 % of the current limit; power: their product | each from 0 to its limit |
| `[demo]` `set` | `{ voltage, current, ovp, ocp, opp }` | voltage 40 % and current 20 % of their limits; OVP, OCP and OPP at their limits | only values the profile has; each from 0 to its limit |
| `[demo]` `presets` | array of `[voltage, current]` | slot n (from 0) at `voltage limit * (n + 1) / (count + 1)` and 20 % of the current limit | one pair per slot, each value from 0 to its limit |
| `[demo]` `info` | array of integers | each row's `expect`, else 0 | one per info row, 0 to 65535 |
| `[demo]` `trend` | `{ current_before, at }` | none: no step | `at` above 0 and below 1; `current_before` from 0 to the current limit |

What the page makes of a profile:

- The limits are those of `[limits]`, not read from the supply. The
  page's value slots show at most two digits before the point of a voltage
  or a current (a memory tile writes `99.99 V` and `99.999 A`) and seven
  characters in a set field, the set voltage and current, OVP, OCP and OPP
  (`9999.99 W`), so the checks bound the limits to that; a supply above a
  bound needs a page change first.
- A set value's field has the resolution `1 / scale`, as many decimals as
  the scale has zeros, and the step `step`. The readouts take the decimals
  of the measured voltage's and current's scales, and of the power's, or
  without a power register the larger of the two.
- What the profile leaves out keeps its place: a missing OVP, OCP or OPP
  keeps its row under Protection with "not available"; without
  `[presets]` the memory strip shows "not available"; without
  `[protection]` there is no protection chip; without `[buzzer]` there is
  no Buzzer row under Device.
- The Device section shows a row per `[[info]]`; the Connection section
  has Port, Baud, Slave and Timeout, with the values of `[serial]` as the
  defaults and the ranges above.
- A profile has no CV and CC lamps, no energy and charge totals, no
  protection rows and no USB ids: its port comes from a scan of all ports
  or is entered by hand.

## What the engine reads, and when

The supply worker, the one thread that drives a supply, asks the engine
for a read:

- a full read on Connect, on Refresh and after a store, a recall or a
  buzzer write;
- a fast read every 500 ms without a command (the poll) and after an
  output or a set write.

A fast read is, in this order, one request each and only what the profile
has: the output, the set voltage, the set current, the measured voltage,
current and power, the protection status, OVP, OCP and OPP. A value of two
words is one request of two registers.

A full read is the info rows in the order of the file, the buzzer and each
preset slot (one request from the lower of its two registers to the
higher), then the fast read.

The engine keeps what a full read got: a fast read shows the info rows,
the buzzer and the presets of the last full read, and before the first
full read a fast read reads fully. A read keeps its answers only when every
request of it succeeded; a failed request fails the read, and a failed poll
ends the connection with its error. The one exception is the buzzer: when
its read fails, because the supply does not answer or refuses it, the
buzzer shows as "not available", and the read goes on.

What the registers mean:

- a value is its register, or its two words with the high word first,
  divided by its scale;
- the output is on for any value but 0;
- bit n of the protection register shows label n of `bits`, and any set
  bit beyond the list adds one `UNKNOWN`; 0 is no trip;
- the buzzer is off at 0, else on;
- an info row shows its register as a decimal number;
- without a measured power, the power is the measured voltage times the
  measured current.

## How it writes

Every write is a single-register write (`0x06`); a value of two words is
two writes, the high word first. The engine writes only what the app asks
for, the app asks only on a user action, and a supply in readings only
gets nothing.

- The output: 1 on, 0 off, into the output register. Only the output
  switch and "All outputs off" send it.
- A set value (voltage, current, OVP, OCP, OPP): the value as a 32-bit
  float, refused when it is not finite or is negative (`-0` too) with
  `invalid <key> value <value>: expected a finite, non-negative number`;
  above its limit it is clamped to the limit; then times the scale,
  rounded. A value the profile lacks is refused with `<name> has no <field>`,
  for example `PS3005 has no OPP`, and nothing is sent.
- A store into a slot: the slot's voltage register, then its current
  register, each refused and clamped as a set value and scaled with the
  slot's scales (`preset_voltage` and `preset_current` in the error text).
- A recall of a slot: one read of the slot, then its voltage and its
  current written as the set voltage and the set current, voltage first.
  A recall never touches the output.
- The buzzer: 1 on, 0 off, into the buzzer register.
- A slot or a buzzer the profile lacks is refused with
  `<name> has no preset M<n>` or `<name> has no buzzer`, and nothing is
  sent.

After each write the worker reads back, fast after the output or a set
value and fully after a store, a recall or a buzzer write, so the page
shows what the supply kept.

## Connect

Connect opens the serial port with the port, baud, slave and timeout of
the page, 8N1 (`Profile::open` in `src/kinds/supply/profile/mod.rs`). If
an info row has `expect`, connect reads that register once, and another
value refuses the connection with
`<name>: <label> is <value>, the profile expects <expect>`. Without
`expect` connect sends nothing. Then the worker's full read is the first
exchange. Nothing is written at connect.

## Demo values

In demo mode nothing connects. A profile's supply shows its `[demo]`
values, or the defaults of the table for what it leaves out. The engine
writes them into the profile's registers with its own encoders and reads
them back with its decoder, so the page shows what a read of those
registers would show, rounded to their scales.

- `BCP_STATE=supply-wide`: every reading, set value and preset at its
  limit, with `wide_port` as the port.
- `BCP_STATE=supply-trip`: every label of `bits` tripped at once, the
  output off and the readings at 0.
- `BCP_DEMO=mixed`: the supply is disconnected.
- The trend: 15 minutes, two samples a second, at the demo's measured
  voltage and current (not rounded to their registers), with a small
  wobble. With `trend`, the current is `current_before` until the share
  `at` of the 15 minutes, then the measured current.

## The HM310T's profile

The worked example, as it is in `profiles/hanmatek-hm310t.toml` (a test
keeps this copy equal to the file):

```toml
# hanmatek-hm310t.toml: the Hanmatek HM310T bench supply over USB serial, Modbus RTU.
# The register map follows pyHM310T (https://github.com/joeyda3rd/modbus-power-supply),
# license MIT, as docs/devices/hanmatek-hm310t.md says.
format = 1
id = "hanmatek-hm310t"
name = "HM310T"
maker = "Hanmatek"
status = "verified"
protocol = "modbus-rtu"
transport = "USB serial, Modbus RTU"
note = "HM310T: OPP and protection decoding are provisional"

[serial]
baud = 9600
slave = 1
timeout_ms = 400

# Constants of the supply, not read from it: OPP up to 30 V x 10 A.
[limits]
voltage = 30.0
current = 10.0
power = 300.0

# 1 on, 0 off.
[output]
register = 0x0001

# The display: 0.01 V, 0.001 A, and the power in two registers, high word first, 0.001 W.
[measured]
voltage = { register = 0x0010, scale = 100 }
current = { register = 0x0011, scale = 1000 }
power = { register = 0x0012, scale = 1000, words = 2 }

# OCP is kept in steps of 0.01 A, the current setpoint in 0.001 A; OPP in two registers, 0.01 W.
[set]
voltage = { register = 0x0030, scale = 100 }
current = { register = 0x0031, scale = 1000 }
ovp = { register = 0x0020, scale = 100 }
ocp = { register = 0x0021, scale = 100, step = 0.01 }
opp = { register = 0x0022, scale = 100, words = 2, step = 1.0 }

# Bit 0 OVP to bit 4 SCP; any higher bit shows as UNKNOWN.
[protection]
register = 0x0002
bits = ["OVP", "OCP", "OPP", "OTP", "SCP"]

# M1 to M6, 0x10 apart: the voltage, then the current in the next register.
[presets]
count = 6
base = 0x1000
stride = 0x10
voltage = { offset = 0, scale = 100 }
current = { offset = 1, scale = 1000 }

# Some units expose it only in the hidden config menu; then it shows as not available.
[buzzer]
register = 0x8804

# Shown as numbers, nothing checked.
[[info]]
label = "Model"
register = 0x0003

[[info]]
label = "Comm address"
register = 0x9999

# The values the supply page was designed with: 12 V at 0.482 A, the load at 0.3 A before 40 % of
# the trend.
[demo]
output = true
measured = { voltage = 12.0, current = 0.482, power = 5.784 }
set = { voltage = 12.0, current = 2.0, ovp = 13.0, ocp = 2.5, opp = 60.0 }
presets = [[3.3, 1.0], [5.0, 2.0], [9.0, 1.0], [12.0, 2.0], [15.0, 1.5], [24.0, 1.0]]
buzzer = true
info = [3010, 1]
trend = { current_before = 0.300, at = 0.4 }
```

What follows from it:

- Its poll is ten requests: `0x0001` (output), `0x0030` and `0x0031` (set
  voltage and current), `0x0010`, `0x0011` and `0x0012` with two words
  (measured), `0x0002` (protection), `0x0020`, `0x0021` and `0x0022` with
  two words (OVP, OCP, OPP).
- Its full read is nineteen: `0x0003` (Model), `0x9999` (Comm address),
  `0x8804` (buzzer), the six slots at `0x1000`, `0x1010` up to `0x1050`
  with two registers each, then the ten of the poll.
- No info row has `expect`, so connect sends nothing and the full read is
  the first exchange.
- OCP has scale 100 and step 0.01: it steps by 0.01 A, as the supply keeps
  it. The current setpoint, scale 1000, has the resolution 0.001 A and the
  default step 10 / 1000 = 0.01 A.
- OPP has two words at `0x0022` and `0x0023` in 0.01 W: a write is two
  single-register writes, `0x0022` first.
- Its demo shows 12 V and 0.482 A at a set 12 V and 2 A, and a trend whose
  current steps from 0.3 A to 0.482 A at 40 % of the 15 minutes.
- Its old names, the `BCP_TAB` token `hanmatek`, the `selected_tab` value
  `Hanmatek` and the flat settings keys such as `hanmatek_port`, come from
  `PROFILE_LEGACY` in `src/devices/mod.rs`, for settings written by builds
  before the device list. A new profile has none.

## What format 1 does not have

Each comes with the first profile that needs it:

- a regulation register, for the CV and CC lamps;
- input registers (function `0x04`);
- writes of several registers in one request (function `0x10`);
- a value of two words with the low word first;
- signed values;
- scales that are not powers of ten;
- USB ids, to find the supply's port in a scan.

If your supply needs one of them, ask for it in an issue with the
`Instrument-request` template (see
[CONTRIBUTING.md](../CONTRIBUTING.md#issues)): the supply, what it needs
and where its register map comes from. A supply that a profile cannot
describe, such as one with a protocol of its own, needs a driver: a folder
like `src/devices/sim_psu/`, as
[AGENTS.md](../AGENTS.md#you-want-to-add-a-supply) lists.
