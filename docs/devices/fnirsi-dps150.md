# FNIRSI DPS-150

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| FNIRSI | DPS-150 | power supply | `experimental` | USB CDC serial, FNIRSI binary protocol |

Bench power supply, 0 to 30 V and 0 to 5.1 A at up to 150 W from a USB-PD
or DC input, over USB CDC with FNIRSI's binary protocol, the one the
IPS3608 shares. The driver is `FnirsiDps150` in
`src/devices/fnirsi_dps150/driver.rs`; it uses the frame codec
`src/protocol/fnirsi.rs` on a serial port from `src/transport/serial.rs`.
`src/devices/fnirsi_dps150/supply.rs` implements the supply contract
`SupplyDriver` of `src/kinds/supply/` on the driver, and the supply worker
shared by every supply (`src/kinds/supply/worker.rs`) drives it. How the
page works is in the [manual](../manual/supplies.md).

## Status

`experimental`: written from the community reference
[fnirsi-dps-150](https://github.com/cho45/fnirsi-dps-150) and from FNIRSI's
Windows app, analysed statically; nobody has confirmed it on the
instrument against a reference. At the bench, one DPS-150 was read by a
probe and by this driver's hardware tests, had each of its five settings
written one step and back, and was run from the app into a 33 ohm load:
CV, CC, a trip of each of OVP, OCP, OPP, OTP and LVP, the sequences and
sweeps, a preset stored and recalled, metering and CSV files, with its
voltage compared with an INA226 (see What was tested). It starts in
readings only until control is unlocked on its page.

## What was tested

The driver ran its two hardware tests on one DPS-150 at the bench, on
macOS 27.2, with the output off:

- `dps150_hardware_reads` connected, passed the model check, decoded a
  state dump the same as the probe's, took the limits 19.96 V, 5.1 A,
  OPP 150 W, OTP 99 and LVP 30 from it, and took a pushed reading at each
  of six fast reads in 3 s.
- `dps150_hardware_settings_round_trip` wrote brightness 10 to 9, volume
  10 to 9, metering off to on, OTP 80 to 79 and LVP 5.00 to 5.10 V; the
  next state dump held each new value, and each went back through the
  driver's setters to the value before, read back from the dump. No echo
  came within 500 ms for any of the five writes. The values were read
  back from the dump only, not compared with the front panel.
- The app, unlocked and driven at the bench, switched the output on into
  a 33 ohm 5 W resistor that a multimeter measured at 33.0 ohm, with
  5.00 V set. Every setpoint, protection and setting it wrote was taken
  and read back, and the log has a line for each:
  - CV, with a limit of 1.000 A: the CV lamp, 5.000 V, 0.154 A and
    0.772 W. 5.000 V over 33.0 ohm is 0.1515 A.
  - CC, with a limit of 0.100 A: the CC lamp, 3.199 V, 0.100 A and
    0.320 W. 3.199 V over 33.0 ohm is 0.0969 A, so the current reads
    about 3 mA high, or the voltage low; the output voltage was not
    measured with the multimeter.
  - Each protection set past the load switched the output off, and the
    page showed the chip of that protection: OCP 0.100 A at 0.15 A, OPP
    0.5 W at 0.77 W, OVP 4.00 V at an output of 5 V, LVP 21.00 V at an
    input of 20.16 V, and OTP 25 degrees C at 33 degrees C. So the codes 1
    to 5 hold as mapped; a read of the dump after the OTP trip held code
    4. The supply took each value, none of them refused for being below
    the setpoint or the load.
  - A trip stays in the dump and on the page while the output is off;
    setting the protection back does not clear it, and the next switch on
    does.
- Against a second meter, the same day: an INA226 (a TI part on a module
  with a 2 mOhm shunt, read by an ESP32 on its own wall supply) in series
  with the same 33.0 ohm load, its bus input on the supply's + side of the
  shunt. Each point is the app's reading next to the INA226's average of
  about 28 readings of 64 conversions each over 4 s; the INA226's current
  comes in steps of 1.25 mA, and its shunt was not trimmed:

  | Point | App V | INA226 V | App A | INA226 A | INA226 V / 33.0 ohm |
  |---|---|---|---|---|---|
  | CV, 1.00 V set | 1.000 | 0.9954 | 0.030 | 0.0313 | 0.0302 |
  | CV, 3.00 V set | 3.000 | 2.9973 | 0.091 | 0.0938 | 0.0908 |
  | CV, 5.00 V set | 5.000 | 4.9997 | 0.154 | 0.1575 | 0.1515 |
  | CV, 8.00 V set | 8.000 | 7.9946 | 0.246 | 0.2525 | 0.2423 |
  | CC, 0.200 A limit | 6.454 | 6.4634 | 0.200 | 0.2038 | 0.1959 |
  | CC, 0.100 A limit | 3.205 | 3.2115 | 0.100 | 0.1000 | 0.0973 |
  | CC, 0.050 A limit | 1.579 | 1.5887 | 0.050 | 0.0500 | 0.0481 |

  The voltage the supply reports is within 6 mV of the INA226 in CV and
  6 to 10 mV under it in CC, about the INA226's own tolerance (0.1 % and
  7.5 mV at most). Its current reads 0 to 3 % under the INA226 and 1.5 to
  4 % over the INA226's voltage over 33.0 ohm; both references are good
  to a few percent only here (an untrimmed shunt; a resistance read with
  a multimeter's leads), so the current is not confirmed closer than
  that.
- Record and Export CSV, at the bench, into the same load: Record wrote
  135 rows over 80 s while the app switched the output on at 5.00 V (CV,
  5.000 V and 0.154 A), lowered the limit to 0.100 A (CC, 3.199 V) and
  set OCP to 0.050 A, which tripped it; the rows were in the file while it
  recorded, and the app logged "Recorded 135 readings". Export CSV wrote
  the trend's 481 rows with the same values. Each file has the header,
  local times with their offset and a `t_s` that only grows; the output,
  CC or CV and the protection follow what the page showed.
- An 8-minute run, the same day, into the same load with the INA226 in
  series, recorded to CSV throughout; the app drove it, and answered both
  save dialogs itself:
  - CV at 1, 3, 5 and 8 V and CC at 0.200, 0.100 and 0.050 A, 15 s each.
    Over 14 steady stretches of 6 to 49 s, the voltage the supply reports
    was 1 to 5 mV over the INA226's 1 s averages in CV and 5 to 11 mV
    under them in CC (median +0.7 mV); its current was 0 to 8 mA under
    the INA226's, which reads about 4.5 % over the INA226's voltage over
    33.0 ohm at every point.
  - The step list, 3.30 V and 5.00 V at 0.500 A for 5 s each, twice; the
    voltage sweep from 1 to 8 V in steps of 1 V for 3 s each; the current
    sweep from 0.050 to 0.200 A in steps of 0.050 A at 9 V for 3 s each,
    in CC. The supply followed each step, each run ended on its last step
    and said so, and the output stayed as it was.
  - M6 stored 6.00 V and 0.300 A, a recall of M6 set them with the output
    off, and M6 was stored back to 5.00 V and 1.000 A.
  - Metering, switched on at 0.200 A and 1.294 W, counted 0.0055 Wh and
    0.0009 Ah in 15 s (0.0054 Wh and 0.0008 Ah expected); switched off,
    the counters stayed.
  - Record wrote 808 rows over 480 s, a row 0.52 s after the one before
    at the median and at most 1.07 s; Export CSV wrote 860, and the 529
    rows both files have are the same.
- Up to the load's rating, the same day, recorded to CSV, with OCP at
  0.420 A and OPP at 5.2 W as guards: 12.00 V for 69 s (0.365 A, 4.38 W),
  then 12.50 V (0.378 A, 4.72 W) and 12.80 V (0.386 A, 4.94 W) for 20 s
  each, all CV. The voltage the supply reports was 14 to 15 mV over the
  INA226's here, where it was within 5 mV at a quarter of the current: the
  test leads between the supply's terminals and the INA226 drop that much
  at 0.37 A. Its current was within 0.5 % of the INA226's voltage over
  33.0 ohm. The load warmed from 32.4 to 33.0 ohm over the 69 s at 12 V.
  OPP lowered to 4.0 W at 4.94 W tripped the output at once, and the log
  got `OPP tripped; the output is off`; OVP set to 25.00 V and back to
  30.00 V from the page, above the 19.96 V the supply gives on its 20 V
  input.
- A second run, the same evening, of the same steps into the same load
  with the INA226 in series, the app driving it and recording to CSV (685
  rows over 411 s, a row 0.53 s after the one before at the median and at
  most 1.07 s): CV at 1, 3, 5 and 8 V and CC at 0.200, 0.100 and 0.050 A,
  15 s each; the step list twice; the voltage sweep and the current sweep;
  then, with OCP at 0.420 A and OPP at 5.2 W, 12.00 V for 70 s and 12.50 V
  and 12.80 V for 20 s each. Each sequence ended on its last step, and no
  protection tripped. Over 16 steady stretches, the voltage the supply
  reports was 3 to 9 mV over the INA226's 1 s averages in CV up to 8 V, 6
  to 10 mV under them in CC and 15 to 16 mV over them from 12 V, as in the
  first run; its current was 0 to 11 mA under the INA226's. From 12 V its
  current was within 0.6 % of the INA226's voltage over 33.0 ohm, and at
  12 V it fell from 0.366 to 0.363 A over 70 s as the load warmed.
- Into a 5 W 4.7 ohm resistor (5 % by its code, not measured), the same
  evening, with the INA226 in series, the app recording to CSV (332 rows
  over 196 s) and OCP at 1.050 A and OPP at 5.2 W as guards: CV at 1, 2, 3
  and 4 V with a limit of 1.000 A (0.210, 0.421, 0.633 and 0.843 A), then
  CC at 0.250, 0.500 and 0.750 A for 15 s each and at 1.000 A for 24 s
  (4.716 V, 4.72 W), the most current that load takes within its rating.
  The voltage the supply reports was 0 to 39 mV over the INA226's,
  growing by about 40 mV per ampere: the leads and contacts between the
  supply's terminals and the INA226 have about 40 mOhm. Less that drop, it
  reads about 7 mV over the INA226 in CV and 10 mV under it in CC, as into
  the 33 ohm load. Its current was 2.3 to 2.8 % under the INA226's at every
  step, a difference of scale, not of offset. The INA226's voltage over
  the supply's current gives 4.70 ohm for this load and about 32.5 ohm for
  the 33 ohm one, the INA226's own current 4.56 and 31.8 ohm, so the
  INA226's untrimmed shunt is the likelier to read high; no third meter
  decided it. OCP lowered to 0.800 A at 1.000 A tripped the output at
  once, the log got `OCP tripped; the output is off`, and the trip stayed
  until the output was next switched on.
- Into an ATORCH DL24P electronic load, the same evening, with the INA226
  in series and its V- on its own wire to the supply's - terminal:
  - With the load also on the Mac's USB, the supply read 12 % low at every
    current from 0.5 to 5 A (4.391 A where the load read 4.999 A and the
    INA226 5.134 A), a fixed share, not an offset. With the load set over
    Bluetooth instead, the supply's USB the only one on the Mac, it read
    0.996 A where the load read 0.999 A. The likeliest cause: the supply
    measures its current on its - side, and the load's USB gave the return
    current a second path, through the Mac, past that measurement.
  - The load in CC, set in 1 A steps over Bluetooth from its phone app and
    read there, the app recording to CSV (1451 rows), OPP at 90 W as a
    guard: CV at 3.30, 5.00 and 12.00 V with the load at 1, 2, 3, 4 and
    5 A, about 12 s each, up to 60 W. The supply's current was within 7 mA
    of the load's at every step (4.993, 4.997 and 5.002 A at 5 A) and
    0.9728 times the INA226's at all 15, within 0.07 %: its reading scales
    evenly from 1 to 5 A, and the INA226's untrimmed shunt reads 2.7 %
    high. The voltage it reports stayed at the setpoint from no load to
    5 A; the INA226 read 49.9 mOhm times the current under it, the drop in
    the + lead, and within 1 to 3 mV of it less that drop.
  - OCP at 2.500 A did not trip at 2 A and tripped at 3 A; OPP at 20 W
    tripped at 12 V and 2 A; each got its line in the log.
  - 12 V at 4 A (48 W) for 5.5 minutes warmed the supply from 34.6 to 41.0
    degrees C, with no trip. The current rose 0.6 % on the supply and on
    the INA226 alike while the load showed 4.000 A: the load drifted as it
    warmed, not the supply's reading. Metering, switched on before it,
    counted 4.6928 Wh and 0.3838 Ah, against 4.6991 Wh and 0.3836 Ah from
    the supply's own readings over the same time.
  - 19 V at 4 A (76 W) did not hold: the USB-C input, from a 100 W charger,
    collapsed, the supply tripped LVP, and the LVP code went back to OK
    about 1.5 s later without the output switched on. 19 V at 3 A (57 W)
    held.
  - With thin wires on the load's voltage sense terminals, at 12 V and
    5 A: the supply reported 12.000 V and 4.993 A, the INA226 11.7515 V
    and 5.1364 A (0.972 times), and the load 4.999 A and 11.76 V on its own
    display (11.7 V in its phone app, which shows tenths; 11.6 V there
    before the sense wires). The voltage the supply reports stays at the
    setpoint: the 0.24 V under it at the load is the drop in the leads and
    contacts between the supply's terminals and the load, about 50 mOhm at
    the bench.
- Into the same DL24P, the next evening, without the INA226: the load's
  USB cable unplugged, the load set and read over its own Wi-Fi, and the
  app recording to CSV (701 and 261 rows):
  - The load in CC at 12.00 V, at 0.5, 1, 2, 3, 4 and 5 A: once a step had
    settled, the supply's current was within 4 mA of the load's (3.002 A
    where the load read 2.999 A, 4.998 A where it read 4.998 A). The load
    takes a few seconds to reach its setpoint, and the supply's readings
    followed it there. In CR at 12 ohm the supply read 0.996 A where the
    load read 0.995 A, and in CP at 12 W it read 12.06 W where the load
    read 11.98 W at its own terminals; the difference is the leads' drop,
    about 65 mOhm with this wiring.
  - The load in CV at 10.0 V with the supply's limit at 1.000 A: the
    supply went to CC at 1.000 A with 10.04 V at its terminals, where the
    load read 10.00 V and 1.008 A; read on the page, not recorded.
  - The most the USB-C input from the 100 W charger gave: 13 V at 5 A
    (65.0 W) held for 17 s, and 13.5 V at 5 A reached 67.4 W and held for
    the 6 s until the output was switched off; 14 V at 5 A (70 W) tripped
    LVP within a second. The input was the limit, not the supply's 150 W.

Before them, a read-only probe read one
DPS-150 at the bench, with its output off: the session,
the model, the versions, the address, one state dump and 4 s of what it
pushed; it sent no write, only the session and reads. What it read:

- The model `DPS-150`, hardware `V1.0`, firmware `V1.2`, address 1.
- A state dump of 139 bytes, the layout below: 20.16 V input, 12 V and
  5.1 A set, the output off, OVP 30 V, OCP 5.1 A, OPP 150 W, OTP 80, LVP
  5 V, brightness 10, volume 10, metering off, CV, byte 110 at 1, the most
  voltage it gives now 19.96 V (its input less 0.2 V) and 5.1 A, and the
  tail 30, 5.1, 150, 99 and 30. It is the fixture `DPS150_DUMP` of
  `src/devices/fnirsi_dps150/model.rs`.
- Pushed frames of `0xC0`, `0xC3`, `0xC4`, `0xE2` and `0xE3`, each six times
  in 4 s.

The tests check it against the bytes of its sources, over the fake
DPS-150 of `src/devices/fnirsi_dps150/mod.rs` (`fake`), which answers the
reads, keeps the writes and can echo them:

- `src/devices/fnirsi_dps150/driver.rs`: the session and the identity
  reads (`opens_the_session_and_reads_the_identity_as_the_community_reference_documents`),
  the output, a preset, OTP, brightness and volume as the community
  reference writes them, metering as the Windows app writes it
  (`switches_metering_as_the_windows_app_documents`), a write's echo taken
  and not needed (`a_write_takes_its_echo_as_the_community_reference_documents`),
  the pushed values a fast read takes without sending anything
  (`a_fast_read_takes_what_the_supply_pushed_as_the_community_reference_documents`)
  and says when it repeats the read before
  (`a_fast_read_without_a_push_repeats_the_last_as_the_community_reference_documents`),
  the refusal of another model, the clamping to the limits, and that no
  frame the driver sends is a firmware upgrade or a baud rate
  (`no_frame_the_driver_sends_is_a_firmware_upgrade_or_a_baud_rate`,
  `send_refuses_a_frame_of_any_other_type_or_header`).
- `src/devices/fnirsi_dps150/model.rs`: the dump's layout, its tail
  included, on the dump captured from the DPS-150
  (`decodes_the_dump_captured_from_dps150`) and on one captured from an
  IPS3608 (`decodes_the_dump_layout_captured_from_ips3608`), the model it
  gave (`accepts_the_model_captured_from_dps150`), and an energy frame of
  the community reference (`takes_pushed_energy_as_the_community_reference_documents`).
- `src/devices/fnirsi_dps150/supply.rs`: the frames of a session through
  the contract (`the_dps150_contract_sends_the_pinned_frames`),
  `writes_are_clamped_and_reported`, `a_recall_sets_voltage_and_current_only`,
  the settings and their maxima from the captured dump
  (`the_settings_of_the_dump_captured_from_dps150`), each setting to its
  register and never the output
  (`each_setting_writes_its_register_and_never_the_output`) and the rows
  the page draws.
- `src/devices/fnirsi_dps150/mod.rs`: the supply through the one supply
  worker (`fnirsi_dps150_runs_end_to_end_through_the_worker`).

| Item | Value |
|---|---|
| Hardware revision | `V1.0`, read by the probe; the driver not tried |
| Firmware | `V1.2`, read by the probe; the driver not tried |
| State dump | 139 bytes |
| Operating system | not tried |
| Hardware tests | `dps150_hardware_reads` (reads only) and `dps150_hardware_settings_round_trip` (refuses while the output is on, nudges brightness, volume, metering, OTP and LVP one step each, prints each write's echo, and restores them) in `src/devices/fnirsi_dps150/driver.rs`, ignored by default; how to run them is in the [manual](../manual/README.md#hardware-tests) |

## Transport parameters

| Parameter | Value | In the code |
|---|---|---|
| Link | USB CDC serial port | `src/devices/fnirsi_dps150/driver.rs` |
| USB ID | `2E3C:5740`, the generic Artery AT32 CDC id, which the IPS3608 and other devices share: a port scan marks such a port as detected, and Connect then checks the model | `INFO` in `src/devices/fnirsi_dps150/supply.rs`, `scan` in `src/kinds/supply/worker.rs` |
| Line | 115200 baud, 8N1, RTS asserted as the Windows app does; CDC ignores the rate, and the driver never sends the baud rate command | `BAUD` and `FnirsiDps150::connect` in `src/devices/fnirsi_dps150/driver.rs`, `open_port` in `src/transport/serial.rs` |
| Reads | in slices of at most 20 ms | `READ_SLICE` in `src/devices/fnirsi_dps150/driver.rs` |
| Reply timeout | 1000 ms by default (200 to 5000 ms on the page; a value outside loads as the nearer bound) | `INFO.connection` in `src/devices/fnirsi_dps150/supply.rs` |
| Connect | the session opened, 100 ms pause, a read of the model (any model but a DPS-150 closes the session and fails the connect), then of the hardware version, the firmware version and the address, each "unknown" without a reply; then the worker's first read, the state dump | `open_session` and `SESSION_SETTLE` in `src/devices/fnirsi_dps150/driver.rs` |
| Polling | every 500 ms without a command, by the shared supply worker: what the supply pushed, taken from the port for at most 100 ms with nothing sent; the state dump instead after a write, or when no reading came for 1.5 s; a poll with nothing pushed since the one before is not reported | `read_live`, `repeated`, `DRAIN_LIMIT` and `STALE_AFTER` in `src/devices/fnirsi_dps150/driver.rs`, `src/kinds/supply/worker.rs` |
| Full reads | the state dump of register `0xFF`: at connect, on Refresh and after a store or a recall | `read_snapshot` in `src/devices/fnirsi_dps150/driver.rs` |
| Writes | each followed by a wait of up to 50 ms, which an echo ends; none came at the bench for the settings' writes | `WRITE_GAP` in `src/devices/fnirsi_dps150/driver.rs` |
| End | the session is closed on disconnect, after the third failed poll in a row, before a new connect and when the worker stops | `Drop` in `src/devices/fnirsi_dps150/driver.rs`, `src/kinds/supply/worker.rs` |

## Protocol

Frames (`src/protocol/fnirsi.rs`): header, type, register, length, data,
checksum. The host sends header `0xF1`, the supply answers with `0xF0`.
The checksum is the 8-bit sum of register, length and every data byte.
Values are little-endian IEEE-754 float32 in V, A, W and degrees C; the
states are one byte; the identity is ASCII.

Types: `0xA1` read (the supply's replies and pushed frames carry it too),
`0xB1` write, `0xC1` session (data 1 opens it, 0 closes it). The protocol
also has `0xB0`, the baud rate, which a CDC port does not need, and
`0xC0`, which puts the supply into its firmware upgrade: the driver sends
neither, and its `send` refuses any frame but a read, a write or the
session.

| Frame | Bytes |
|---|---|
| open the session | `F1 C1 00 01 01 02` |
| close the session | `F1 C1 00 01 00 01` |
| read register `0xFF` (a read carries one zero byte) | `F1 A1 FF 01 00 00` |
| set 12.3 V, and its echo | `F1 B1 C1 04 CD CC 44 41 E3`, `F0 A1 C1 04 CD CC 44 41 E3` |
| output on, off | `F1 B1 DB 01 01 DD`, `F1 B1 DB 01 00 DC` |
| metering on, off | `F1 B1 D8 01 01 DA`, `F1 B1 D8 01 00 D9` |

Registers (`src/devices/fnirsi_dps150/model.rs`):

| Register | Meaning | Access |
|---|---|---|
| `0xC0` | input voltage | pushed |
| `0xC1`, `0xC2` | voltage, current setpoint | write float32 |
| `0xC3` | measured voltage, current and power, three float32 | pushed every 0.6 to 0.8 s at the bench (500 ms in the community reference) |
| `0xC4` | temperature | pushed |
| `0xC5` + 2 per slot | memory presets M1 to M6: voltage, then current in the next register | write float32 |
| `0xD1`, `0xD2`, `0xD3` | OVP, OCP, OPP | write float32 |
| `0xD4`, `0xD5` | OTP in degrees C (steps of 1 in the Windows app), LVP in V (steps of 0.01) | write float32, a setting |
| `0xD6`, `0xD7` | brightness, volume | write byte, a setting |
| `0xD8` | energy and charge metering on or off | write byte, a setting |
| `0xD9`, `0xDA` | charge in Ah, energy in Wh | pushed while metering and the output are on |
| `0xDB` | output on or off | write byte; pushed when it changes |
| `0xDC` | protection code | pushed when it changes |
| `0xDD` | regulation mode | pushed when it changes |
| `0xDE`, `0xDF`, `0xE0` | model, hardware version, firmware version | read at connect |
| `0xE1` | address, one byte | read at connect |
| `0xE2`, `0xE3` | the most voltage and current the supply gives now | pushed |
| `0xFF` | full state dump | read |

"A setting": the page's Settings section edits it (`INFO.settings` in
`src/devices/fnirsi_dps150/supply.rs`), and `Write::Setting` calls the
driver's method for it (`set_otp`, `set_lvp`, `set_brightness`,
`set_volume`, `set_metering`); none of them writes the output.

The state dump (`Snapshot::from_dump` in
`src/devices/fnirsi_dps150/model.rs`), byte offsets into its data; float32
unless marked as a byte:

| Offset | Field | Offset | Field |
|---|---|---|---|
| 0 | input voltage | 96, 97 | brightness, volume (byte) |
| 4, 8 | voltage, current setpoint | 98 | metering on or off (byte) |
| 12, 16, 20 | output voltage, current, power | 99, 103 | charge Ah, energy Wh |
| 24 | temperature | 107 | output on or off (byte) |
| 28 + 8 per slot | presets M1 to M6, voltage then current | 108, 109 | protection code, regulation mode (byte) |
| 76, 80, 84 | OVP, OCP, OPP | 110 | unknown (byte) |
| 88, 92 | OTP, LVP | 111, 115 | the most voltage and current the supply gives now |
| | | 119, 123, 127, 131, 135 | the maxima of OVP, OCP, OPP, OTP and LVP |

The dump is 139 bytes on firmware V1.2; one shorter than 119
bytes is refused, and one without the last 20 has no maxima. Protection
codes: 0 OK, 1 OVP, 2 OCP, 3 OPP, 4 OTP, 5 LVP, others as "code N".
Regulation mode: 0 CC, 1 CV, others as "mode N".

The driver keeps each value the supply pushes over the last dump, and a
dump replaces them: a fast read shows the dump's setpoints, presets and
protection values with the latest reading, input voltage, temperature,
energy, charge, output state, protection code, regulation mode and
maxima. A recall reads the preset and the current setpoint from the dump
and writes the preset as the voltage and current setpoints: the current
first when the preset's is below the current setpoint, else the voltage
first; never the output.

## Quirks and timing

- Once the session is open the supply pushes its readings on its own,
  every 0.6 to 0.8 s at the bench, and its output state, protection code and
  regulation mode when they change, as the community reference documents.
  A poll takes them from the port without a request, so a trip or a
  change between CC and CV shows at the next poll. If no reading came for
  1.5 s, the poll reads the dump instead; that wait is not from a source.
  A poll with nothing pushed since the poll before repeats it, and the
  driver says so (`repeated`, the contract's `repeats`): the worker
  reports no such poll, so the trend and a recording get each pushed
  reading once, at the time of the poll that took it, up to 0.5 s after
  the supply sent it.
- After a write the community reference documents an echo, the same frame
  with the device's header. At a DPS-150 on firmware V1.2 none came within
  500 ms for a write of any of the five settings; a setpoint's write was
  not tried. The driver takes an echo that comes within 50 ms and works
  without one. The first
  read after any write reads the dump, as FNIRSI's software reads it after
  every write, so the page shows what the supply kept.
- The USB id is the generic one of the Artery AT32 CDC bridge, which the
  IPS3608 has too. Connect reads the model and refuses any but a DPS-150:
  in upper case, without blanks, `-` and `_`, it starts with `DPS150`.
- The most voltage the supply gives now is about its input voltage less
  0.2 V, as the community reference says, so a 20 V USB-PD input limits
  the setpoint to about 19.8 V.
- A frame with a bad checksum is dropped; the parser picks up again at the
  next header byte. The community reference's example of a pushed charge
  frame (`F0 A1 D9 04 9B D6 34 00 81`) has such a checksum and would be
  dropped.
- A failed poll is logged and the page dims the readings of the last good
  poll; the third failed poll in a row ends the connection with an error.
  After a read that failed, the driver takes what the port holds and drops
  a part of a frame before its next request, so a reply that came after
  its deadline is not taken for the next one.
- The supply most likely measures its current on its - side (What was
  tested): a second path from the load back to its ground, such as an
  electronic load on USB to the same computer, takes part of the return
  current past that measurement, and the current reads low by that part,
  12 % at the bench.
- An LVP trip from a dip of the input voltage cleared its code by itself
  about 1.5 s later, once the input was back; the trips of the other
  protections stay until the output is next switched on.

## Limits

| Limit | Value | In the code |
|---|---|---|
| Voltage | 30 V for the setpoint, OVP and presets | `VOLTAGE_LIMIT` in `src/devices/fnirsi_dps150/driver.rs` |
| Current | 5.1 A for the setpoint, OCP and presets | `CURRENT_LIMIT` in `src/devices/fnirsi_dps150/driver.rs` |
| Power | 150 W for OPP | `POWER_LIMIT` in `src/devices/fnirsi_dps150/driver.rs` |
| OTP, LVP | 100 degrees C, 30 V, from 0; the page's steps 1 and 0.01 | `OTP_LIMIT`, `LVP_LIMIT` in `src/devices/fnirsi_dps150/driver.rs`, `SETTINGS` in `src/devices/fnirsi_dps150/supply.rs` |
| Brightness, volume | 0 to 15 | `BRIGHTNESS_MAX`, `VOLUME_MAX` in `src/devices/fnirsi_dps150/driver.rs` |
| Presets | 6 slots, M1 to M6 | `PRESET_COUNT` in `src/devices/fnirsi_dps150/model.rs` |

The limits are lowered to what the supply reports, never raised
(`Bounds::of` in `src/devices/fnirsi_dps150/driver.rs`): the setpoints and
presets to the most voltage and current it gives now (dump bytes 111 and
115, pushed in `0xE2` and `0xE3`), and each protection to its maximum in
the dump's tail, which the Windows app takes as the maxima of its
protection fields; a value of zero or not a number counts as none. A
negative or non-finite value is refused; a larger one is clamped to the
limit, and the page shows the value written. The page's fields go up to
the lowered limits of the voltage, the current and OPP, and its OVP field
up to the maximum of OVP in the tail, not to the most voltage the supply
gives now (`Limits::ovp`, from `limits` in
`src/devices/fnirsi_dps150/supply.rs`): on a 20 V input the voltage stops
at 19.96 V and OVP at 30 V. Its OTP and LVP settings go up to
their maxima in the tail (`settings` there): 99 degrees C and 30 V on the
DPS-150 the probe read.

## Not supported or not confirmed

- The unit and scale of every value come from the community reference and
  the Windows app. At the bench, the output voltage was compared with an
  INA226 and held to a few millivolts once the leads' drop is taken off,
  and the output current with an electronic load to within 7 mA from 0.5
  to 5 A (What was tested). No value was compared with the front panel.
- In a CSV file, most rows repeat the readings of the row before: the
  supply pushes the input voltage, the temperature and its maxima apart
  from the readings, and a poll with any of them counts as news, so rows
  follow the 0.5 s poll more than the readings. At a change, a row can
  hold the new output, CC or CV or protection next to the readings from
  before it, which the supply sends a few hundred milliseconds apart.
- The model name of the DPS-150 the probe read is `DPS-150`; the check
  takes any that starts with `DPS150` in the normalised form above, so
  that another spelling of a later firmware passes too.
- The echo of a write comes from the community reference only: none came
  at the bench for the settings' writes. The probe
  saw the pushed frames six times each in its 4 s, every 0.6 to 0.8 s
  rather than the 500 ms of the community reference; the poll's 1.5 s
  before it reads the dump (`STALE_AFTER`) still covers one missed push.
- Protection code 6, "REP" in the community reference, is not in the
  Windows app: it shows as "code 6". The meaning of dump byte 110 is not
  known and it is not used.
- OTP, LVP, brightness, volume and metering are set from the Settings
  section; the driver's methods for them are tested against a fake, and
  at the bench each went one step and back (What was tested). Brightness
  and volume run from 0 to 15: at the bench the supply kept each of 0, 1,
  13, 14 and 15 for both, and a 16 came back as 0, so the driver's clamp at
  15 (`BRIGHTNESS_MAX`, `VOLUME_MAX`) keeps a write from wrapping to a dark
  screen or a silent beeper. FNIRSI's manual gives "14 levels" of
  brightness for its own PC software, and the community reference's page
  says at most 10; neither is the supply's range. The Windows app writes the
  brightness but only reads the volume, so the Volume setting writes what
  the community reference alone documents; the supply kept that write at
  the bench. The community reference's document shows the metering switch
  with the read type `0xA1`; its code and the Windows app write it with
  `0xB1`, as the driver does, and the supply kept that write at the bench.
- The Device section shows the firmware and hardware versions, the input
  voltage and the temperature, three rows, so that the side column holds
  them under the Settings section at 1200 x 740; the model and the limits
  are in the page's header, and the address is read at connect but not
  shown.
- Whether the front panel locks while the session is open is not known;
  the driver closes the session whenever the connection ends.
- The buzzer: the supply has a volume, not a buzzer switch, so the page
  has no Buzzer row.

## Sources and licenses

- fnirsi-dps-150 by cho45 (https://github.com/cho45/fnirsi-dps-150): the
  frame format, the registers, the state dump's offsets, the pushed frames
  and their period, the session, the echo of a write, and the example
  frames the tests pin, from its `dps-150.js` and its protocol document,
  FNIRSI_DPS-150_Protocol.md. License: MIT, as its `LICENSE` file states
  (read 2026-12-12). No code was ported from it.
- FNIRSI's Windows app for the DPS-150, analysed statically: the connect
  sequence (RTS asserted, the session, then reads of the address, the
  model, the firmware, the hardware and the dump), the metering frame, the
  maxima in the dump's tail, the steps of OTP and LVP, CC as 0 and CV as 1,
  the protection codes 1 to 5, and that it writes the brightness and only
  reads the volume. License: not stated in what was analysed. No code of
  it was copied.
- FNIRSI's user manual for the DPS-150 (not in this repository): the
  inputs, DC and Type-C, 5 to 32 V in its table but 5 to 30 V in its
  precautions ("the device may be damaged if the input voltage exceeds
  30V"), at most 5 A, step-down only, and not both inputs at once; the
  readback accuracy of ±(0.1 % + 10 mV) for the output voltage and
  ±(0.1 % + 5 mA) for the current to 3.5 A, which the bench comparisons
  in What was tested stay within; the menu ranges of OVP (0 to 30 V), OCP
  (0 to 5.1 A), OPP (0 to 150 W), OTP (0 to 99 degrees C) and LVP (0 to
  30 V), as the Settings use; REP, reverse connection, among the
  protections; the panel locked while a PC is connected; and that the
  metering's counters start again from zero when it is switched off and
  on.
- A state dump captured from an IPS3608, which has the same layout: the
  fixture `SAMPLE_DUMP` of `src/devices/fnirsi/model.rs`, copied as
  `IPS3608_DUMP` into `src/devices/fnirsi_dps150/model.rs`.
