<img src="docs/images/logo.svg" alt="benchControlPlatform logo" width="72">

# benchControlPlatform

A desktop app that controls bench instruments, and an open source base for
adding your own. It comes with four, the instruments this project started
with: an oscilloscope, two power supplies and a USB meter.

<img src="docs/images/scope.png" alt="The oscilloscope page in demo mode" width="720">

[![Pipeline][pipeline-badge]][pipelines]
[![License: MIT OR Apache-2.0][license-badge]](#license)

[pipeline-badge]: https://gitlab.com/commanderk33n/bench-control-platform/badges/dev/pipeline.svg
[pipelines]: https://gitlab.com/commanderk33n/bench-control-platform/-/pipelines
[license-badge]: https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg

## Add your instrument

The four instruments in the table below are examples: the ones on the
owner's bench. The aim of the project is that you add yours. What there is
to build on:

- Transports for TCP, serial ports and USB HID, and clients for SCPI and
  Modbus RTU.
- One supply page that serves every power supply: it draws what the
  supply's contract says it has (its fields, rows, memory slots and
  connection settings), so a new supply needs no page of its own. Another
  kind of instrument does.
- A profile engine that runs a Modbus RTU supply from one TOML file.
- The controls, the widgets and the trend plots of the pages.
- Demo mode, to look at a page without the instrument, and a test bench
  that runs the whole app on a page without a window.

