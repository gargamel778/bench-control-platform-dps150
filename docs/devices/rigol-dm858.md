# Rigol DM858

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| Rigol | DM858 | bench multimeter | `verified` | LAN, SCPI over TCP |

Bench multimeter over LAN with SCPI, the first instrument of the kind
multimeter. The app reads it, and its page sets the function, the range
and the rate and has a SCPI console, from the first click: the lock of
the multimeter's page holds only for a multimeter with the status
`experimental`. Its instrument is `MultimeterInstrument` in
`src/ui/console/multimeter/instrument.rs`, next to its page; the functions,
the readings as the multimeter sends them, the typed writes and what the
console refuses are in `src/devices/rigol_dm858/model.rs`. The driver,
`RigolDm858` in `src/devices/rigol_dm858/driver.rs`, sends the queries,
the lines of the typed writes and the console's lines, and reads the
replies. The worker in `src/devices/rigol_dm858/runtime.rs` runs the
driver on a thread of its own: it holds one connection from Connect to
Disconnect, a new one after Remote, and polls the multimeter over it twice
a second. The [manual](../manual/multimeter.md) describes its page.

## Status

`verified`: the maintainer runs this instrument with the app. That rests
on the points of the
[`Device` template](../../.gitlab/merge_request_templates/Device.md), all
on one DM858, and "What was tested" holds the details:

- Instrument: Rigol DM858, firmware 00.01.00.00.22. The multimeter shows
  no hardware revision under that name; its system information shows
  "system version 1.5.5" and "software version 00.01.00.00.22".
- Operating system: macOS 26.7.3.
- Tried on the hardware, with the multimeter's own operations: Connect;
  every value the page shows, compared with a reference on every range on
  2026-11-18; each of the eight functions, auto range in each of the six
  functions with a range, all 37 fixed ranges of the page's lists and
  each of the three rates, set from the page and read on the display on
  2026-12-04; Local at the multimeter, and Remote; the console after
  Local and in remote; hold and relative on at the multimeter during a
  write; Disconnect; the cable pulled while connected; the app quit while
  connected.
- Capture: a capture of the page with the multimeter connected was taken
  on 2026-12-04. It is not in the repository, because it shows the
  multimeter's serial number and its address in the network.
- Protocol knowledge: Rigol's programming guide and user guide, and the
  replies captured from the multimeter (see "Sources and licenses").
- Captured bytes: the seven tests built from bytes captured from the
  multimeter, whose names end in `_captured_from_dm858`, listed at the end
  of "What was tested".

## What was tested

| Item | Value |
|---|---|
| Hardware revision | not shown: the multimeter's system information has no hardware revision under that name; it shows "system version 1.5.5" |
| Firmware | 00.01.00.00.22, the "software version" of its system information and the firmware of its reply to `*IDN?` |
| Operating system | macOS 26.7.3 (2026-12-04) |
| Hardware tests | `dm858_hardware_reads` in `src/devices/rigol_dm858/driver.rs`, read-only and ignored by default; it locks the multimeter's keys while it runs; how to run it is in the [manual](../manual/README.md#hardware-tests) |

The app was connected to one DM858 on 2026-11-17 and read without a beep.
`dm858_hardware_reads` was run there on 2026-11-18 and passed. Read-only
scripts sent queries to that DM858 on 2026-11-17 and 2026-11-18, and the
tokens and values on this page come from their replies. On 2026-11-18 a
script took readings on every range of DC and AC voltage, DC and AC
current, resistance and capacitance, in continuity and in frequency, each
with a known source: a bench supply, resistors, capacitors and a signal
generator.

On 2026-11-18 the page of the app, with its readings scaled by their
range, was then compared with the multimeter's display: DC voltage
at 5 V and at 0.05 V, the range and the value following from 0.05 V to
5 V on auto range, resistance at 100 Ohm and 100 kOhm, DC current at
5 mA, capacitance at 95 uF, continuity at 100 Ohm, AC voltage at 0.7 V
and 1 kHz, and a frequency of 1 kHz, which the page shows as sent. All
matched, and Disconnect freed the keys. The same day the person with the
instrument pulled the cable while connected and found that the app
behaved as intended (the failed polls of "Transport parameters").
On 2026-11-19, Local at the multimeter freed the keys while the app
stayed connected, and the page followed a function and a range changed
at the panel (see "Quirks and timing").

