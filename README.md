# homeControlPlatform

`homeControlPlatform` is the first real Rust/egui desktop app inside the broader
`instrumentControlPlatform` effort.

This version is intentionally focused and macOS-first. It provides a usable bench
tool for the two devices currently in scope:

- Rigol DHO924S oscilloscope over LAN / SCPI
- Hanmatek HM310T laboratory power supply over USB serial / Modbus RTU

## Current Scope

### Rigol DHO924S

- manual host/IP, port, and timeout configuration
- connect and disconnect workflow
- basic identity and connection status
- manual status refresh
- channel, trigger, and timebase readout
- SCPI debug console with command history
- screenshot export
- waveform CSV export

### Hanmatek HM310T

- serial port refresh and selection
- connect and disconnect workflow
- live polling of display and setpoint values
- output on/off control
- voltage and current setpoint writes
- OVP and OCP writes
- protection and OPP readout

## Architecture

The app is structured as a small real application, not a throwaway prototype:

- `src/main.rs`
  - tracing setup and native window launch
- `src/app`
  - global app state, tab shell, event draining, persistence glue
- `src/ui`
  - page rendering and shared theme helpers
- `src/core`
  - settings persistence, shared app types, in-app log store
- `src/devices`
  - device descriptors plus Rigol and Hanmatek models, drivers, and runtimes
- `src/transport`
  - TCP and serial transport implementations
- `src/protocol`
  - SCPI and Modbus protocol handling

The device runtimes each run in their own worker thread so the egui UI stays
responsive while devices are polling, timing out, or exporting data.

## Relationship To The Future instrumentControlPlatform

This app is meant to become the clean baseline for a larger multi-device and
multi-platform instrument control platform.

The current code already separates:

- UI concerns
- app/runtime state
- device-specific logic
- transport and protocol layers

That should make future expansion feel like an additive refactor instead of a
rewrite.

What is intentionally not in v1:

- automatic network discovery
- generic plugin loading
- community extension APIs
- broader device family support
- non-macOS UX polish and packaging

## Build and Run

Install the stable Rust toolchain, then run:

```bash
cargo run
```

For verification during development:

```bash
cargo fmt
cargo check
cargo test
```

## Current Limitations

- macOS is the only intended target for this first real app
- Rigol discovery is manual host/IP entry only
- Rigol status refresh is manual rather than continuously polled
- Hanmatek OPP remains read-only in the GUI because prototype scaling is still provisional
- no raw register write UI is exposed by design

