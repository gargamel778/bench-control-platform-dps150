# FNIRSI IPS3608

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| FNIRSI | IPS3608 | power supply | `verified` | USB CDC serial, FNIRSI binary protocol |

Bench power supply over USB CDC with FNIRSI's binary protocol, the one of
the DPS-150. The driver is `FnirsiIps3608` in
`src/devices/fnirsi/driver.rs`; it uses the frame codec
`src/protocol/fnirsi.rs` on a serial port from `src/transport/serial.rs`.
`src/devices/fnirsi/supply.rs` implements the supply contract
`SupplyDriver` of `src/kinds/supply/` on the driver itself, both reads
with the state dump; the supply worker shared by both supplies
(`src/kinds/supply/worker.rs`) drives it. How the page works is in the
[manual](../manual/supplies.md).

## Status

`verified`: the maintainer runs this instrument with the app.

## What was tested

| Item | Value |
|---|---|
| Hardware revision | not recorded |
| Firmware | not recorded |
| Operating system | macOS, version 26.7.3 at the time of writing (2026-11-14); earlier runs may have used an earlier version |
| Hardware tests | `hardware_round_trip` in `src/devices/fnirsi/driver.rs`, ignored by default; how to run it is in the [manual](../manual/README.md#hardware-tests) |

Hardware revision and firmware are not recorded yet; the maintainer adds
them later.

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | USB CDC serial port | `src/devices/fnirsi/driver.rs` |
| USB ID | `2E3C:5740`, the Artery AT32 CDC bridge in the IPS3608 (shared with the DPS-150); a port scan detects the supply by it and prefers the `/dev/cu.*` port that macOS lists next to `/dev/tty.*` | `INFO` in `src/devices/fnirsi/supply.rs`, `scan` in `src/kinds/supply/worker.rs` |
| Line | 9600 baud, 8N1; CDC ignores the rate, 9600 matches the vendor software | `BAUD` in `src/devices/fnirsi/driver.rs`, `open_port` in `src/transport/serial.rs` |
| Reads | in slices of at most 20 ms | `READ_SLICE` in `src/devices/fnirsi/driver.rs` |
| Reply timeout | 1000 ms by default (200 to 5000 ms on the page; a value outside loads as the nearer bound) | `INFO.connection` in `src/devices/fnirsi/supply.rs` |
| Session | opened on connect, then 100 ms pause and a read of the model name; a model that does not start with `IPS`, such as a DPS-150's on the same USB ID, ends the connect with an error that names it, and the session is closed again | `open_session` in `src/devices/fnirsi/driver.rs`, `is_ips3608` in `src/devices/fnirsi/model.rs` |
| Polling | the state dump of register `0xFF` after 500 ms without a command while connected, by the shared supply worker | `src/kinds/supply/worker.rs` |
| Writes | 50 ms pause after each write | `WRITE_GAP` in `src/devices/fnirsi/driver.rs` |
| End | the session is closed on disconnect, after the third failed poll in a row, before a new connect and when the worker stops | `Drop` in `src/devices/fnirsi/driver.rs`, `src/kinds/supply/worker.rs` |

## Protocol

Frames (`src/protocol/fnirsi.rs`): header, type, register, length, data,
checksum. The host sends header `0xF1`, the supply answers with `0xF0`.
Types: `0xA1` read, `0xB1` write, `0xC1` session. The checksum is the
8-bit sum of register, length and every data byte. Values are
little-endian IEEE-754 float32 in engineering units (V, A, W, degrees
Celsius); the output state is one byte.

| Frame | Bytes |
|---|---|
| open the session | `F1 C1 00 01 01 02` |
| close the session | `F1 C1 00 01 00 01` |
| read register `0xFF` (a read carries one zero byte) | `F1 A1 FF 01 00 00` |
| output on | `F1 B1 DB 01 01 DD` |
| set 12.0 V | `F1 B1 C1 04 00 00 40 41 46` |

Registers the driver uses (`src/devices/fnirsi/driver.rs`):

| Register | Meaning | Access |
|---|---|---|
| `0xC1`, `0xC2` | voltage, current setpoint | write float32 |
| `0xC5` + 2 per slot | memory presets M1 to M6: voltage, then current in the next register | write float32 |
| `0xD1`, `0xD2`, `0xD3` | OVP, OCP, OPP | write float32 |
| `0xDB` | output on or off | write byte |
| `0xDE` | model name | read, at session open |
| `0xFF` | full state dump | read |

The state dump (`src/devices/fnirsi/model.rs`), byte offsets into its
data; float32 unless marked as a byte:

| Offset | Field | Offset | Field |
|---|---|---|---|
| 0 | input voltage (the internal rail, 48 V on the IPS3608) | 88, 92 | OTP, LVP |
| 4, 8 | voltage, current setpoint | 96, 97 | brightness, volume (byte) |
| 12, 16, 20 | output voltage, current, power | 98 | metering on or off (byte) |
| 24 | temperature | 99, 103 | capacity Ah, energy Wh |
| 28 + 8 per slot | presets M1 to M6, voltage then current | 107 | output on or off (byte) |
| 76, 80, 84 | OVP, OCP, OPP | 108, 109 | protection code, regulation mode (byte) |
| | | 111, 115 | maximum voltage, maximum current |

The dump was 139 bytes on the firmware seen so far; one shorter than 119
bytes is refused. Protection codes as decoded: 0 OK, 1 OVP, 2 OCP, 3 OPP,
4 OTP, 5 LVP, 6 REP, others as "code N". Regulation mode: 0 CC, 1 CV,
others as "mode N".

A recall reads the preset and the current setpoint from the state dump and
writes the preset as the voltage and current setpoints: the current first
when the preset's is below the current setpoint, else the voltage first.

## Quirks and timing

- The front panel: other IPS3608 tools report that it stays locked until
  the session is closed (comment in the driver), so the app closes the
  session whenever the connection ends. At the bench on 2026-11-19 the
  front panel did nothing while the app was connected, and Disconnect
  gave it back.
- Once the session is open, the supply pushes telemetry frames on its own,
  about every 550 ms. The driver skips them and waits for the reply to its
  own read; replies arrive between them.
- A frame with a bad checksum is dropped; the parser picks up again at
  the next header byte.
- Writes are not acknowledged: after each, the driver waits 50 ms (other
  IPS3608 tools use 50 to 100 ms), and the shared supply worker reads the
  state dump back, so the page shows any clamping by the supply; a command
  restarts the 500 ms wait for the next poll.
- The factory OPP setting is 295.2 W, 36 V x 8.2 A.
- A failed poll is logged and the page dims the readings of the last good
  poll; the third failed poll in a row ends the connection with an error.
  After a read that failed, the driver drops the bytes the port holds and
  what its parser kept before its next request, so a reply that came after
  its deadline is not taken for the next one.

## Limits

| Limit | Value | In the code |
|---|---|---|
| Voltage | 36 V for the setpoint, OVP and presets | `VOLTAGE_LIMIT` in `src/devices/fnirsi/driver.rs` |
| Current | 8.2 A for the setpoint, OCP and presets | `CURRENT_LIMIT` in `src/devices/fnirsi/driver.rs` |
| Power | 295.2 W (36 V x 8.2 A) for OPP | `set_opp` in `src/devices/fnirsi/driver.rs` |
| Presets | 6 slots, M1 to M6 | `PRESET_COUNT` in `src/devices/fnirsi/model.rs` |

A negative or non-finite value is refused; a larger one is clamped to the
limit. The page's fields go up to the maximum voltage and current the
supply reports in its state dump, and never above the driver's limits
(`limits` in `src/devices/fnirsi/supply.rs`).

## Not supported or not confirmed

- The CC/CV and protection codes follow the DPS-150 mapping; only the idle
  values (CV, no trip) have been observed on hardware.
- OTP, LVP, brightness, volume and metering are read from the state dump,
  not set by the app.
- The pushed telemetry frames are not used.
- The length of the state dump on other firmware: only 139 bytes were
  seen.

## Sources and licenses

- FNIRSI's DPS-150 protocol: the IPS3608 shares its frame format. Where
  the driver's knowledge of the DPS-150 protocol came from, besides the
  vendor software capture below: not recorded. License: not determined.
- FNIRSI's vendor software: the frame that sets 12.0 V was captured from
  it (test `encodes_known_frames` in `src/protocol/fnirsi.rs`), and the
  baud rate matches it. License: not determined.
- A state dump captured from an IPS3608: the test fixture `SAMPLE_DUMP`
  in `src/devices/fnirsi/model.rs`.
- Other IPS3608 tools, named in comments for the locked front panel and
  the write pause: which ones is not recorded.
