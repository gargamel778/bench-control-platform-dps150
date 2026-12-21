# Contributing to benchControlPlatform

benchControlPlatform is a desktop app that controls bench instruments, an
oscilloscope, power supplies, a USB meter and a bench multimeter today, and
an open source base for adding your own. The maintainer's five instruments
are examples; most of what follows is about adding yours.

## Your instrument

If you integrate an instrument, in a fork or just for yourself, please
send it as a merge request, also when it is not finished. An unfinished
device is welcome as `experimental`, and nobody has to integrate the same
instrument a second time. The license does not require this; we ask for
it.

An instrument you would like to see supported but cannot add yourself:
request it in an issue, with the `Instrument-request` template under
[Issues](#issues).

## Before a merge request

Building, running and the demo mode, which needs no instrument, are
described in the README. Before you open a merge request, make sure that
these four pass:

```bash
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo deny check licenses
```

`cargo deny` is a tool of its own (`cargo install cargo-deny --locked`).
The pipeline runs the same four, in this form, and each of them has to
pass; [testing.md](docs/contributing/testing.md#the-four-checks) says what
they cover. How a commit message and a merge request look:
[the code style](docs/contributing/code-style.md#commits-and-merge-requests).

Contributions made with an AI agent are welcome, under the same
[rules for devices](#devices) as everybody's. An agent starts at
[AGENTS.md](AGENTS.md).

## Devices

The steps of adding a device, way by way, are in
[the recipe](docs/contributing/adding-a-device.md#choose-the-way): a
profile for a power supply that speaks Modbus RTU with plain registers, a
driver for a supply with a protocol or timing of its own, and an instrument
of its own for everything else, also for a supply that the supply contract
cannot carry. The files each way adds or changes, and no others:
[AGENTS.md](AGENTS.md#you-want-to-add-a-device).

- A device is `verified` when its merge request has everything the
  template `.gitlab/merge_request_templates/Device.md` asks for, otherwise
  it is `experimental`. The status is set in review. A device without an
  instrument, such as `sim-psu`, is `simulated`.
- A `verified` device's page compares each value it shows and each value
  it writes with a reference at the instrument, as
  [the recipe](docs/contributing/adding-a-device.md#from-experimental-to-verified)
  says; captured bytes alone confirm the form of a reply, not its unit or
  scale. The four instruments the project started with were `verified`
  before this rule, since the maintainer runs each of them with the app:
  the pages of the DHO924S and the HM310T record a part of such a
  comparison, the pages of the IPS3608 and the FNB58 none yet. The DM858's
  page shows what the comparison looks like.
- A change to the registers or the writes of a `verified` device needs that
  evidence again, with the `Device` template, or sets its status back to
  `experimental`: no test can tell whether the instrument still agrees.
- A supply with the status `experimental` starts in readings only: the app
  reads it and sends it no write until the user unlocks control on its
  page, at the bench. The unlock is kept until the profile's values or the
  driver's `revision` change. A multimeter with the status `experimental`
  starts locked in the same way: no write and no line of its console
  leaves the app until the user unlocks control on its page, and the
  unlock is kept until `WRITES_REVISION` changes. The DM858 is `verified`,
  so its page sets from the first click.
- The author of a change to the writes of a supply's driver raises the
  `revision` in its `ENTRY`, which starts at 1; the author of a change to
  the multimeter's writes raises `WRITES_REVISION` in
  `src/devices/rigol_dm858/model.rs`, which starts at 1 too.
- Every `verified` driver has at least one test built from bytes captured
  from its instrument, but the oscilloscope's (`src/devices/rigol/`),
  which has none yet. The example is `accepts_info_report_captured_from_fnb58`
  in `src/protocol/fnb58.rs`. An `experimental` driver written without the
  instrument tests the bytes its protocol document gives and says so in its
  tests' names ([Names](docs/contributing/code-style.md#names)).
- A profile has no test of its own, so its captured bytes are the app's
  debug log of one session with the instrument, in the merge request; how
  to make it:
  [docs/profiles.md](docs/profiles.md#from-experimental-to-verified).
- A new device brings its page `docs/devices/<id>.md`, with the head table
  and the eight sections of the skeleton in
  [the recipe](docs/contributing/adding-a-device.md#before-code-the-device-page);
  a test compares the head with the device's entry in the list, another
  checks the sections. The README's table of
  [supported instruments](README.md#supported-instruments) lists the
  `verified` devices, so a new device, which is `experimental`, adds no row
  there; the merge request that sets a device to `verified` adds its row,
  and a test compares the rows with the list. This fork's table also lists
  its own `experimental` FNIRSI DPS-150.
- The maintainer adds a new device's line to `CHANGELOG.md` when merging,
  so that two open merge requests do not conflict.
- Protocol knowledge taken from another project is credited in the device's
  page, in its section "Sources and licenses". Code is ported only from a
  source whose license allows its use under this project's license.

To be honest about the rest: a new kind of instrument, and also a second
oscilloscope, USB power meter or bench multimeter, is more work than a
supply and starts in an issue, with a maintainer:
[way 3 of the recipe](docs/contributing/adding-a-device.md#way-3-an-instrument-of-its-own).

## What a 1.x version keeps

From 1.0.0 on, a change that breaks one of these comes with 2.0.0:

- A profile of format 1 that 1.0.0 accepts is accepted by every 1.x
  version ([docs/profiles.md](docs/profiles.md)), unless a later check
  refuses it because a write it asks for could harm the supply; the
  refusal names the key.
- A `settings.toml` that a 1.x version wrote loads in every later 1.x
  version.
- The `BCP_` variables of the [manual](docs/manual/README.md#demo-mode)
  keep their names and meanings. The demo states `BCP_STATE` takes
  follow the pages and may change.
- The ids of the repository's devices keep their names: `active_devices`,
  the tables `[devices.<id>]`, `BCP_DEVICES` and `BCP_TAB` use them.

The code under `src/` is not a library: the supply contract, the device
list and every other item change when the project needs it, and such a
change brings every device of the repository with it.

## Issues

Open an issue with one of the templates:

- `Bug`: something does not work as expected.
- `Instrument-request`: an instrument you would like to see supported.

The labels and what they mean:

- `device wanted`: a request for an instrument nobody works on yet.
- `good first issue`: small, self-contained, and needs no hardware.
- `needs hardware test`: a change that waits for somebody to run it on the
  instrument.

## Credit

The changelog and the release notes of the version that brings a merged
contribution name its author as the commits do, and so does the list of
contributors in the [README](README.md#credits). The website names a
contributor only on request: say in the merge request under which name,
and whether with a link to your profile. If you want no name outside the
commits, say that there instead.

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
