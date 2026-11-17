# Rigol DM858

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| Rigol | DM858 | bench multimeter | `experimental` | LAN, SCPI over TCP |

Bench multimeter over LAN with SCPI, the first instrument of the kind
multimeter. The app only reads from it. Its instrument is
`MultimeterInstrument` in `src/ui/console/multimeter/instrument.rs`, next
to its page; the functions and the readings as the multimeter sends them
are in `src/devices/rigol_dm858/model.rs`. The driver, `RigolDm858` in
`src/devices/rigol_dm858/driver.rs`, sends the queries and reads the
replies. The worker in `src/devices/rigol_dm858/runtime.rs` runs the
driver on a thread of its own: it holds one connection from Connect to
Disconnect and polls the multimeter over it twice a second. The
[manual](../manual/multimeter.md) describes its page.

## Status

`experimental`: written from Rigol's programming guide and from replies
captured from one DM858 with firmware 00.01.00.00.22; nobody has confirmed
the page of the app against the instrument. The app only reads.

## What was tested

| Item | Value |
|---|---|
| Hardware revision | not recorded |
| Firmware | 00.01.00.00.22 |
| Hardware tests | `dm858_hardware_reads` in `src/devices/rigol_dm858/driver.rs`, read-only and ignored by default; it locks the multimeter's keys while it runs; how to run it is in the [manual](../manual/README.md#hardware-tests) |

The app has not been tried on the instrument. A script sent queries to one
DM858 on 2026-11-17, and the tokens and values on this page come from its
replies. These tests are built from them:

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
  as the instrument did;
- `the_worker_sends_the_pinned_queries` in
  `src/devices/rigol_dm858/runtime.rs`: the worker over one connection to
  the fake multimeter, which serves readings of the bench and a made-up
  token at the end. It pins every line the worker sends, with the setup
  read at the first poll, after ten polls and at each new token, and each
  line is one of `QUERIES`;
- `a_command_and_the_newline_it_gets_leave_in_one_write` in
  `src/transport/tcp.rs`: a query and its line feed leave in one write. A
  read-only script showed at one DM858 that the multimeter beeps at each
  `DATA:LAST?` whose line feed comes in a write of its own, and at no
  `DATA:LAST?` or `CONFigure?` whose line feed comes in the same write.

`dm858_hardware_reads` has not been run yet.

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | LAN, a raw TCP socket to the host of the settings | `Config` in `src/devices/rigol_dm858/model.rs` |
| Port | 5025 by default; port 5555 is closed on the instrument | `DEFAULT_PORT` in `src/devices/rigol_dm858/model.rs` |
| Framing | a line feed after each query and after each reply | `TcpConnection` in `src/transport/tcp.rs`, under `ScpiClient` in `src/protocol/scpi.rs`, which `RigolDm858` in `src/devices/rigol_dm858/driver.rs` holds |
| Reply deadline | 1000 ms by default, 200 to 5000 ms; a value outside is brought to the nearer end; it also bounds the connect | `DEFAULT_TIMEOUT_MS`, `TIMEOUT_MS_MIN`, `TIMEOUT_MS_MAX` and `Config::timeout` in `src/devices/rigol_dm858/model.rs`; the bounds applied in `load_settings` of `MultimeterInstrument` |
| Connect | one connection from Connect to Disconnect; it asks `*IDN?` first, and a model that does not start with `DM858` ends the connect as an error that names it; a second Connect closes the connection before it opens the next | `Command::Connect` in `src/devices/rigol_dm858/runtime.rs` |
| Polling | `DATA:LAST?` every 500 ms, counted from the start of the poll before; the first poll follows the identity at once | `POLL_INTERVAL` in `src/devices/rigol_dm858/runtime.rs` |
| Setup | `CONFigure?` and the queries it calls for, read with the first poll, when the token of the reading changes, and when ten polls have passed since the setup was last asked for, also when that read failed. A failed setup read is a failed poll; after one at the first poll or a change of function the page shows the function without range and rate until the next setup read, after one at the tenth poll the range and rate read before. A reading where the setup was asked closes the connection at once (see "Quirks and timing") | `SETUP_EVERY` in `src/devices/rigol_dm858/runtime.rs` |
| Failed polls | a poll whose query gets no reply in time, or a reply the driver does not read, fails, and the page greys the last reading; a poll without an error starts the count anew; the third failed poll in a row closes the connection with its error, and only the next Connect opens one again. A reply in the form of another query's reply closes the connection at once (`Error::OutOfStep` in `src/devices/rigol_dm858/driver.rs`) | `FAILED_POLLS` in `src/devices/rigol_dm858/runtime.rs` |
| Writes | none: the worker takes only Connect, Disconnect and Shutdown, and sends only the texts of `QUERIES` | `Command` in `src/devices/rigol_dm858/runtime.rs` |