At the bench on 2026-11-19 a script held one connection to the same
DM858, nothing on the leads, polled it as the app does (`CONFigure?`,
`DATA:LAST?`, `CONFigure?` twice a second) and sent it, one at a time,
`CONFigure:VOLTage:DC 10`, `VOLTage:DC:RANGe:AUTO ON`,
`CONFigure:RESistance`, `FUNCtion "VOLTage:DC"`, `VOLTage:DC:NPLC 0.4`
and `VOLTage:DC:NPLC 20`, and after Local `CONFigure:VOLTage:DC 1`. Each
was taken, showed on the display and left no error. Of the lines the app
sends (see "Protocol"), that run sent `FUNCtion "VOLTage:DC"`,
`VOLTage:DC:RANGe:AUTO ON`, `VOLTage:DC:NPLC 0.4` and
`VOLTage:DC:NPLC 20`, and nothing else; the script set its fixed ranges
with `CONFigure`, which the app does not send. The app itself sent
nothing but its queries until the bench check of 2026-12-04.

At the bench on 2026-12-04 the app, version 0.12.0 started normally, was
used on the same DM858, nothing on its leads. While control was locked,
the chips opened no list; two clicks on Unlock unlocked it. Each of the
eight functions picked from the page's list (`FUNCtion "<name>"` with all
eight names) showed on the display and the page followed; the multimeter
did not beep, its keys stayed locked and the page showed no notice. In
each function with a range, `AUTO` and fixed ranges were picked: 10 V in
DC voltage, 750 V in AC voltage, 100 uA in DC current, 1 mA in AC
current, 100 Ohm and 50 MOhm in resistance and 1 nF in capacitance. Each
was taken, the display's range and the range chip agreed, and no notice
came. These were the first lines `<node>:RANGe <value>` that reached the
multimeter, with the values as plain decimals: `10`, `750`, `0.0001`,
`0.001`, `100`, `100000000` and `0.000000001`. The other fixed ranges of
the lists were not picked. FAST, MEDIUM and SLOW, picked in DC voltage,
DC current and resistance, were each taken; the display calls them Fast,
Medium and Slow. Local at the multimeter freed its keys, a function
changed at the panel showed on the page, and a function picked on the
page in local was taken with the keys staying free. A click on Remote
made the display show "unlocked" for a moment and brought the remote icon
and the key lock back; the page kept its statistics and its trend. In the
console, after Local, `*IDN?` with Query showed its reply, and with the
`*IDN?` of the proof after it the multimeter did not beep and its keys
stayed free; `VOLTage:DC:NPLC 0.4` with Send made the display show Fast
and the rate chip followed, and `VOLTage:DC:NPLC 20` set it back. A range
was picked on the page while hold was on at the multimeter, and a
function while relative was on; the display and the page showed nothing
unusual. A script read the
multimeter's error queue with `SYSTem:ERRor?` while the app was closed or
disconnected: before the check it held eight `-108,"Parameter not
allowed"` and was read empty, and after one minute of the app connected
without a click, and after the whole check, it was empty (see "Quirks and
timing").

Later at the bench on 2026-12-04, with the same DM858 and app and nothing
on its leads, the 30 fixed ranges of the page's lists that had not been
picked were each picked and read on the display: the display's range and
the range chip agreed, and no notice came. So all 37 fixed ranges the
page offers have been read at the multimeter: DC voltage 100 mV, 1 V,
10 V, 100 V and 1000 V; AC voltage 100 mV, 1 V, 10 V, 100 V and 750 V; DC
and AC current 100 uA, 1 mA, 10 mA, 100 mA, 1 A and 10 A; resistance
100 Ohm, 1 kOhm, 10 kOhm, 100 kOhm, 1 MOhm, 10 MOhm and 50 MOhm;
capacitance 1 nF, 10 nF, 100 nF, 1 uF, 10 uF, 100 uF, 1 mF and 10 mF.
In the console, while the multimeter was in remote and its keys locked,
`*IDN?` with Query showed its reply, and `VOLTage:DC:NPLC 0.4` and
`VOLTage:DC:NPLC 20` with Send made the display's rate go to Fast and
back; the multimeter did not beep, and its keys stayed locked. The app
quit while it was connected: the display showed "unlocked", the keys were
free, and a new start of the app connected again. The app ran on macOS
26.7.3. A capture of the page with the multimeter connected was taken; it
is not in the repository, because it shows the multimeter's serial
number and its address in the network.

| Write | Value | Read at the instrument |
|---|---|---|
| Function | `FUNCtion "<name>"`, each of the eight names | each of the eight on 2026-12-04: the display showed the function, the page followed |
| Auto range | `<node>:RANGe:AUTO ON`, each of the six nodes | each of the six on 2026-12-04: the display's range and the range chip agreed |
| Range | `<node>:RANGe <value>`, each range of the table under "Protocol" | each of the 37 ranges of the lists on 2026-12-04, first `10` on `VOLTage:DC`, `750` on `VOLTage:AC`, `0.0001` on `CURRent:DC`, `0.001` on `CURRent:AC`, `100` and `100000000` on `RESistance` and `0.000000001` on `CAPacitance`, then the other 30: the display's range and the range chip agreed, no notice |
| Rate | `<node>:NPLC 0.4`, `5` and `20`, each of the three nodes with a rate | each of the three on each of the three nodes on 2026-12-04: taken, the display showed Fast, Medium and Slow |

These tests are built from the replies:

- `every_token_names_its_function_captured_from_dm858` and
  `waits_for_the_first_value_after_a_change_of_function_captured_from_dm858`
  in `src/devices/rigol_dm858/model.rs`: the tokens, and the replies
  without a value after a change of function;
- `parses_the_identity_captured_from_dm858` (with a made-up serial
  number), `parses_readings_of_the_eight_functions_captured_from_dm858`
  and `reads_the_setup_of_each_function_captured_from_dm858` in
  `src/devices/rigol_dm858/driver.rs`: the replies to `*IDN?`,
  `DATA:LAST?` and the setup queries. The last one runs the driver against
  the fake multimeter of `src/devices/rigol_dm858/fake.rs`, which answers
  as the instrument did, each number in the unit of the display on the
  range it answers;
- `a_reading_is_in_the_unit_of_the_display_on_its_range_captured_from_dm858`
  in `src/devices/rigol_dm858/driver.rs`: a `CONFigure?` reply and a
  `DATA:LAST?` reply of each range in the script's log of 2026-11-18 (all
  but the 1 V and 10 V ranges of DC voltage, which the log does not hold),
  the value in the base unit they give, and four frequency readings that
  give none;
