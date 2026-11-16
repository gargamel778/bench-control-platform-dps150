# Contributing to benchControlPlatform

benchControlPlatform is a desktop app that controls bench instruments: an
oscilloscope, power supplies and a USB meter.

## Your instrument

The project is on its way to 1.0; the
[README](README.md#add-your-instrument) links its roadmap. Until then the
code an instrument builds on changes with every step, so a merge request for
an instrument makes sense from 1.0 on. Before that, please request an
instrument in an issue, with the `Instrument-request` template under
[Issues](#issues).

From 1.0 on, if you integrate an instrument, in a fork or just for yourself,
please send it as a merge request, also when it is not finished. An
unfinished device is welcome as `experimental`, and nobody has to integrate
the same instrument a second time. The license does not require this; we ask
for it.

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
  status is set in review. A device without an instrument, such as
  `sim-psu`, is `simulated`.
- A change to the registers or the writes of a `verified` device needs that
  evidence again, with the `Device` template, or sets its status back to
  `experimental`: no test can tell whether the instrument still agrees.
- A supply with the status `experimental` starts in readings only: the app
  reads it and sends it no write until the user unlocks control on its
  page, at the bench. The unlock is kept until the profile's values or the
  driver's `revision` change.
- The author of a change to the writes of a supply's driver raises the
  `revision` in its `ENTRY`, which starts at 1.
- Every `verified` driver has at least one test built from bytes captured
  from its instrument. The example is `accepts_info_report_captured_from_fnb58`
  in `src/protocol/fnb58.rs`. An `experimental` driver written without the
  instrument tests the bytes its protocol document gives and says so in its
  tests' names ([Names](docs/contributing/code-style.md#names)).
- A profile has no test of its own: `every_profile_runs_through_the_worker`
  runs every profile through the supply worker against a fake. Its
  captured bytes are the app's debug log of one session with the
  instrument
  (`RUST_LOG=bench_control_platform::protocol::modbus=debug BCP_DEVICES=<id> cargo run`),
  in the merge request, as
  [docs/profiles.md](docs/profiles.md#from-experimental-to-verified) says.
- A new device brings its page `docs/devices/<id>.md`. Under the README link
  at its top comes a table of one row: maker, model, kind, status and
  transport, as the device's entry in the list has them; a test compares
  the two. The README's table of
  [supported instruments](README.md#supported-instruments) lists only the
  four the app starts with, so a new device adds no row there.
- A profile's merge request has two files, `profiles/<id>.toml` and its
  page, and changes nothing else.
- A driver's merge request adds its folder in `src/devices/`, its page and
  two lines in `src/devices/mod.rs`, its `pub mod` and its `ENTRY` in the
  device list, which is kept in the order of the ids, and changes no other
  central file.
- The maintainer adds a new device's line to `CHANGELOG.md` when merging,
  so that two open merge requests do not conflict.
- Protocol knowledge taken from another project is credited in the device's
  page, in its section "Sources and licenses". Code is ported only from a
  source whose license allows its use under this project's license.

A power supply that speaks Modbus RTU with plain registers is a profile:
copy `profiles/hanmatek-hm310t.toml`, the HM310T's, as
[docs/profiles.md](docs/profiles.md) says. A supply with a protocol of its
own is a driver: copy the simulated supply in `src/devices/sim_psu/`, as
[AGENTS.md](AGENTS.md#you-want-to-add-a-device) says. Its `mod.rs` holds
its entry in the device list, `model.rs` the supply in memory, `driver.rs`
its `INFO`, its `connect` and its implementation of the supply contract
`SupplyDriver`, and `demo.rs` its demo data. The IPS3608 keeps that
contract code in `supply.rs`, next to a `driver.rs` that speaks its
protocol. Either way, set the status of the copy to `experimental`
(`status = "experimental"` in a profile, `Status::Experimental` in a
driver's `ENTRY`): the HM310T's profile is `verified` and `sim-psu` is
`simulated`, and only an `experimental` supply starts in readings only.

To be honest about the rest: a new kind of instrument needs more than a
supply, and so does another oscilloscope or meter: a page of its own with
its instrument next to it, a `Kind` in the device list, one line in the
shell that builds its instrument, and its demo states. Making that as easy
as a supply is planned, and so is a guide for it.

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