There are three ways to add an instrument, and for each the first step is
[the recipe for adding a device](docs/contributing/adding-a-device.md#choose-the-way):
it says which way an instrument takes and leads, step by step, from its
page to the checks.

- A power supply that speaks Modbus RTU with plain registers is a profile,
  [way 1](docs/contributing/adding-a-device.md#way-1-a-profile): one file
  in `profiles/` that names its registers, scales and limits, and its page
  in `docs/devices/`. No code changes; the build checks the file. The
  HM310T runs from its profile `profiles/hanmatek-hm310t.toml`, the one to
  copy. [docs/profiles.md](docs/profiles.md) explains every key and what
  the app reads and writes.
- A supply with a protocol or timing of its own needs a driver,
  [way 2](docs/contributing/adding-a-device.md#way-2-a-driver): a folder in
  `src/devices/` that starts as a copy of the simulated supply
  `src/devices/sim_psu/`, which runs in memory without hardware
  ([its page](docs/devices/sim-psu.md)). To see it:
  `BCP_DEMO=1 BCP_DEVICES=sim-psu cargo run`.
- Every other instrument is an instrument of its own,
  [way 3](docs/contributing/adding-a-device.md#way-3-an-instrument-of-its-own):
  a new kind, such as a multimeter or an electronic load, a supply that the
  supply contract cannot carry, and also a second oscilloscope or USB power
  meter, since the scope's page and the meter's page each serve one
  device. The recipe has its steps too, but it is more work than a supply:
  it needs a worker and a page of its own, and it starts with a
  maintainer, in an issue, where you agree on its page's design before any
  code.

A new device starts as `experimental`, and the app starts an
`experimental` supply in readings only: it sends it no write until you
unlock control on its page. When a device counts as `verified`:
[CONTRIBUTING.md](CONTRIBUTING.md#devices). The files each way adds or
changes, and no others: [AGENTS.md](AGENTS.md#you-want-to-add-a-device).
How one supply reaches the screen, through the files that name it:
[docs/architecture.md](docs/architecture.md#how-a-supply-reaches-the-screen-the-ips3608).

The project is on its way to 1.0; the steps are on its
[roadmap](https://benchcontrolplatform.com/roadmap/). Until then the code an
instrument builds on changes with every step, so a merge request for an
instrument makes sense from 1.0 on. Before that, please request an instrument
in [an issue](CONTRIBUTING.md#issues). From 1.0 on, please send your
instrument back as a merge request, also when it is not finished: it is
welcome as `experimental`, and nobody has to integrate it a second time.

Works with a coding agent: point it at [AGENTS.md](AGENTS.md).

## Supported instruments

| Device | Kind | Transport | Status | Tested on |
|---|---|---|---|---|
| [Rigol DHO924S](docs/devices/rigol-dho924s.md) | oscilloscope | LAN, SCPI over TCP | `verified` | macOS 26.7.3; firmware 00.01.02, revision not recorded |
| [Hanmatek HM310T](docs/devices/hanmatek-hm310t.md) | power supply | USB serial, Modbus RTU | `verified` | macOS 26.7.3; revision and firmware not recorded |
| [FNIRSI IPS3608](docs/devices/fnirsi-ips3608.md) | power supply | USB CDC serial, FNIRSI binary protocol | `verified` | macOS 26.7.3; revision and firmware not recorded |
| [FNIRSI FNB58](docs/devices/fnirsi-fnb58.md) | USB power meter | USB HID | `verified` | macOS 26.7.3; revision and firmware not recorded |

These four are the examples: each shows one transport and protocol at work.
All four are `verified`: the project's owner runs each of them with the app.
When a device counts as `verified` is a rule of
[CONTRIBUTING.md](CONTRIBUTING.md#devices). The page of each of the four
lists the protocol, the timing, the limits and what is not supported or not
confirmed. The table lists only the four the app starts with; every other
device, such as the simulated supply `sim-psu`, has just its page in
[docs/devices/](docs/devices/).

## What it does

- One window with a fixed page per instrument. A tab bar shows the state and
  key values of every active instrument on every page (the four, unless
  `BCP_DEVICES` or the settings name others, at most five) and has "All
  outputs off" for the supplies.
- The oscilloscope page shows live waveforms with cursors and measurements,
  saves screenshots and waveform CSV files, and has a SCPI console. The
  supply pages set voltage, current and protection limits, switch the
  output, keep memory presets and draw a trend.
- The meter page streams voltage, current and power at 100 samples per
  second, adds up energy and capacity, and records every sample to a CSV
  file.

The app switches real power supplies, and it comes without any warranty
(see the [license](#license)).

## Try it without hardware

```bash
BCP_DEMO=1 cargo run
BCP_DEMO=mixed cargo run
BCP_DEMO=1 BCP_DEVICES=fnirsi-ips3608,fnirsi-fnb58 cargo run
BCP_DEMO=1 BCP_DEVICES=sim-psu cargo run
```

Demo mode fills the app with fixed sample data, reaches no instrument, and
neither reads nor writes the settings file. `mixed` shows a disconnected, a
failed and a missing instrument. `BCP_DEVICES` names the instruments that get
a tab, in tab order, by the ids their pages in `docs/devices/` have:
`rigol-dho924s`, `hanmatek-hm310t`, `fnirsi-ips3608`, `fnirsi-fnb58` and
`sim-psu`, the simulated supply, which gets a tab only when named. The
variables for the start page, the window size, a capture and the demo states
are in the [demo section of the manual](docs/manual/README.md#demo-mode), the
choice of instruments in [Active devices](docs/manual/README.md#active-devices).

## Build and run

```bash
git clone https://gitlab.com/commanderk33n/bench-control-platform.git
cd bench-control-platform
cargo run
```

Without `BCP_DEMO` the start is a normal one: it loads your
`settings.toml`, saves it when a setting changes and starts the workers of
the instruments that have a tab.

- Rust: stable, tested with 1.94.1.
- macOS: where the app is used and tested with the instruments.
- Linux: `sudo apt-get install pkg-config libudev-dev` (Debian names), and
  a C compiler such as `build-essential`, since `hidapi` compiles C code.
  Tried on 2026-11-14 at version 0.6.0: the build and the tests in the
  `rust:1.94.1` container (aarch64).
  Not tried: a system without a C compiler, starting the app on a Linux
  desktop, and the instruments, which need permissions for serial ports
  (the group `dialout`) and the FNB58 (a udev rule). Details:
  [docs/platforms.md](docs/platforms.md).
- Windows: not supported.

How each page works, the settings file and the hardware tests are in the
[manual](docs/manual/README.md).

## Screenshots

<img src="docs/images/supply.png" alt="The IPS3608 supply page in demo mode" width="720">

A supply page: readouts, setpoints, protection, memory presets and the trend.

<img src="docs/images/meter.png" alt="The FNB58 meter page in demo mode" width="720">

The meter page: three trend strips, session totals and a running recording.

<img src="docs/images/mixed.png" alt="The HM310T page with mixed states in demo mode" width="720">

The tab bar with mixed states: a disconnected, a failed and a missing instrument.

## How it is built

Rust 2024 with eframe and egui 0.31, drawn with wgpu. Seven layers:

- `src/transport/`: TCP, serial ports and USB HID.
- `src/protocol/`: SCPI, Modbus RTU and the two FNIRSI formats.
- `src/devices/<device>/`: model and driver of each instrument (the HM310T's
  profile is in `profiles/`), the worker thread of the scope and the meter.
- `src/kinds/`: the supply contract, which every supply driver implements,
  the supply worker, one thread per supply, and the profile engine, which
  runs a supply from its profile.
- `src/app/`: the shell (one instrument per active device, the settings
  file, demo mode).
- `src/ui/console/`: the pages, each instrument next to its page, the tab
  bar, the status bar, the theme.
- `src/core/`: the settings file, the log, the worker handle and shared
  types.

Outside demo mode each active instrument has a worker thread that does the
blocking I/O. The UI sends the worker commands over a channel and drains
its events every frame, so the UI thread never talks to an instrument.
More in [docs/architecture.md](docs/architecture.md).

## License

`MIT OR Apache-2.0`: either the [MIT license](LICENSE-MIT) or the
[Apache License, Version 2.0](LICENSE-APACHE), at your option.
Contributions are licensed the same way, as
[CONTRIBUTING.md](CONTRIBUTING.md#license) says.

## Credits

- Fonts: Inter and JetBrains Mono, both under the SIL Open Font License
  1.1; versions and sources in
  [assets/fonts/README.md](assets/fonts/README.md), the license texts next
  to the fonts.
- Protocols: the sources of each instrument's protocol, and their licenses,
  are on its page in [docs/devices/](docs/devices/).