- `the_worker_sends_the_pinned_queries` in
  `src/devices/rigol_dm858/runtime.rs`: the worker over one connection to
  the fake multimeter, which serves readings of the bench and a made-up
  token at the end. It pins every line the worker sends, with the
  `CONFigure?` before and after each `DATA:LAST?`, the range switch and the
  rate read at the first poll, after ten polls and at each other
  `CONFigure?` reply, and each line is one of `QUERIES`;
- `the_settable_fake_takes_the_writes_captured_from_dm858` in
  `src/devices/rigol_dm858/fake.rs`: the steps of the script of
  2026-11-19 and the multimeter's replies to them, against `settable()`,
  the fake multimeter that keeps its settings and takes the writes as the
  multimeter took them. Tests of the writes and of the console, the
  driver's and the worker's, run against it;
- `a_command_and_the_newline_it_gets_leave_in_one_write` in
  `src/transport/tcp.rs`: a query and its line feed leave in one write. A
  read-only script showed at one DM858 that the multimeter beeps at each
  `DATA:LAST?` whose line feed comes in a write of its own, and at no
  `DATA:LAST?` or `CONFigure?` whose line feed comes in the same write.

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | LAN, a raw TCP socket to the host of the settings | `Config` in `src/devices/rigol_dm858/model.rs` |
| Port | 5025 by default; port 5555 is closed on the instrument | `DEFAULT_PORT` in `src/devices/rigol_dm858/model.rs` |
| Framing | a line feed after each query and after each reply | `TcpConnection` in `src/transport/tcp.rs`, under `ScpiClient` in `src/protocol/scpi.rs`, which `RigolDm858` in `src/devices/rigol_dm858/driver.rs` holds |
| Reply deadline | 1000 ms by default, 200 to 5000 ms; a value outside is brought to the nearer end; it also bounds the connect | `DEFAULT_TIMEOUT_MS`, `TIMEOUT_MS_MIN`, `TIMEOUT_MS_MAX` and `Config::timeout` in `src/devices/rigol_dm858/model.rs`; the bounds applied in `load_settings` of `MultimeterInstrument` |
| Connect | one connection from Connect to Disconnect; it asks `*IDN?` first, and a model that does not start with `DM858` ends the connect as an error that names it; a second Connect closes the connection before it opens the next | `Command::Connect` in `src/devices/rigol_dm858/runtime.rs` |
| Polling | every 500 ms, counted from the start of the poll before, `CONFigure?`, `DATA:LAST?` and `CONFigure?` again on the one connection; the first poll follows the identity at once. The reading is dropped when the two `CONFigure?` replies differ, or when the function of the reading's token and the function of their word are both known and differ: the range or the function moved between the queries, the poll sends no reading and is no failed poll, and the next poll reads again. When both are known and the same, the reading carries the range; when either is unknown, it comes without a range and is shown as sent | `POLL_INTERVAL` in `src/devices/rigol_dm858/runtime.rs`, `RigolDm858::read` in `src/devices/rigol_dm858/driver.rs` |
| Setup | the queries that the second `CONFigure?` reply calls for, the range switch and the rate, without a further `CONFigure?`: at the first poll, when the reply is not the one of the poll before, and when ten polls have passed since they were last read, also when that read failed. The page gets the setup each time they are read, so the range chip follows auto range within one poll. A failed setup read is a failed poll; after one at the first poll or a change of function the page shows the function without range and rate until the next setup read, after one at the tenth poll the range and rate read before. A reading where the setup was asked closes the connection at once (see "Quirks and timing") | `SETUP_EVERY` in `src/devices/rigol_dm858/runtime.rs` |
| Failed polls | a poll whose query gets no reply in time, or a reply the driver does not read, fails, and the page greys the last reading; a poll without an error starts the count anew; the third failed poll in a row closes the connection with its error, and only the next Connect opens one again. A reply in the form of another query's reply closes the connection at once (`Error::OutOfStep` in `src/devices/rigol_dm858/driver.rs`) | `FAILED_POLLS` in `src/devices/rigol_dm858/runtime.rs` |
| Writes | each from a pick in a list of the page's band, only while connected and control is not locked: the worker sends the line of `line` between two polls, then at once `CONFigure?` and the setup queries of its reply, the range switch and the rate where the function has them. The page gets the setup; a setup that does not show the write is `NotTaken`, a notice on the page and a warning on the Logs page. A write or its read-back that fails counts as a failed poll. The next poll stays when it was due | `Write` and `WRITES_REVISION` in `src/devices/rigol_dm858/model.rs`; `line`, `RigolDm858::write` and `RigolDm858::read_setup` in `src/devices/rigol_dm858/driver.rs`; `Command::Write` and `Event::NotTaken` in `src/devices/rigol_dm858/runtime.rs` |
| Console and the proof | a line typed into the page's console, only while connected and control is not locked, sent between two polls as a command (Send) or as a query (Query), which waits for one line of reply within the reply deadline. After every line that left, with or without a reply, the worker asks `*IDN?` and reads lines until the connected multimeter's identity comes, within the reply deadline: each line before it is a late reply, shown in the console as late and dropped, and what arrives within 100 ms after the identity is dropped too. Without the identity in time the connection closes with an error that asks to connect again, and an error of the connection during the proof closes it with that error. A console line leaves the count of failed polls as it was, and the next poll stays when it was due | `Command::Send`, `Command::Query` and `Event::Console` in `src/devices/rigol_dm858/runtime.rs`; `RigolDm858::send`, `RigolDm858::ask` and `RigolDm858::prove_in_step` in `src/devices/rigol_dm858/driver.rs` |
| Remote | only while connected, also while control is locked: the worker closes the connection, opens a new one to the same host and port, asks `*IDN?` and polls at once. The readings' times go on from the first connection, and the page keeps its statistics and its trend. Another identity, or a connection that does not open, ends the connection with its error; only the next Connect opens one again | `Command::Reconnect` and `Event::Reconnected` in `src/devices/rigol_dm858/runtime.rs` |

