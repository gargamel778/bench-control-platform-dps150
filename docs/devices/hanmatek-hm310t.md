# Hanmatek HM310T

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| Hanmatek | HM310T | power supply | `verified` | USB serial, Modbus RTU |

Bench power supply over a USB serial port with Modbus RTU. The driver is
`HanmatekHm310t` in `src/devices/hanmatek/driver.rs`; it uses the Modbus
client `src/protocol/modbus.rs` on the serial transport
`src/transport/serial.rs`. `Hm310tSupply` in `src/devices/hanmatek/supply.rs`
puts it behind the supply contract `SupplyDriver` of `src/kinds/supply/`,
with the model, buzzer and presets of the last full read; the supply worker
shared by both supplies (`src/kinds/supply/worker.rs`) drives it. How the
page works is in the [manual](../manual/supplies.md).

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

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | serial port, chosen from a scan of all ports or entered by hand | `scan` in `src/kinds/supply/worker.rs` |
| Protocol | Modbus RTU | `src/protocol/modbus.rs` |
| Baud rate | 9600 by default (1200 to 115200 on the page) | `src/core/settings.rs`, `src/ui/console/supply/side.rs` |
| Slave address | 1 by default (1 to 247 on the page) | `src/core/settings.rs`, `src/ui/console/supply/side.rs` |
| Line | 8N1, no flow control | `open_port` in `src/transport/serial.rs` |
| Timeout | 400 ms by default (100 to 5000 ms on the page), for each exchange | `src/core/settings.rs`, `src/ui/console/supply/side.rs` |
| Exchange | clear both buffers, write, read until the expected length or the timeout; a timeout after some bytes ends the frame, and the CRC decides | `src/transport/serial.rs` |
| Connect check | a read of register `0x0001` | `src/devices/hanmatek/driver.rs` |
| Polling | after 500 ms without a command while connected, by the shared supply worker | `src/kinds/supply/worker.rs` |

## Protocol

Modbus functions: `0x03` read holding registers (1 to 125 per request)
and `0x06` write single register. CRC-16 Modbus (start `0xFFFF`,
polynomial `0xA001`), low byte first on the wire. A reply is checked in
this order: CRC, slave address, function code (`function | 0x80` is an
exception with its code), length and byte count. A write must echo
address and value, or it counts as an error.

Registers the driver uses (`src/devices/hanmatek/driver.rs`):

| Register | Meaning | Encoding |
|---|---|---|
| `0x0001` | output on or off | 1 or 0 |
| `0x0002` | protection status | bit field, see below |
| `0x0003` | model id | raw value |
| `0x0010` | voltage display | / 100 V |
| `0x0011` | current display | / 1000 A |
| `0x0012`, `0x0013` | power display | u32, high register first, / 1000 W |
| `0x0020` | OVP | / 100 V |
| `0x0021` | OCP | / 100 A |
| `0x0022`, `0x0023` | OPP | u32, high register first, / 100 W |
| `0x0030` | voltage setpoint | / 100 V |
| `0x0031` | current setpoint | / 1000 A |
| `0x1000` + `0x10` per slot | memory presets M1 to M6: voltage, then current in the next register | / 100 V, / 1000 A |
| `0x8804` | buzzer on or off | 1 or 0 |
| `0x9999` | communication (slave) address | must fit in a byte |

Protection status as the app decodes it (`src/devices/hanmatek/model.rs`):
bit 0 OVP, bit 1 OCP, bit 2 OPP, bit 3 OTP, bit 4 SCP; any of bits 5 to 15
shows as UNKNOWN; 0 is OK.

Each poll reads output, setpoints, displays, power, protection status,
address, OVP, OCP and OPP. Model id, buzzer and presets are read on
connect, on Refresh and after a buzzer or preset command, not on every
poll: the shared supply worker asks for a full read then, and
`Hm310tSupply` keeps them for the fast reads of the polls
(`src/devices/hanmatek/supply.rs`). A recall reads the preset's two
registers and writes them as the voltage and current setpoints.

## Quirks and timing

- The shared supply worker (`src/kinds/supply/worker.rs`) follows every
  write with a read of the whole status, so the page shows any value the
  supply clamped or normalized; a command restarts the 500 ms wait for the
  next poll.
- OPP and each preset are written as two single-register writes (high and
  low word, voltage and current), not as one multi-register write.
- Some models expose the buzzer register only through the hidden config
  menu (comment in the driver); when its read fails, the app treats the
  buzzer register as not exposed instead of failing.
- OCP is read and written in steps of 0.01 A, the current setpoint in
  steps of 0.001 A, as in the register map the driver assumes.
- A failed poll ends the connection with an error. Connect closes the
  port of an earlier connection before it opens the new one.

## Limits

| Limit | Value | In the code |
|---|---|---|
| Voltage | 30 V for the setpoint, OVP and presets | `VOLTAGE_LIMIT` in `src/devices/hanmatek/driver.rs` |
| Current | 10 A for the setpoint, OCP and presets | `CURRENT_LIMIT` in `src/devices/hanmatek/driver.rs` |
| Power | 300 W (30 V x 10 A) for OPP | `set_opp` in `src/devices/hanmatek/driver.rs` |
| Presets | 6 slots, M1 to M6 | `PRESET_COUNT` in `src/devices/hanmatek/model.rs` |

The limits are constants in the driver, not read from the supply. A
negative or non-finite value is refused; a larger one is clamped to the
limit, then rounded to the register's integer.

## Not supported or not confirmed

- The driver assumes the current HM310T register map.
- OPP and the decoding of the protection bits are still provisional.
- The model id is shown as a raw number, not decoded.

## Sources and licenses

- pyHM310T (https://github.com/joeyda3rd/modbus-power-supply): the
  register map. License: MIT, as the project states it (read on the
  project's page, 2026-11-14).
