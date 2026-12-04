# Rigol DHO924S

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| Rigol | DHO924S | oscilloscope | `verified` | LAN, SCPI over TCP |

Oscilloscope over LAN with SCPI. The driver is `Dho900` in
`src/devices/rigol/driver.rs`, named after the DHO900 series; it uses the
SCPI client `src/protocol/scpi.rs` on the TCP transport
`src/transport/tcp.rs`. How the page works is in the
[manual](../manual/oscilloscope.md).

## Status

`verified`: the maintainer runs this instrument with the app.

## What was tested

| Item | Value |
|---|---|
| Hardware revision | not recorded |
| Firmware | 00.01.05, the firmware of its reply to `*IDN?` as the app showed it on 2026-11-15, 2026-11-16 and 2026-11-19; the comment in `src/devices/rigol/runtime.rs:9` says "tested on DHO924S, FW 00.01.02" (commit `bf28945`, 2026-04-03) |
| Operating system | macOS, version 26.7.3 at the time of writing (2026-11-14); earlier runs may have used an earlier version |
| Hardware tests | none in the code |

The hardware revision is not recorded yet; the maintainer adds it later.

Measurements against the scope's own Result panel, on 2026-11-19: the
scope's generator as source (square, 1 kHz) on CH1, 500 mV/div, probe 1x;
the panel seen through the scope's web control page next to the app, in
two screenshots a few minutes apart. The app then printed the number as
sent, with two decimals:

| Item | Result panel | App, number as sent |
|---|---|---|
| +Duty | 50.0 % (both screenshots) | 0.50 |
| Preshoot | 1.0 % | 0.01 |
| Overshoot | 1.2 % | 0.01 |
| -Duty | not on the panel | 0.50 |
| Vpp | 3.0368 V | 3.046 V, moments apart |
| VRMS | 2.0974 V | 2.098 V, moments apart |

So +Duty, Preshoot and Overshoot are a ratio, Preshoot and Overshoot only
to the one digit the two decimals left; the app now shows them times 100
(see the protocol below). Vpp and VRMS agreed with the panel in volts at
probe 1x.

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | TCP over LAN; host or IP address entered by hand on the page | `src/ui/console/scope/instrument/mod.rs` (`connect`) |
| Port | 5555 by default, changeable on the page | `src/core/settings.rs` |
| Timeout | 3000 ms by default (100 to 20000 ms on the page), for connect, write and each reply line as a whole | `src/core/settings.rs`, `src/transport/tcp.rs` |
| Longer timeouts | 20 s for a screenshot, 10 s for waveform data | `src/devices/rigol/driver.rs` |
| Framing | each command ends with a newline (added when missing); a reply is one line of at most 64 KiB (`MAX_LINE`), or an IEEE 488.2 binary block `#<digits><length><data>` of at most 8 MiB for a screenshot and 64000 bytes for waveform data (`MAX_SCREENSHOT_BYTES`, `MAX_WAVEFORM_BYTES`); a longer one is an error before it is read | `src/transport/tcp.rs`, `src/protocol/scpi.rs`, `src/devices/rigol/driver.rs` |
| Connections | one connection per status query, 5 ms between them; one connection for a waveform fetch of all its channels; one per command | `src/devices/rigol/runtime.rs` |
| Status polling | while connected, a full status read after 1 s without a command; a stream of commands, such as live waveforms, puts it off, so during Live the measurements, the run state, the trigger values and the settings in the header do not update. A read stops and fails at the first query whose connection does not open, and at its first query when that gets no reply within the timeout; it also fails when no query got a reply. Three failed reads in a row end the session with an error, until the next Connect; during Live no status read runs, so a scope that goes away shows as failed waveform fetches, and the session ends only once Live is off and three reads have failed | `src/devices/rigol/runtime.rs` (`POLL_INTERVAL`, `FAILED_POLLS`) |
| Live waveforms | 2, 4, 8, 12 or 20 fetches per second (4 by default; another value in the settings file becomes 4), only while the oscilloscope page is shown with its Live switch on, never two at once | `src/ui/console/scope/instrument/mod.rs` (`handle_waveform_auto_refresh`), `src/core/settings.rs` |