Host, port and reply deadline are kept in the settings table
`[devices.rigol-dm858]` under `host`, `port` and `timeout_ms`. The DM858
is `verified`, so its control is free; a multimeter with the status
`experimental` keeps an unlock of control under `unlocked` as `revision`
and the number of `WRITES_REVISION`, `unlocked = "revision 1"`.

## Protocol

On its own the app sends the multimeter twelve queries. Each only reads;
none changes a setting. A typed write leaves only on a pick in a list of
the page, and a line of the console only when the user sends it; both are
described after the readings. The queries are the list `QUERIES` in
`src/devices/rigol_dm858/driver.rs`, which a test pins, and `RigolDm858`
sends them through one method that refuses any other text: it stops the
worker with a panic before such a text is sent.

| Query | The reply, and what the app makes of it | In the code |
|---|---|---|
| `*IDN?` | maker, model, serial number and firmware, separated by commas: `Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22`; a model that does not start with `DM858` is an error that names it | `RigolDm858::identify`, `QUERIES` |
| `DATA:LAST?` | the last reading: a number in the unit of the display on the current range and the token of its function, `7.50817322E+01 VDC`. The number is taken only in the multimeter's form, a mantissa with a decimal point and an exponent after `E` (`7.50817322E+01`, `9.9E37`); anything else, `75`, `1e5`, a number that is not finite (`NAN`, `INF`) and the tail of a reply split across its deadline (`0817322E+01`) included, is an error with the reply as received. A reply in the form of a setup reply closes the connection (see "Quirks and timing") | `RigolDm858::read`, `QUERIES` |
| `CONFigure?` | the function's word, then its range and its resolution, separated by commas: `VOLT 1.00000000E-01,1.00000000E-06`; the table below. Asked before and after each `DATA:LAST?`. A reading in its place closes the connection (see "Quirks and timing") | `RigolDm858::read`, `QUERIES` |
| `VOLTage:DC:RANGe:AUTO?`, `VOLTage:AC:RANGe:AUTO?`, `CURRent:DC:RANGe:AUTO?`, `CURRent:AC:RANGe:AUTO?`, `RESistance:RANGe:AUTO?`, `CAPacitance:RANGe:AUTO?` | `1` when the multimeter picks the range itself, `0` for a fixed range; a reading in its place closes the connection, any other reply is an error | `RigolDm858::setup`, `QUERIES` |
| `VOLTage:DC:NPLC?`, `CURRent:DC:NPLC?`, `RESistance:NPLC?` | the integration time in power line cycles, `2.00000000E+01`; a reading in its place closes the connection, any other reply that is no finite number is an error | `RigolDm858::setup`, `QUERIES` |

