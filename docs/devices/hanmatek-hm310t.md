# Hanmatek HM310T

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| Hanmatek | HM310T | power supply | `verified` | USB serial, Modbus RTU |

Bench power supply over a USB serial port with Modbus RTU. It runs from its
profile `profiles/hanmatek-hm310t.toml`, which names its registers, scales
and limits; the build checks the file. The profile engine
(`ProfileSupply` in `src/kinds/supply/profile/engine.rs`) runs it over the
Modbus client `src/protocol/modbus.rs` on the serial transport
`src/transport/serial.rs`, behind the supply contract `SupplyDriver`, with
the model, comm address, buzzer and presets of the last full read; the
supply worker shared by all supplies (`src/kinds/supply/worker.rs`) drives
it. How the page works is in the [manual](../manual/supplies.md).

## Status

`verified`: the project's owner runs this instrument with the app.

## What was tested

| Item | Value |
|---|---|
| Hardware revision | not recorded |
| Firmware | not recorded |
| Operating system | macOS, version 26.7.3 at the time of writing (2026-11-14); earlier runs may have used an earlier version |
| Hardware tests | none in the code |

Hardware revision and firmware are not recorded yet; the owner adds them
later.

The owner's checks at the bench on 2026-11-18:

- OVP and OCP set from the app, then read in the supply's own menu: both
  showed the values set.
- A trip test of OPP: with a load of about 100 ohm the page showed
  15.00 V, 0.170 A and 2.550 W with the output on; OPP set from the app to
  2.00 W. The output stayed on and the protection status stayed OK.
- The page showed the model id 3010 (register `0x0003`).

The measured voltage, current and power were not compared with the
supply's display digit by digit that evening.

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | serial port, chosen from a scan of all ports or entered by hand | `scan` in `src/kinds/supply/worker.rs` |
| Protocol | Modbus RTU | `src/protocol/modbus.rs` |
| Baud rate | 9600 by default (1200 to 115200 on the page; a value outside loads as the nearer bound) | `[serial] baud` of the profile, `src/core/settings.rs` |
| Slave address | 1 by default (1 to 247 on the page; a value outside loads as the nearer bound) | `[serial] slave` of the profile, `src/core/settings.rs` |
| Line | 8N1, no flow control | `open_port` in `src/transport/serial.rs` |
| Timeout | 400 ms by default (100 to 5000 ms on the page; a value outside loads as the nearer bound), for each exchange | `[serial] timeout_ms` of the profile, `src/core/settings.rs` |
| Exchange | clear both buffers, write, read until the expected length or the timeout; a timeout after some bytes ends the frame, and the CRC decides | `src/transport/serial.rs` |
| Connect check | `Profile::open` opens the port, then `ProfileSupply::connect` reads the model id `0x0003` once (the Model row has `expect = 3010`) and refuses another value with `HM310T: Model is <value>, the profile expects 3010`; then the full read | `Profile::open` in `src/kinds/supply/profile/mod.rs`, `ProfileSupply::connect` in `src/kinds/supply/profile/engine.rs` |
| Polling | after 500 ms without a command while connected, by the shared supply worker | `src/kinds/supply/worker.rs` |

## Protocol

Modbus functions: `0x03` read holding registers (1 to 125 per request)
and `0x06` write single register. CRC-16 Modbus (start `0xFFFF`,
polynomial `0xA001`), low byte first on the wire. A reply is checked in
this order: CRC, slave address, function code (`function | 0x80` is an
exception with its code), length and byte count. A write must echo
address and value, or it counts as an error.

Registers the profile names (`profiles/hanmatek-hm310t.toml`):

