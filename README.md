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

The protocol, the transport, the timing and the limits of each instrument,
and where that knowledge comes from, are on its page in `docs/devices/`:
[Rigol DHO924S](docs/devices/rigol-dho924s.md),
[Hanmatek HM310T](docs/devices/hanmatek-hm310t.md),
[FNIRSI IPS3608](docs/devices/fnirsi-ips3608.md),
[FNIRSI FNB58](docs/devices/fnirsi-fnb58.md).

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
- What each instrument does not support or has not confirmed is listed on
  its page: [Rigol DHO924S](docs/devices/rigol-dho924s.md),
  [Hanmatek HM310T](docs/devices/hanmatek-hm310t.md),
  [FNIRSI IPS3608](docs/devices/fnirsi-ips3608.md),
  [FNIRSI FNB58](docs/devices/fnirsi-fnb58.md)
- Packaging and installers are not implemented yet
