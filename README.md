# homeControlPlatform

`homeControlPlatform` is a Rust/egui desktop application for controlling bench
instruments, built as the first real product inside the broader
`instrumentControlPlatform` effort.

Focused and macOS-first. Provides a usable bench tool for two devices:

- **Rigol DHO924S** oscilloscope over LAN / SCPI
- **Hanmatek HM310T** laboratory power supply over USB serial / Modbus RTU

## Features

### Rigol DHO924S

- TCP connection with configurable host, port, and timeout
- Identity, channel, trigger, timebase, and measurement readouts
- **In-app screenshot preview** — fetch the live oscilloscope screen, decode PNG,
  and display it directly in the app
- Manual and auto-refresh preview modes (2-second polling)
- Save preview to PNG file
- Screenshot and waveform CSV export via file dialog
- SCPI debug console with command history and Enter key auto-detection
- Full status refresh on demand

### Hanmatek HM310T

- Serial port scanning and manual entry
- Configurable baud, slave address, and timeout
- Live polling of measured voltage, current, and power (500ms interval)
- Prominent output ON/OFF state display with intentional toggle controls
- Voltage and current setpoint controls with explicit Apply actions
- OVP and OCP protection threshold controls
- Protection status and OPP readout
- Live measurement cards with large-format readouts

### Application

- Sidebar navigation with connection status indicators
- Overview dashboard with device summary cards and recent activity
- Structured log viewer with level-colored entries
- Dark professional theme with consistent card/section styling
- Settings persistence (TOML) — last host, port, selected page, export directory
- Non-blocking device communication via worker threads

## Screenshot Preview

The Rigol page features a first-class screenshot preview:

1. Click **Capture** to fetch the current oscilloscope screen via `:DISPlay:DATA?`
2. The worker thread retrieves the PNG binary block over SCPI
3. The PNG is decoded using the `image` crate and uploaded as an egui texture
4. The preview displays in the central content area with proper aspect ratio
5. **Auto-refresh** polls every 2 seconds when enabled
6. **Save PNG** writes the cached image data to disk via native file dialog
7. Status indicators show whether the preview is current, loading, or errored
8. The last good preview is cached and remains visible across refreshes

## Architecture

```
src/
├── main.rs              # Window launch and tracing setup
├── app/
│   └── mod.rs           # App state, event loop, screenshot decode, shell layout
├── ui/
│   ├── theme.rs         # Color palette, section/card/metric helpers
│   ├── overview.rs      # Dashboard page
│   ├── rigol.rs         # Oscilloscope page with screenshot preview
│   ├── hanmatek.rs      # Power supply page
│   └── logs.rs          # Log viewer page
├── core/
│   ├── types.rs         # AppTab, ConnectionState
│   ├── settings.rs      # TOML persistence
│   └── logging.rs       # LogStore ring buffer
├── devices/
│   ├── mod.rs           # Device descriptors and capability tags
│   ├── rigol/
│   │   ├── model.rs     # Snapshot, identity, field types
│   │   ├── driver.rs    # SCPI command implementations
│   │   └── runtime.rs   # Worker thread, command/event channels
│   └── hanmatek/
│       ├── model.rs     # Snapshot, protection status
│       ├── driver.rs    # Modbus register operations
│       └── runtime.rs   # Worker thread with live polling
├── protocol/
│   ├── scpi.rs          # SCPI text/binary query client
│   └── modbus.rs        # Modbus RTU with CRC-16
└── transport/
    ├── tcp.rs           # TCP connection with timeout
    └── serial.rs        # Serial port abstraction
```

Device runtimes each run in dedicated worker threads communicating via
crossbeam channels. The UI thread never blocks on device I/O.

## Build and Run

Requires the stable Rust toolchain:

```bash
cargo run
```

Development:

```bash
cargo fmt
cargo check
cargo test
```

## Current Limitations

- macOS is the only tested target
- Rigol discovery is manual host/IP entry only
- Rigol status refresh is manual (not continuously polled)
- Screenshot preview fetches are sequential (UI stays responsive but preview
  updates one at a time)
- Hanmatek OPP remains read-only (register scaling is provisional)
- No raw register write UI exposed by design

## Future Direction — instrumentControlPlatform

This app is designed as the clean baseline for a larger multi-device,
multi-platform instrument control platform. The current code already separates:

- UI rendering from app state
- Device-specific logic from transport/protocol layers
- Runtime threading from UI concerns

Future expansion areas:

- Additional instrument families and protocols
- Automatic network/USB discovery
- Waveform visualization in-app
- Session recording and playback
- Multi-platform packaging (Linux, Windows)
- Plugin/extension architecture
