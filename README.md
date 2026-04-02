# homeControlPlatform

`homeControlPlatform` is a Rust + egui desktop application for controlling bench
instruments from a single UI. The current implementation is optimized for a
small lab workflow and uses dedicated worker threads so the interface stays
responsive while devices are polled over LAN and serial links.

Today the project supports:

- Rigol DHO924S oscilloscope over TCP/SCPI
- Hanmatek HM310T power supply over USB serial/Modbus RTU

The repository is also structured as a foundation for adding more instruments
and expanding beyond the currently tested macOS setup.

## Current Features

### Rigol DHO924S

- Connect over LAN with configurable host, port, and timeout
- Refresh identity, trigger, timebase, channel, and measurement state
- Capture and preview screenshots in-app
- Export screenshots and waveform CSV files
- Fetch and render live waveforms with multi-channel visibility
- Use interactive time and voltage cursors for waveform inspection
- Send raw SCPI commands through the debug console
- Run, stop, single, autoset, and trigger acquisition commands

### Hanmatek HM310T

- Scan serial ports or enter the port manually
- Configure baud rate, slave address, and timeout
- Poll measured voltage, current, and power continuously
- Toggle the output state intentionally from the UI
- Apply voltage, current, OVP, and OCP setpoints
- Inspect basic protection and communication state

## Build and Run

Stable Rust is enough for local development.

```bash
cargo run
```

Useful development checks:

```bash
cargo fmt --check
cargo check
cargo test
```

## Settings and Local State

The app stores persistent settings in `settings.toml` under the OS config
directory.

- macOS: `~/Library/Application Support/homeControlPlatform/settings.toml`
- Linux: typically `~/.config/homeControlPlatform/settings.toml`

Persisted values include the selected tab, Rigol connection defaults, Hanmatek
serial defaults, measurement slot configuration, waveform polling rate, and the
last export directory.

## Architecture Summary

- `src/app/`: central app state, event draining, screenshot decode, and refresh logic
- `src/ui/`: egui rendering for overview, device pages, logs, and theme helpers
- `src/devices/`: device-specific models, drivers, and runtimes
- `src/protocol/`: reusable SCPI and Modbus framing/parsing helpers
- `src/transport/`: TCP and serial transport implementations
- `src/core/`: settings, logging, and shared UI/application types

Each device runtime owns a worker thread. The UI sends commands over channels,
the worker performs blocking I/O, and the UI consumes events on the next frame.

## Documentation

- [`docs/architecture.md`](./docs/architecture.md) for the overall system layout
- [`docs/implementation-reference.md`](./docs/implementation-reference.md) for module and function-level implementation notes
- [`docs/adding-devices.md`](./docs/adding-devices.md) for the exact new-device integration workflow
- [`docs/platform-notes.md`](./docs/platform-notes.md) for macOS and Linux development notes
- [`docs/development-workflow.md`](./docs/development-workflow.md) for local development expectations
- [`docs/roadmap.md`](./docs/roadmap.md) for the proposed roadmap

## Current Limitations

- macOS is the only platform tested so far
- Rigol discovery is manual host/IP entry only
- Hanmatek support assumes the current HM310T register map
- OPP and protection bit decoding are still provisional
- Rigol status refresh is read-heavy and reconnects per operation by design
- Packaging and installers are not implemented yet