Host, port and reply deadline are kept in the settings table
`[devices.rigol-dm858]` under `host`, `port` and `timeout_ms`.

## Protocol

The app sends the multimeter twelve queries and nothing else. Each only
reads; none changes a setting. They are the list `QUERIES` in
`src/devices/rigol_dm858/driver.rs`, which a test pins, and `RigolDm858`
sends them through one method that refuses any other text: it stops the
worker with a panic before such a text is sent.

| Query | The reply, and what the app makes of it | In the code |
|---|---|---|
| `*IDN?` | maker, model, serial number and firmware, separated by commas: `Rigol Technologies,DM858,DM8A000000000,00.01.00.00.22`; a model that does not start with `DM858` is an error that names it | `RigolDm858::identify`, `QUERIES` |
| `DATA:LAST?` | the last reading: a number and the token of its function, `7.50817322E+01 VDC`. The number is taken only in the multimeter's form, a mantissa with a decimal point and an exponent after `E` (`7.50817322E+01`, `9.9E37`); anything else, `75`, `1e5`, a number that is not finite (`NAN`, `INF`) and the tail of a reply split across its deadline (`0817322E+01`) included, is an error with the reply as received. A reply in the form of a setup reply closes the connection (see "Quirks and timing") | `RigolDm858::read`, `QUERIES` |
| `CONFigure?` | the function's word, then its range and its resolution, separated by commas: `VOLT 1.00000000E-01,1.00000000E-06`; the table below. A reading in its place closes the connection (see "Quirks and timing") | `RigolDm858::setup`, `QUERIES` |
| `VOLTage:DC:RANGe:AUTO?`, `VOLTage:AC:RANGe:AUTO?`, `CURRent:DC:RANGe:AUTO?`, `CURRent:AC:RANGe:AUTO?`, `RESistance:RANGe:AUTO?`, `CAPacitance:RANGe:AUTO?` | `1` when the multimeter picks the range itself, `0` for a fixed range; a reading in its place closes the connection, any other reply is an error | `RigolDm858::setup`, `QUERIES` |
| `VOLTage:DC:NPLC?`, `CURRent:DC:NPLC?`, `RESistance:NPLC?` | the integration time in power line cycles, `2.00000000E+01`; a reading in its place closes the connection, any other reply that is no finite number is an error | `RigolDm858::setup`, `QUERIES` |

`CONFigure?` is asked for the setup, and its first word decides which of
the other setup queries follow, in the order of the table:

| `CONFigure?` answered | Function | Range | Then asked |
|---|---|---|---|
| `VOLT 1.00000000E-01,1.00000000E-06` | DC voltage | 100 mV | `VOLTage:DC:RANGe:AUTO?`, `VOLTage:DC:NPLC?` |
| `VOLT:AC 1.00000000E-01,1.00000000E-06` | AC voltage | 100 mV | `VOLTage:AC:RANGe:AUTO?` |
| `CURR 1.00000000E-04,1.00000000E-09` | DC current | 100 uA | `CURRent:DC:RANGe:AUTO?`, `CURRent:DC:NPLC?` |
| `CURR:AC 1.00000000E-04,1.00000000E-09` | AC current | 100 uA | `CURRent:AC:RANGe:AUTO?` |
| `RES 1.00000000E+08,1.00000000E+03` | 2-wire resistance | 100 MOhm | `RESistance:RANGe:AUTO?`, `RESistance:NPLC?` |
| `CONT` | continuity | none | nothing |
| `CAP 1.00000000E-06` | capacitance | 1 uF | `CAPacitance:RANGe:AUTO?` |
| `FREQ` | frequency | none | nothing |

