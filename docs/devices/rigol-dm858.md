# Rigol DM858

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| Rigol | DM858 | bench multimeter | `experimental` | LAN, SCPI over TCP |

Bench multimeter over LAN with SCPI, the first instrument of the kind
multimeter. The app only reads from it. Its instrument is
`MultimeterInstrument` in `src/ui/console/multimeter/instrument.rs`, next
to its page; the functions and the readings as the multimeter sends them
are in `src/devices/rigol_dm858/model.rs`. The driver and the worker that
talk to the multimeter are not written yet: until they are, Connect
reaches nothing.

## Status

`experimental`: written from Rigol's programming guide and from replies
captured from one DM858 with firmware 00.01.00.00.22; nobody has confirmed
the page of the app against the instrument. The app only reads.

## What was tested

| Item | Value |
|---|---|
| Hardware revision | not recorded |
| Firmware | 00.01.00.00.22 |
| Hardware tests | none |

The app has not been tried on the instrument. A script sent queries to one
DM858 on 2026-11-17, and the tokens and values on this page come from its
replies; `every_token_names_its_function_captured_from_dm858` in
`src/devices/rigol_dm858/model.rs` checks the tokens. The tests built from
the captured replies come with the driver.

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | LAN, a raw TCP socket to the host of the settings | `Config` in `src/devices/rigol_dm858/model.rs` |
| Port | 5025 by default; port 5555 is closed on the instrument | `DEFAULT_PORT` in `src/devices/rigol_dm858/model.rs` |
| Framing | a line feed after each query and after each reply | the driver, not written yet |
| Reply deadline | 1000 ms by default, 200 to 5000 ms; a value outside is brought to the nearer end | `DEFAULT_TIMEOUT_MS`, `TIMEOUT_MS_MIN`, `TIMEOUT_MS_MAX` in `src/devices/rigol_dm858/model.rs` |

Host, port and reply deadline are kept in the settings table
`[devices.rigol-dm858]` under `host`, `port` and `timeout_ms`.

## Protocol

`DATA:LAST?` asks for the last reading. The multimeter answers with a
number in exponent notation and the token of its function, for example
`7.50817322E+01 VDC`: 75.0817322 V of DC voltage. `9.90000000E+37` stands
for no value (`NO_VALUE`). The tokens seen at the instrument, with what
the app shows for them (`Function` in `src/devices/rigol_dm858/model.rs`):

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

A reading with a token the app does not know is shown as sent. A reading
without a value, `9.90000000E+37`, shows as dashes for up to ten replies
after a connect or a change of function (`WAIT_POLLS` in
`src/devices/rigol_dm858/model.rs`), then as OVERLOAD, or as OPEN in
continuity.

## Quirks and timing

- While a connection is open, the multimeter locks its keys and shows its
  remote icon. When the connection closes, the keys work again and the
  display shows "unlocked".
- After a change of function the multimeter answers `9.90000000E+37` for
  up to seven polls.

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