`CONFigure?` is asked for the setup, and its first word decides which of
the other setup queries follow, in the order of the table, with replies as
the multimeter answered them at the bench:

| `CONFigure?` answered | Function | Range | Then asked |
|---|---|---|---|
| `VOLT 1.00000000E-01,1.00000000E-06` | DC voltage | 100 mV | `VOLTage:DC:RANGe:AUTO?`, `VOLTage:DC:NPLC?` |
| `VOLT:AC 1.00000000E-01,1.00000000E-06` | AC voltage | 100 mV | `VOLTage:AC:RANGe:AUTO?` |
| `CURR 1.00000000E-04,1.00000000E-09` | DC current | 100 uA | `CURRent:DC:RANGe:AUTO?`, `CURRent:DC:NPLC?` |
| `CURR:AC 1.00000000E-04,1.00000000E-09` | AC current | 100 uA | `CURRent:AC:RANGe:AUTO?` |
| `RES 1.00000000E+08,1.00000000E+03` | 2-wire resistance | 50 MOhm | `RESistance:RANGe:AUTO?`, `RESistance:NPLC?` |
| `CONT` | continuity | none | nothing |
| `CAP 1.00000000E-06` | capacitance | 1 uF | `CAPacitance:RANGe:AUTO?` |
| `FREQ` | frequency | none | nothing |

The range is the first number, in volt, ampere, ohm or farad; the second
number, the resolution, is not shown. `CONFigure?` follows the range that
auto range picked: 5 V applied in DC voltage on auto range gave
`VOLT 1.00000000E+01,...`, open leads `VOLT 1.00000000E-01,...`.
The largest resistance range, which the panel and Rigol's documents call
50 MOhm, comes as `1.00000000E+08`; the range chip shows `50 MOhm`.
Another first word, such as one of a function not seen at the instrument,
gives no setup, and nothing more is asked. A reply whose first word does
not start with a letter is an error.

`DATA:LAST?` asks for the last reading. The multimeter answers with a
number in exponent notation and the token of its function, for example
`7.50817322E+01 VDC`. The number is in the unit the display uses on the
current range, not in the base unit: on the 100 mV range that reply is
75.0817322 mV. `9.90000000E+37` stands for no value (`NO_VALUE`); the
programming guide's shorter `9.9E37` is read as the same.

The factor from the number to the base unit, for each range as
`CONFigure?` answers it, each measured on 2026-11-18 with a known source
(`Function::scale` in `src/devices/rigol_dm858/model.rs`). A range is
matched with a small tolerance, so `9.99999999E-07` is 1E-06. The app
derives no rule for other ranges: a reading on a range not in the table
is shown as sent.