## Protocol

Commands the driver sends (`src/devices/rigol/driver.rs`):

- Identity: `*IDN?` on connect; the reply gives maker, model, serial
  number and firmware. A model that does not start with `DHO9` ends the
  connect with an error that names it, before any other command.
- Acquisition: `:RUN`, `:STOP`, `:SINGle`, `:TFORce`, `:AUToset`;
  `:TRIGger:STATus?` for the run state; `:ACQuire:TYPE`, `:ACQuire:MDEPth`
  and `:ACQuire:AVERages` (query and set); `:ACQuire:SRATe?`.
- Timebase: `:TIMebase:MAIN:SCALe`, `:TIMebase:MAIN:OFFSet` (query and set).
- Channels 1 to 4: `:CHANnel<n>:DISPlay`, `:SCALe`, `:OFFSet`, `:COUPling`,
  `:BWLimit`, `:INVert` (query and set), `:PROBe?` (query only).
- Edge trigger: `:TRIGger:EDGe:SOURce`, `:TRIGger:EDGe:LEVel`,
  `:TRIGger:EDGe:SLOPe`, `:TRIGger:SWEep` (query and set).
- Measurements: `:MEASure:ITEM? <item>,CHANnel<n>` for 30 items, from
  `FREQuency` to `MPARea` (`MeasurementKind::scpi_name` in
  `src/devices/rigol/model.rs`). The scope answers `PDUTy` (+Duty),
  `NDUTy` (-Duty), `OVERshoot` and `PREShoot` as a ratio, 0.5 for a duty
  of 50 %; the driver multiplies these four by 100 and the page shows them
  in percent (`MeasurementKind::is_answered_as_ratio`). A reply the scope
  marks as no value stays as sent and shows as `--`.
- Screenshot: `:DISPlay:DATA? PNG`, a binary block.
- Waveform: `:WAVeform:SOURce CHANnel<n>` and `:WAVeform:PREamble?` (ten
  comma-separated fields: format, type, points, count, x increment, x
  origin, x reference, y increment, y origin, y reference); then
  `:WAVeform:SOURce CHANnel<n>`, `:WAVeform:MODE NORMal`,
  `:WAVeform:FORMat BYTE`, `:WAVeform:STARt 1`, `:WAVeform:STOP 1000` and
  `:WAVeform:DATA?`, a binary block with one byte per point. Point `i`
  is at time `x_origin + i * x_increment` and voltage
  `(byte - y_origin - y_reference) * y_increment`.
- The SCPI console of the page sends a command or a query as typed, one
  line at a time, and only while the scope is connected.

Values the driver sends: numbers in exponent notation with 12 decimals;
coupling `DC`, `AC`, `GND`; sweep `AUTO`, `NORMal`, `SINGle`; slope
`POSitive`, `NEGative`, `RFALl`; bandwidth limit `OFF`, `20M`; memory depth
`AUTO`, `1000`, `10000`, `100000`, `1000000`, `10000000`, `25000000`,
`50000000`; acquire type `NORMal`, `AVERages`, `PEAK`, `ULTRa`. Replies
are read in the short and the long form (`NORM` and `NORMAL`).

## Quirks and timing

- One query per connection: on the DHO924S with firmware 00.01.02, a
  second query on the same TCP connection gets no answer. Commands without
  a reply between two queries do work (comment in
  `src/devices/rigol/runtime.rs`). So each field of the status is read on a
  connection of its own, and a waveform fetch, whose setup commands sit
  between its queries, shares one connection. Whether firmware 00.01.05
  still needs this is not recorded; the app keeps the rule.
- 5 ms before each of these connections (`INTER_QUERY_DELAY`): the pause
  keeps the firmware from leaking replies across the quickly opened and
  closed connections ("response scrambling").
- A channel that `:CHANnel<n>:DISPlay?` reports off skips its six other
  queries, which roughly halves the status read with two channels on.
