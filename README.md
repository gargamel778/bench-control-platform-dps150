# benchControlPlatform

`benchControlPlatform` is a Rust + egui desktop application for controlling bench
instruments from a single UI. The current implementation is optimized for a
small lab workflow and uses dedicated worker threads so the interface stays
responsive while devices are polled over LAN and serial links.

Today the project supports:

- Rigol DHO924S oscilloscope over TCP/SCPI
- Hanmatek HM310T power supply over USB serial/Modbus RTU
- FNIRSI IPS3608 power supply over USB CDC (FNIRSI binary protocol)
- FNIRSI FNB58 USB power meter over USB HID

The repository is also structured as a foundation for adding more instruments
and expanding beyond the currently tested macOS setup.

## Current Features

The features of each instrument and how its page works are described in
the [manual](docs/manual/README.md).

### FNIRSI IPS3608

The IPS3608 shares FNIRSI's DPS-150 frame format (`F1`/`F0` header, float32
little-endian values, 8-bit additive checksum). The app polls the `0xFF`
full-state dump every 500 ms and closes the PC session on disconnect so the
front panel is released.

### FNIRSI FNB58

The FNB58 is a composite USB device (mass storage, CDC, HID); only the
64-byte HID reports carry measurements. The app sends a single `0x82` start
request and a `0x83` keepalive every second. Every write comes at least
100 ms after the previous one, also when that one went to an earlier
connection (before a disconnect, a reconnect or a failed connect). It never
sends the `0x81` probe that other tools use: on the tested meter, `0x81`
followed by back-to-back requests froze the firmware until a power cycle.

## Build and Run

Stable Rust is enough for local development. On Linux the build also needs
`pkg-config` and `libudev-dev` (Debian package names); see
[docs/platforms.md](docs/platforms.md).

```bash
cargo run
```

Useful development checks:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny check licenses
```

`cargo deny` is a tool of its own (`cargo install cargo-deny --locked`).

Demo mode, which shows the app without instruments, the settings file and
the hardware tests are described in the [manual](docs/manual/README.md).

## Architecture Summary

- `src/app/`: central app state, event draining, screenshot decode, and refresh logic
- `src/ui/console/`: the interface (tab bar, status bar, pages, theme)
- `src/devices/`: device-specific models, drivers, and runtimes
- `src/protocol/`: reusable SCPI, Modbus, and FNIRSI framing/parsing helpers
- `src/transport/`: TCP, serial, and USB HID transport implementations
- `src/core/`: settings, logging, and shared UI/application types

Each device runtime owns a worker thread. The UI sends commands over channels,
the worker performs blocking I/O, and the UI consumes events on the next frame.

## Current Limitations

- macOS is where the app is used with the instruments. On Linux it builds
  and passes its tests (in an aarch64 container), but it was neither started
  nor tried with instruments. Windows is not supported. See
  [docs/platforms.md](docs/platforms.md)
- Rigol discovery is manual host/IP entry only
- Hanmatek support assumes the current HM310T register map
- OPP and protection bit decoding are still provisional
- IPS3608 CC/CV and protection codes follow the DPS-150 mapping; only the
  idle (CV, no trip) values have been observed on hardware
- Rigol status refresh is read-heavy and reconnects per operation by design
- FNB58: only the first attached meter is used; tested on one meter (firmware
  version not read). The protocol stays unverified for the FNB48/FNB48S/C1,
  so they are not detected. Totals live in the app, not on the meter, and
  restart on every connect
- Packaging and installers are not implemented yet
