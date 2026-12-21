<img src="docs/images/logo.svg" alt="benchControlPlatform logo" width="72">

# benchControlPlatform

A desktop app that controls bench instruments, and an open source base for
adding your own. It comes with five, the instruments on the maintainer's
bench: an oscilloscope, two power supplies, a USB meter and a bench
multimeter. This fork of
[benchControlPlatform](https://gitlab.com/commanderk33n/bench-control-platform)
adds the FNIRSI DPS-150 power supply, as `experimental`.

<img src="docs/images/scope.png" alt="The oscilloscope page in demo mode" width="720">

[![Checks][checks-badge]][checks]
[![License: MIT OR Apache-2.0][license-badge]](#license)

[checks-badge]: https://github.com/gargamel778/bench-control-platform-dps150/actions/workflows/checks.yml/badge.svg
[checks]: https://github.com/gargamel778/bench-control-platform-dps150/actions/workflows/checks.yml
[license-badge]: https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg

Website of the original project:
[benchcontrolplatform.com](https://benchcontrolplatform.com)

## Before you connect a supply

This fork is not made by FNIRSI or by the benchControlPlatform project,
and it comes without any warranty, as the [license](#license) says. You
use it at your own risk.

- The DPS-150 support is `experimental`. It was written, largely with an
  AI coding assistant, from a community reference and from a static
  analysis of FNIRSI's Windows app. It was tried on one DPS-150, firmware
  V1.2: its readings, a write of each of its five settings and back, and
  from the app, CV, CC, a trip of each protection, the sequences, the
  presets, metering and CSV files into a 33 ohm load, up to 1 A into a
  4.7 ohm load and up to 5 A and 67 W into an electronic load, its voltage
  against an INA226 to a few millivolts less the leads' drop and its
  current against the electronic load to 7 mA:
  [What was tested](docs/devices/fnirsi-dps150.md#what-was-tested).
- Its page starts in readings only. Unlock lets the app write to the
  supply.
- A wrong setting can damage what is connected to the output. Before you
  switch the output on, set the voltage, the current limit, OVP, OCP and
  OPP for your load, and keep the supply's own output button within reach.
- Disconnect and closing the app leave the output as it is.

## Add your instrument

The first five instruments in the table below are examples: the ones on
the maintainer's bench. The aim of the project is that you add yours.
What there is to build on:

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
  [way 1](docs/contributing/adding-a-device.md#way-1-a-profile): one TOML
  file in [the profile format](docs/profiles.md), no code.
- A supply with a protocol or timing of its own needs a driver,
  [way 2](docs/contributing/adding-a-device.md#way-2-a-driver): a folder in
  `src/devices/`, from a copy of [the simulated supply](docs/devices/sim-psu.md).
- Every other instrument is an instrument of its own,
  [way 3](docs/contributing/adding-a-device.md#way-3-an-instrument-of-its-own),
  such as a multimeter or a second oscilloscope; it starts in an issue,
  with a maintainer.

A new device starts as `experimental`, a supply in readings only; the
status rules: [CONTRIBUTING.md](CONTRIBUTING.md#devices). The files each
way adds or changes, and no others:
[AGENTS.md](AGENTS.md#you-want-to-add-a-device).
How one supply reaches the screen, through the files that name it:
[docs/architecture.md](docs/architecture.md#how-a-supply-reaches-the-screen-the-ips3608).

Please send your instrument back as a merge request, also when it is not
finished: it is welcome as `experimental`, and nobody has to integrate it
a second time ([CONTRIBUTING.md](CONTRIBUTING.md#your-instrument)). An
instrument you would like but cannot add yourself: request it in
[an issue](CONTRIBUTING.md#issues).

Works with a coding agent: point it at [AGENTS.md](AGENTS.md).

## Supported instruments

| Device | Kind | Transport | Status | Tested on |
|---|---|---|---|---|
| [Rigol DHO924S](docs/devices/rigol-dho924s.md) | oscilloscope | LAN, SCPI over TCP | `verified` | macOS 26.7.3; firmware 00.01.05, revision not recorded |
| [Hanmatek HM310T](docs/devices/hanmatek-hm310t.md) | power supply | USB serial, Modbus RTU | `verified` | macOS 26.7.3; revision and firmware not recorded |
| [FNIRSI IPS3608](docs/devices/fnirsi-ips3608.md) | power supply | USB CDC serial, FNIRSI binary protocol | `verified` | macOS 26.7.3; revision and firmware not recorded |
| [FNIRSI FNB58](docs/devices/fnirsi-fnb58.md) | USB power meter | USB HID | `verified` | macOS 26.7.3; revision and firmware not recorded |
| [Rigol DM858](docs/devices/rigol-dm858.md) | bench multimeter | LAN, SCPI over TCP | `verified` | macOS 26.7.3; firmware 00.01.00.00.22, revision not shown by the multimeter |
| [FNIRSI DPS-150](docs/devices/fnirsi-dps150.md) | power supply | USB CDC serial, FNIRSI binary protocol | `experimental` | macOS 27.2; firmware V1.2, hardware V1.0; CV, CC, the five trips, sequences, presets and metering into a 33 ohm load up to 12.8 V and 4.9 W into 4.7 ohm up to 1.000 A and into an electronic load up to 5 A and 67 W; voltage within 10 mV of an INA226, less the leads' drop; current within 7 mA of the electronic load |

The first five are the examples: each shows one transport and protocol at
work. All five are `verified`: the maintainer runs each of them with the
app. When a device counts as `verified` is a rule of
[CONTRIBUTING.md](CONTRIBUTING.md#devices). The page of each device lists
the protocol, the timing, the limits and what is not supported or not
confirmed. The table lists every `verified` device, and this fork's FNIRSI
DPS-150, which is `experimental`: it was written from a community reference
and FNIRSI's Windows app without the instrument, and it starts in readings
only. The first four are the tabs the app starts with; the DM858 and the
DPS-150 get a tab when `BCP_DEVICES` or the settings name them. Every other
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
  output, keep memory presets and draw a trend; they run a list of steps
  or a sweep of the voltage or the current without switching the output,
  save the trend's readings to a CSV file and record every reading to one,
  and set what a supply declares besides, such as the DPS-150's OTP, LVP,
  brightness, volume and metering.
- The meter page streams voltage, current and power at 100 samples per
  second, adds up energy and capacity, and records every sample to a CSV
  file.
- The multimeter page reads a Rigol DM858 over LAN twice a second: the
  reading with its function, range and rate, statistics and a trend. It
  sets function, range and rate from the first click, has a SCPI console
  and takes the multimeter's keys back with Remote; the DM858 is
  `verified`, and a multimeter with the status `experimental` would start
  locked, behind Unlock. The DM858 is not one of the four the app starts
  with and gets a tab when `BCP_DEVICES` or the settings name it.

The app switches real power supplies, and it comes without any warranty
(see the [license](#license)).

## Try it without hardware

```bash
BCP_DEMO=1 cargo run
BCP_DEMO=mixed cargo run
BCP_DEMO=1 BCP_DEVICES=fnirsi-ips3608,fnirsi-fnb58 cargo run
BCP_DEMO=1 BCP_DEVICES=sim-psu cargo run
BCP_DEMO=1 BCP_DEVICES=fnirsi-dps150 cargo run
```

Demo mode fills the app with fixed sample data, reaches no instrument, and
neither reads nor writes the settings file. `mixed` shows a disconnected, a
failed and a missing instrument. `BCP_DEVICES` names the instruments that get
a tab, in tab order, by their ids. A device's id is the name of its page in
[docs/devices/](docs/devices/) without `.md`, such as `fnirsi-ips3608`; a
device outside the four the app starts with, such as the DM858, the
DPS-150 or `sim-psu`, the simulated supply, gets a tab only when named.
The variables for the start page, the window size, a capture and the demo
states are in the [demo section of the manual](docs/manual/README.md#demo-mode), the
choice of instruments in [Active devices](docs/manual/README.md#active-devices).

## Build and run

```bash
git clone https://github.com/gargamel778/bench-control-platform-dps150.git
cd bench-control-platform-dps150
cargo run
```

Without `BCP_DEMO` the start is a normal one: it loads your
`settings.toml`, saves it when a setting changes and starts the workers of
the instruments that have a tab.

On macOS, `scripts/macos-app.sh --install` builds the release, wraps it in
`benchControlPlatform.app` with the app icon, signs it for this Mac only and
puts it in `/Applications`; without `--install` it leaves the app in
`target/macos/`. The app uses the same `settings.toml`: to open it on the
DPS-150 alone, set `active_devices = ["fnirsi-dps150"]` there
([Active devices](docs/manual/README.md#active-devices)).

- Rust: stable, tested with 1.94.1.
- macOS: where the app is used and tested with the instruments.
- Linux: `sudo apt-get install pkg-config libudev-dev` (Debian names), and
  a C compiler such as `build-essential`, since `hidapi` compiles C code.
  Tried by hand on 2026-11-14 at version 0.6.0: the build and the tests
  in the `rust:1.94.1` container (aarch64). The pipeline runs the
  [four checks](docs/contributing/testing.md#the-four-checks) in that
  Debian image at every push; in this fork, GitHub Actions runs the same
  jobs (`.github/workflows/checks.yml`).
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
  profile is in `profiles/`), the worker thread of the scope, the meter and
  the multimeter.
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

- Contributors: gargamel778, the save dialog that no longer blocks a
  frame
  ([merge request 16](https://gitlab.com/commanderk33n/bench-control-platform/-/merge_requests/16)).
  How a contribution is credited:
  [CONTRIBUTING.md](CONTRIBUTING.md#credit).
- Fonts: Inter and JetBrains Mono, both under the SIL Open Font License
  1.1; versions and sources in
  [assets/fonts/README.md](assets/fonts/README.md), the license texts next
  to the fonts.
- Protocols: the sources of each instrument's protocol, and their licenses,
  are on its page in [docs/devices/](docs/devices/).
