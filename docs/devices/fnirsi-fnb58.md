# FNIRSI FNB58

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| FNIRSI | FNB58 | USB power meter | `verified` | USB HID |

USB power meter over USB HID. The driver is `Fnb58` in
`src/devices/fnb58/driver.rs`; it uses the report codec
`src/protocol/fnb58.rs` on the HID transport `src/transport/hid.rs`
(`hidapi`). How the page works is in the [manual](../manual/meter.md).

## Status

`verified`: the project's owner runs this instrument with the app.

## What was tested

| Item | Value |
|---|---|
| Hardware revision | not recorded |
| Firmware | not recorded; the app does not read it |
| Operating system | macOS, version 26.7.3 at the time of writing (2026-11-14); earlier runs may have used an earlier version |
| Hardware tests | `fnb58_hardware_stream` in `src/devices/fnb58/driver.rs` and `fnb58_runtime_session` in `src/devices/fnb58/runtime.rs`, both read-only and ignored by default; how to run them is in the [manual](../manual/README.md#hardware-tests) |

Hardware revision and firmware are not recorded yet; the owner adds them
later.

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | USB HID; the meter is a composite device (mass storage, CDC, HID), and only the HID interface carries measurements | `src/devices/fnb58/driver.rs` |
| USB ID | `2E3C:5558`; the first meter with it is opened, exclusively on macOS (hidapi's default there) | `USB_VID`, `USB_PID` in `src/devices/fnb58/driver.rs`, `src/transport/hid.rs` |
| Reports | 64 bytes in both directions; hidapi gets a report ID of 0 in front of each written report | `REPORT_LEN` in `src/protocol/fnb58.rs`, `src/transport/hid.rs` |
| Start | one `0x82` request, after dropping up to 256 reports left from an earlier session | `start` in `src/devices/fnb58/driver.rs` |
| Keepalive | `0x83` once a second has passed since the last write | `KEEPALIVE_INTERVAL` in `src/devices/fnb58/driver.rs` |
| Write gap | every write at least 100 ms after the previous one, also when that one went to an earlier connection; a failed write counts too | `WRITE_GAP` in `src/devices/fnb58/driver.rs`, `src/devices/fnb58/runtime.rs` |
| `0x81` | never sent | `src/devices/fnb58/driver.rs`, `src/protocol/fnb58.rs` |
| Reading | reports collected in windows of 100 ms, one averaged reading per window (10 per second) | `BATCH_WINDOW` in `src/devices/fnb58/runtime.rs` |
| Stall | 2 s without data ends the session with an error that suggests replugging the meter | `STALL_TIMEOUT` in `src/devices/fnb58/runtime.rs` |

## Protocol

Reports (`src/protocol/fnb58.rs`): `0xAA`, a command or packet type, 61
payload bytes, and a CRC-8 (polynomial `0x39`, start `0x42`, no
reflection) over the type and the payload. A report with another prefix,
another length or a wrong CRC is skipped.

| Report | Direction | Content |
|---|---|---|
| `0x82` | to the meter | start the stream; zero payload, CRC `0x96` |
| `0x83` | to the meter | keepalive; zero payload, CRC `0x9E` |
| `0x04` | from the meter | data: four samples of 15 bytes from byte 2, taken 10 ms apart |
| `0x03` | from the meter | sent once after the first request; contents undocumented |

A sample in a data report, offsets within its 15 bytes, little-endian:

| Offset | Field | Decode |
|---|---|---|
| 0 | voltage | u32 / 100000 V |
| 4 | current | u32 / 100000 A |
| 8 | D+ | u16 / 1000 V |
| 10 | D- | u16 / 1000 V |
| 12 | undocumented | not read |
| 13 | temperature | u16 / 10, degrees Celsius |

The meter streams 25 reports per second of four samples, so 100 samples
per second. Power is voltage x current of each sample; a reading's power
is the mean of these products, not mean voltage x mean current. Energy,
capacity, duration and the peaks are integrated by the app from every
10 ms sample (`Totals` in `src/devices/fnb58/model.rs`).

## Quirks and timing

- The freeze: on the tested meter, `0x81` followed by back-to-back requests
  froze the firmware until a power cycle. The driver's comment says that
  the firmware freezes, display included, when output reports arrive back
  to back, and that `0x81` is reported to reboot or freeze some firmware
  versions. Hence the two rules: never `0x81`, and at least 100 ms between
  any two writes.
- The gap also holds across connections: the worker keeps the time of the
  last write beyond a session, and a connect waits for the gap before it
  drops the old reports, so a quick reconnect takes up to 100 ms longer.
- There is no stop request: the meter stops streaming on its own once the
  keepalives stop. It keeps streaming for a while after a disconnect,
  which is why a start drops the queued reports first.
- At a keepalive every second, the meter tested here streams without gaps.
- The two hardware tests wait 200 ms before their first write, since
  neither knows the last write of a test run just before it.

## Limits

The app writes no values to the meter, so the driver has no value limits.
The timing constants are the ones above: keepalive 1 s, write gap 100 ms,
at most 256 old reports dropped, reading window 100 ms, stall 2 s.
Resolution as decoded: 10 uV, 10 uA, 1 mV for D+ and D-, 0.1 degree.

## Not supported or not confirmed

- Only the first attached meter is used.
- Tested on one meter; its firmware version was not read.
- The protocol stays unverified for the FNB48, the FNB48S and the C1, so
  they are not detected.
- Totals live in the app, not on the meter, and restart on every connect.
- Byte 12 of each sample and the `0x03` report are not decoded.
- The mass storage and CDC interfaces of the meter are not used.

## Sources and licenses

- baryluk/fnirsi-usb-power-data-logger
  (https://github.com/baryluk/fnirsi-usb-power-data-logger): the host
  requests are named after its reverse engineering, and its `0x81` probe is
  left out on purpose (comment in `src/protocol/fnb58.rs`). License: MIT,
  as the project states it (read on the project's page, 2026-11-14).
- Bytes captured from the FNB58: the `0x03` report in the test
  `accepts_info_report_captured_from_fnb58` in `src/protocol/fnb58.rs`.
- Other FNB58 tools (a comment says they space writes 50 to 100 ms apart)
  and the reports that `0x81` reboots or freezes some firmware (driver
  comment): which ones is not recorded.