| Register | Meaning | Encoding | In the code |
|---|---|---|---|
| `0x0001` | output on or off | 1 or 0 | `[output]` |
| `0x0002` | protection status | bit field, see below | `[protection]` |
| `0x0003` | model id | raw value | `[[info]]` `Model` |
| `0x0010` | voltage display | / 100 V | `measured.voltage` |
| `0x0011` | current display | / 1000 A | `measured.current` |
| `0x0012`, `0x0013` | power display | u32, high register first, / 1000 W | `measured.power` |
| `0x0020` | OVP | / 100 V | `set.ovp` |
| `0x0021` | OCP | / 100 A | `set.ocp` |
| `0x0030` | voltage setpoint | / 100 V | `set.voltage` |
| `0x0031` | current setpoint | / 1000 A | `set.current` |
| `0x1000` + `0x10` per slot | memory presets M1 to M6: voltage, then current in the next register | / 100 V, / 1000 A | `[presets]` |
| `0x8804` | buzzer on or off | 1 or 0 | `[buzzer]` |
| `0x9999` | communication (slave) address | raw value | `[[info]]` `Comm address` |

Protection status as the app decodes it (`[protection] bits`): bit 0 OVP,
bit 1 OCP, bit 2 OPP, bit 3 OTP, bit 4 SCP; any of bits 5 to 15 shows as
UNKNOWN; 0 is OK.

Each poll is nine reads, one request each, in this order: output, voltage
setpoint, current setpoint, voltage display, current display, power display,
protection status, OVP and OCP. On connect, on Refresh and after a
buzzer or preset command the shared supply worker asks for a full read: the
model id and the comm address, the buzzer, M1 to M6 (one request of two
registers each), then the nine reads of a poll. The engine keeps model, comm
address, buzzer and presets for the polls. The comm address is shown as the
number it reads, also above 255. A recall reads the preset's two registers
and the current setpoint, and writes the preset as the voltage and current
setpoints: the current first when the preset's is below the current
setpoint, else the voltage first.

## Quirks and timing

- The shared supply worker (`src/kinds/supply/worker.rs`) follows every
  write with a read of the whole status, so the page shows any value the
  supply clamped or normalized; a command restarts the 500 ms wait for the
  next poll.
- Each preset is written as two single-register writes (voltage and
  current), not as one multi-register write.
- Some models expose the buzzer register only in the hidden config menu
  (comment in the profile); when its read fails, the buzzer shows as not
  available instead of the read failing.
- OCP is read and written in steps of 0.01 A, the current setpoint in
  steps of 0.001 A, as the profile's register map has them.
- A failed poll is logged and the page dims the readings of the last good
  poll; the third failed poll in a row ends the connection with an error.
  Each exchange clears the port's buffers first, so a late reply is not
  taken for the next request. Connect closes the port of an earlier
  connection before it opens the new one.

## Limits

| Limit | Value | In the code |
|---|---|---|
| Voltage | 30 V for the setpoint, OVP and presets | `[limits] voltage` of the profile |
| Current | 10 A for the setpoint, OCP and presets | `[limits] current` of the profile |
| Power | 300 W (30 V x 10 A), the end of the power readout's bar | `[limits] power` of the profile |
| Presets | 6 slots, M1 to M6 | `[presets] count` of the profile |

The limits are `[limits]` of the profile, not read from the supply. A
negative or non-finite value is refused; a larger one is clamped to the
limit, then rounded to the register's integer.

## Not supported or not confirmed

- The profile assumes the current HM310T register map.
- OPP is not offered: its row under Protection reads "not available", and
  the app neither reads nor writes `0x0022` and `0x0023`. pyHM310T names
  these two registers as OPP (u32, high register first, / 100 W); a write
  of 2.00 W at that scale did not trip the supply at 2.55 W (see
  [What was tested](#what-was-tested)). Whether they act at another scale
  is not known.
- The decoding of the protection bits is still provisional.
- The model id is shown as a raw number, not decoded.

## Sources and licenses

- pyHM310T (https://github.com/joeyda3rd/modbus-power-supply): the
  register map. License: MIT, as the project states it (read on the
  project's page, 2026-11-14).
