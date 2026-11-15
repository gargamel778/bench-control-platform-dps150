# Contributing to benchControlPlatform

benchControlPlatform is a desktop app that controls bench instruments: an
oscilloscope, power supplies and a USB meter.

## Please send your instrument back

If you integrate an instrument, in a fork or just for yourself, please send
it as a merge request, also when it is not finished. An unfinished device is
welcome as `experimental`, and nobody has to integrate the same instrument a
second time. The license does not require this; we ask for it.

## Before a merge request

Building, running and the demo mode, which needs no instrument, are
described in the README. Before you open a merge request, make sure that
these four pass:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny check licenses
```

`cargo deny` is a tool of its own (`cargo install cargo-deny --locked`).
The pipeline runs the same four, and each of them has to pass.

Contributions made with an AI agent are welcome. The rule is the same for
everybody: a new device needs somebody who ran it on the hardware. An agent
starts at [AGENTS.md](AGENTS.md).

## Devices

- A device is `verified` when its merge request has everything the `Device`
  merge request template asks for, otherwise it is `experimental`. The
  status is set in review.
- Every driver has at least one test built from bytes captured from the real
  instrument. The example is `accepts_info_report_captured_from_fnb58` in
  `src/protocol/fnb58.rs`.
- A new device brings its page in `docs/devices/` and its row in the
  README's table of [supported instruments](README.md#supported-instruments).
- Protocol knowledge taken from another project is credited in the device's
  page, in its section "Sources and licenses". Code is ported only from a
  source whose license allows its use under this project's license.

To be honest about the state: a power supply needs no central file, only its
folder in `src/devices/` with a driver for `SupplyDriver`, its page in
`docs/devices/` and two lines in `src/devices/mod.rs`, as
[AGENTS.md](AGENTS.md#you-want-to-add-a-device) says. Another kind of
instrument still means changes in several central files: the app's shell
wires the oscilloscope and the meter itself until milestone 5. A guide is
planned.

## Issues

Open an issue with one of the templates:

- `Bug`: something does not work as expected.
- `Instrument-request`: an instrument you would like to see supported.

The labels and what they mean:

- `device wanted`: a request for an instrument nobody works on yet.
- `good first issue`: small, self-contained, and needs no hardware.
- `needs hardware test`: a change that waits for somebody to run it on the
  instrument.

## License

benchControlPlatform is licensed under either the MIT license
(`LICENSE-MIT`) or the Apache License, Version 2.0 (`LICENSE-APACHE`), at
your option. For users this means: do with the code whatever you want, and
keep the license notice.

There is no agreement to sign. Unless you explicitly state otherwise, any
contribution intentionally submitted for inclusion in the work by you, as
defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.

## Code of conduct

Everybody who takes part follows the [code of conduct](CODE_OF_CONDUCT.md).