- A status read takes one connection per query, so it lasts longer than
  the 5 ms pauses alone; the next read runs after 1 s without a command,
  and a command sent during a read is taken when it ends. A scope that is
  gone costs one connect timeout per read, one that takes the connection
  and stays silent one reply timeout per read.
- Every set command opens its own connection and, while the scope is
  connected, is followed by a full status read. After a disconnect, a
  failed connect or the end of a session, the worker forgets the address
  and answers every command that would reach the scope with "Rigol is not
  connected".
- After a read timeout the client reads and discards whatever still
  arrives for 100 ms.
- `:WAVeform:POINts?` only echoes `STOP - STARt + 1`, so the driver does
  not size the read with it and always asks for the 1000 points of the
  screen record; the scope rejects a larger `STOP` in `NORMal` mode.
- The waveform CSV export sends `:STOP`, reads the waveform, writes the
  file and sends `:RUN` again, also when the export failed.
- The memory depth comes back in exponent notation, for example
  `1.000E+6`.
- The run state replies `RUN`, `WAIT` and `TD` all count as running.
- On 2026-11-19 a build whose status read was due one second after the
  end of the read before, whatever commands came, so also between live
  waveform fetches, ran against the scope for the first time, and the
  scope crashed in that session. The cause was not established; the
  scope's web control page was open in a browser at the same time.
  The worker went back to reading the status only after a second without
  a command. A change to that timing is tried at the scope with its owner
  first.

## Limits

| Limit | Value | In the code |
|---|---|---|
| V/div | 500 uV/div to 10 V/div at a 1x probe, both ends times the probe ratio; the page steps 1-2-5 within it | `MIN_VOLTS_PER_DIV`, `MAX_VOLTS_PER_DIV` in `src/devices/rigol/model.rs` |
| s/div | 1 ns/div to 1000 s/div; a step outside the scope's real range is rejected by the scope, and the readback keeps the old value | `MIN_SECONDS_PER_DIV`, `MAX_SECONDS_PER_DIV` in `src/devices/rigol/model.rs` |
| Channels | 1 to 4 | `validate_channel` in `src/devices/rigol/driver.rs` |
| Averages | a power of two from 2 to 65536 | `set_averages` in `src/devices/rigol/driver.rs` |
| Memory depth | Auto, 1k, 10k, 100k, 1M, 10M, 25M, 50M | `memory_depth_to_scpi` in `src/devices/rigol/driver.rs` |
| Waveform | 1000 points per channel, the screen record | `SCREEN_WAVEFORM_POINTS` in `src/devices/rigol/driver.rs` |

## Not supported or not confirmed

- No discovery: the host or IP address is entered by hand.
- LAN only: the SCPI client works over TCP only; there is no USB
  (USBTMC) path.
- The status refresh is read-heavy and reconnects for each operation, by
  design (see the quirks above).
- Trigger: only the edge trigger.
- Acquire type: high resolution is read when the scope reports it, but
  cannot be set.
- Bandwidth limit: only off and 20 MHz; another reply is read as unknown.
- Waveforms: the screen record only (`NORMal`, 1000 points), not the
  acquisition memory.
- Ratio items: only one duty, 50 %, was compared against the Result
  panel, and the bytes of the replies were not captured, so the form of
  the reply is not known. -Duty was not on the panel: it is taken as a
  ratio because its reply read 0.50 for a signal whose +Duty the panel
  gave as 50.0 %, a derivation, not a reading.

## Sources and licenses

- DHO800/DHO900 programming guide (Rigol): the SCPI commands; comments in
  `src/devices/rigol/model.rs` cite it as "the PDF" for the `VAVG` item
  name and the waveform voltage formula. License: not determined.
- DHO900 datasheet (Rigol): the V/div range (comment at
  `MIN_VOLTS_PER_DIV`). License: not determined.
- Runs on the DHO924S with firmware 00.01.02: the one-query-per-connection
  rule and the 5 ms pause (comments in `src/devices/rigol/runtime.rs`).