| Function | Range as `CONFigure?` answers it | Factor to the base unit |
|---|---|---|
| DC voltage | 0.1 | 1e-3 (mV) |
| | 1, 10, 100, 1000 | 1 (V) |
| AC voltage | 0.1 | 1e-3 (mV) |
| | 1, 10, 100, 750 | 1 (V) |
| DC current, AC current | 1e-4 | 1e-6 (uA) |
| | 1e-3, 1e-2, 1e-1 | 1e-3 (mA) |
| | 1, 10 | 1 (A) |
| Resistance | 1e2 | 1 (Ohm) |
| | 1e3, 1e4, 1e5 | 1e3 (kOhm) |
| | 1e6, 1e7, 1e8 | 1e6 (MOhm) |
| Capacitance | 1e-9, 1e-8, 1e-7 | 1e-9 (nF) |
| | 1e-6, 1e-5, 1e-4 | 1e-6 (uF) |
| | 1e-3, 1e-2 | 1e-3 (mF) |
| Continuity | none | 1 (Ohm): 100 Ohm gave `9.87712788E+01`, 1 kOhm `1.00852149E+03` |
| Frequency | none | not knowable (see "Quirks and timing") |

The tokens seen at the instrument, with what the app shows for them
(`Function` in `src/devices/rigol_dm858/model.rs`):

| Token | Function | In the tab | Units |
|---|---|---|---|
| `VDC` | DC voltage | DCV | mV, V |
| `VAC` | AC voltage | ACV | mV, V |
| `ADC` | DC current | DCI | uA, mA, A |
| `AAC` | AC current | ACI | uA, mA, A |
| `OHMS` | 2-wire resistance | R 2W | Ohm, kOhm, MOhm |
| `CONT` | continuity | CONT | Ohm |
| `CAP` | capacitance | CAP | nF, uF, mF |
| `FREQ` | frequency | FREQ | none: the value is shown as sent |

The page shows a value in the base unit in the unit of its magnitude. A
reading with a token the app does not know, a frequency and a reading on
a range not in the table above are shown as sent, number and token, and
enter neither the statistics nor the trend. What the page shows for a
reading without a value is under "Quirks and timing".

A pick in a list of the page's band sends one line of `line` in
`src/devices/rigol_dm858/driver.rs`, which formats every typed write
(`Write` in `src/devices/rigol_dm858/model.rs`); a test pins the 60 lines
it gives (`every_typed_write_is_one_of_the_pinned_lines`). None of them
gets a reply. A number is written as Rust writes the value of the range
table above, in the base unit and without an exponent: `0.1`, `750`,
`0.0001`, `100000000`, `0.000000001`, `0.4`, `20`.

| Write | Line | Names, nodes and values |
|---|---|---|
| Function | `FUNCtion "<name>"` | the eight names `VOLTage:DC`, `VOLTage:AC`, `CURRent:DC`, `CURRent:AC`, `RESistance`, `CONTinuity`, `CAPacitance` and `FREQuency` |
| Auto range | `<node>:RANGe:AUTO ON` | the six nodes `VOLTage:DC`, `VOLTage:AC`, `CURRent:DC`, `CURRent:AC`, `RESistance` and `CAPacitance` |
| Range | `<node>:RANGe <value>` | the six nodes, each with the ranges of its function in the table of factors, such as `VOLTage:DC:RANGe 10` and `RESistance:RANGe 100000000` for 50 MOhm |
| Rate | `<node>:NPLC <cycles>` | the nodes `VOLTage:DC`, `CURRent:DC` and `RESistance`, with 20 (SLOW), 5 (MEDIUM) and 0.4 (FAST) |

Continuity and frequency have no range the driver reads, so the page
writes none there; the AC functions and capacitance have no rate. `line`
gives no line for a range not in the table, and `RigolDm858::write` then
sends nothing. After each write the worker reads the setup back at once
(see "Transport parameters"), and `Write::shown_by` decides whether it
shows the write. A change to a line of `line` raises `WRITES_REVISION`
by hand, which voids every stored unlock.

The console sends the line the user typed, trimmed, as a command with
Send or as a query with Query; Enter sends a line with a question mark as
a query and any other as a command. It refuses, and sends nothing, a line
with a line break, a line with a question mark sent with Send, whose
reply would be read as the next query's, and, with Send and with Query, a
line with the header `SYSTem:REMote` in any of its spellings, also as one
of several commands between `;` (`console_refusal` in
`src/devices/rigol_dm858/model.rs`). The proof follows every line that
left (see "Transport parameters"). The app never sends `SYSTem:REMote`,
`SYSTem:LOCal`, `SYSTem:ERRor?`, `*RST`, `*CLS` or anything of
`SYSTem:COMMunicate`, `LXI` or `MMEMory` on its own; all but
`SYSTem:REMote` can be typed into the console.