The range is the first number, in volt, ampere, ohm or farad; the second
number, the resolution, is not shown. Another first word, such as one of
a function not seen at the instrument, gives no setup, and nothing more is
asked. A reply whose first word does not start with a letter is an error.

`DATA:LAST?` asks for the last reading. The multimeter answers with a
number in exponent notation and the token of its function, for example
`7.50817322E+01 VDC`: 75.0817322 V of DC voltage. `9.90000000E+37` stands
for no value (`NO_VALUE`); the programming guide's shorter `9.9E37` is
read as the same. The tokens seen at the instrument, with what the app
shows for them (`Function` in `src/devices/rigol_dm858/model.rs`):

| Token | Function | In the tab | Units |
|---|---|---|---|
| `VDC` | DC voltage | DCV | mV, V |
| `VAC` | AC voltage | ACV | mV, V |
| `ADC` | DC current | DCI | uA, mA, A |
| `AAC` | AC current | ACI | uA, mA, A |
| `OHMS` | 2-wire resistance | R 2W | Ohm, kOhm, MOhm |
| `CONT` | continuity | CONT | Ohm |
| `CAP` | capacitance | CAP | none: the value is shown as sent |
| `FREQ` | frequency | FREQ | Hz, kHz, MHz |

A reading with a token the app does not know is shown as sent. What the
page shows for a reading without a value is under "Quirks and timing".

## Quirks and timing

- While a connection is open, the multimeter locks its keys and shows its
  remote icon. When the connection closes, the keys work again and the
  display shows "unlocked".
- The multimeter beeps, as at a faulty remote command, at every query
  whose line feed arrives in a packet of its own. `TcpConnection::send` in
  `src/transport/tcp.rs` sends a query and its line feed in one write, so
  that they arrive together.
- The multimeter answers `9.90000000E+37` in three cases, and the reply
  does not say which: no reading yet after a change of function (seen for
  up to seven polls), no reading while the range moves (seen in AC voltage
  between two values), and a value out of range (resistance and continuity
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
  The app opens no connection by itself. With the setup read every ten
  polls, that is within ten polls, about five seconds
  (`a_late_reply_ends_the_session_at_the_next_setup_read` in
  `src/devices/rigol_dm858/runtime.rs`). Any other reply the driver does
  not read stays an ordinary failed poll.

## Limits

The app writes nothing to the multimeter, so it has no limit of its own to
keep. The instrument's input limits are in Rigol's user guide
(UGC11104-1110, section 1.3).

## Not supported or not confirmed

- Every write: no control of the app changes the multimeter.
- USB: the app reaches the multimeter over LAN only.
- The second reading.
- 4-wire resistance, diode, period and temperature: not seen at the
  instrument; a reading in one of them is shown as sent.
- What `DATA:LAST?` answers in hold and with relative on.
- The scale of the capacitance value: on the 1 nF range with open leads
  the multimeter answered `1.60763339E-01 CAP`. The value is shown as sent.
- Whether `CONFigure?` follows the range that auto range chose in DC
  voltage.
- The largest resistance range: on auto range with open leads the
  multimeter answered the range `1.00000000E+08` (100 MOhm), where Rigol's
  documents give 50 MOhm as the largest. The sources disagree, and the app
  keeps no range of its own: the range chip shows `AUTO` on auto range and
  a fixed range as the multimeter answers it.
- Whether Shift, then Single, which the user guide gives for local mode,
  frees the keys while the app is connected: not tried.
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