## Quirks and timing

- While a connection is open, the multimeter locks its keys and shows its
  remote icon. When the connection closes, the keys work again and the
  display shows "unlocked". At the bench on 2026-11-19, Local pressed at
  the multimeter while the app was connected freed the keys: the app
  stayed connected and went on reading, and the page followed a function
  and a range changed at the panel afterwards. At the bench on 2026-12-04
  the app's writes in remote kept the keys locked and gave no beep, and so
  did the lines of the console in remote. When the app quit while
  connected, the display showed "unlocked" and the keys were free, as when
  a connection closes, and a new start of the app connected again.
- At the bench on 2026-11-19, after Local the multimeter stayed local for
  the rest of that connection: polls did not lock the keys again, a write
  was taken and did not lock them, and both the panel and the script set
  it, a change at the panel showing in the next poll. No command took
  control back: `SYSTem:REMote`, which the programming guide does not
  have, is not known to firmware 00.01.00.00.22 and made it report
  `-295,"Invalid memory access; null pointer"`, then
  `-100,"Command error"`. `SYSTem:LOCal` was not tried. A new connection brought remote
  and the key lock back, which is what Remote does; the console refuses
  `SYSTem:REMote`. At the bench on 2026-12-04 the app's Remote did so:
  the display showed "unlocked" for a moment, then the remote icon and the
  key lock came back.
- `SYSTem:ERRor?` removes what it reads from the multimeter's error queue,
  so the app never sends it on its own and confirms a write by reading the
  setup back instead. Before the script of 2026-11-19 the queue held four
  `-108,"Parameter not allowed"`, whose origin is not known. Before the
  bench check of 2026-12-04 it held eight `-108,"Parameter not allowed"`,
  whose origin is not known either, and was read empty. The app left no
  error there: the queue, read by a script with the app closed or
  disconnected, was empty after one minute of the app connected without a
  click and after the app's connecting, polls, writes, console lines and
  Remote of the whole check.
- The display calls the rates Fast, Medium and Slow: the app's 0.4, 5 and
  20 power line cycles, picked as FAST, MEDIUM and SLOW on the page at the
  bench on 2026-12-04, and `VOLTage:DC:NPLC 0.4` from the console showed
  as Fast.
- `FUNCtion "<name>"` changed the function and kept that function's range
  setting; `CONFigure:<function>` without a range gave auto range.
- The multimeter beeps, as at a faulty remote command, at every query
  whose line feed arrives in a packet of its own. `TcpConnection::send` in
  `src/transport/tcp.rs` sends a query and its line feed in one write, so
  that they arrive together.
- `DATA:LAST?` sends the number in the unit of the display on the current
  range: 45 mV applied on the 100 mV range came as `4.51280214E+01 VDC`,
  and an app that took the number as volt showed 45 V. So each poll reads
  the range before and after the reading (see "Transport parameters").
- A frequency reading cannot be told apart by its reply: 100 Hz came as
  `9.99990526E+01 FREQ`, the display in Hz; 500 Hz as `4.99996500E-01`,
  1 kHz as `9.99995085E-01` and 100 kHz as `9.99993086E+01`, the display
  in kHz. `CONFigure?` answers only `FREQ`. `FETCh?` gave no answer within
  2 s in auto trigger, and Rigol's programming guide documents no query
  that only reads and gives the unit or a value in hertz. So a frequency
  is shown as sent, and its hover text says to read the unit, Hz or kHz,
  on the multimeter's display.
- The multimeter answers `9.90000000E+37` in three cases, and the reply
  does not say which: no reading yet after a change of function (seen for
  up to seven polls) or of the range (the first reading after the range
  was set on 2026-11-19), no reading while the range moves (seen in AC
  voltage between two values), and a value out of range (resistance and continuity
  with open leads, at every poll). So the page shows dashes for at most ten
  polls after a connect or a change of function, until the first value
  (`WAIT_POLLS` in `src/devices/rigol_dm858/model.rs`); after that, and at
  any later time, it shows OPEN in continuity and OVERLOAD in every other
  function.
- A reply that comes late can be taken for the next query's. After a
  query's deadline, `ScpiClient::query_text` in `src/protocol/scpi.rs`
  drops what arrives within its short wait of 100 ms, and nothing later. A
  reply that comes later still puts the connection one reply behind: each
  reading shown is the one of the poll before, which no reply can tell
  apart from a new one, until a reply has the form of another query's
  reply. A reading where the setup was asked, or a setup reply where a
  reading was asked, proves the replies out of step, and the connection
  closes at once with an error that says so and asks to connect again,
  whatever the count of failed polls; Connect opens a connection in step.
  The app opens no connection by itself. With `CONFigure?` before and
  after each reading, a late reading shows at the next poll, whose first
  `CONFigure?` reads it (`a_late_reply_ends_the_session_at_the_next_poll`
  in `src/devices/rigol_dm858/runtime.rs`); a late `CONFigure?` reply at
  the next poll too, whose `DATA:LAST?` then reads a setup reply. A late
  reply to a range switch or a rate fails the next poll, whose
  `CONFigure?` refuses it, and shows at the poll after. Any other reply the
  driver does not read stays an ordinary failed poll. A line of the
  console can get a reply of any form, and late, which these checks do not
  catch; so after every line that left, the proof asks `*IDN?` and reads
  until the connected multimeter's identity comes, dropping each line
  before it as a late reply, and without the identity in time the
  connection closes (see "Transport parameters";
  `a_late_console_reply_is_shown_as_late_and_dropped` and
  `a_console_query_without_a_reply_is_reported_and_the_next_poll_is_in_step`
  in `src/devices/rigol_dm858/runtime.rs`). At the bench on 2026-12-04,
  after Local, a `*IDN?` from the console and the proof's `*IDN?` after
  it gave no beep and left the keys free; in remote, `*IDN?` with Query
  showed its reply, and the console's lines with their proof gave no beep
  and left the keys locked.

## Limits

The app writes the function, the range and the rate only, each as one of
the lines under "Protocol", and so clamps nothing: a range leaves only as
one of its function's ranges in the table of factors, the ranges measured
at the bench, and a rate only as 0.4, 5 or 20 power line cycles. The
instrument's input limits are in Rigol's user guide (UGC11104-1110,
section 1.3).

## Not supported or not confirmed

- Whether hold and relative stay on at the multimeter after a write: at
  the bench on 2026-12-04 a range was picked on the page while hold was
  on, and a function while relative was on, and the display and the page
  showed nothing unusual, but whether hold and relative were still on
  afterwards was not recorded.
- Typed controls for relative, the second reading, the multimeter's own
  statistics and limits, dB and dBm, trigger and sample count, the
  screenshot, saved states and the beeper: none. Each can be reached
  through the console.
- A range control for frequency and continuity: the driver reads no
  range there, so a range written there could not be read back.
- A Local button: Local is pressed at the multimeter.
- Which side has control, the app or the panel: the page does not show
  it, and no reply that says it is known.
- USB: the app reaches the multimeter over LAN only.
- 4-wire resistance, diode, period and temperature: not seen at the
  instrument; a reading in one of them is shown as sent.
- What `DATA:LAST?` answers in hold and with relative on.
- `SYSTem:LOCal`: not tried (see "Quirks and timing").
- The origin of the `-108,"Parameter not allowed"` in the error queue,
  four before the script of 2026-11-19 and eight before the bench check
  of 2026-12-04: not known (see "Quirks and timing").
- The unit of a frequency reading: Hz or kHz, as the display shows it, and
  no reply says which. The value is shown as sent.
- A reading on a range not in the table of "Protocol": shown as sent.
- Local mode while the app is connected: the keys pressed for it are
  recorded only as "Local" (the user guide gives Shift, then Single).
- The DM858E: not seen.

## Sources and licenses

- DM858 Series Programming Guide (Rigol, PGC11101-1110), sections
  3.10.13, 3.11.1, 3.13.4 and 3.17, and the DM858 User Guide (Rigol,
  UGC11104-1110), both from
  `https://www.rigol.com/intl/products/multimeter/DM858.html`: the
  queries, the reply format and the input limits. License: all rights
  reserved by Rigol; nothing is copied (read 2026-11-16).
- Bytes captured from one DM858 on 2026-11-17: the tokens, the value for
  no value, the port, the lock of the keys and the polls after a change
  of function.
- Bytes captured from the same DM858 on 2026-11-18, with known sources:
  the unit of the number on each range, the frequency replies, the range
  that `CONFigure?` answers on auto range and the 50 MOhm range.
- Lines sent to the same DM858 by a script on 2026-11-19, and its
  replies: the writes it took, Local and a new connection, the reply to
  `SYSTem:REMote` and the error queue.
- The app, version 0.12.0, at the same DM858 on 2026-12-04, and its error
  queue read by a script before and after: the writes it took, every
  fixed range of the page's lists, Remote, the console and the proof
  after Local and in remote, the app quit while connected, and the
  display's names of the rates.
