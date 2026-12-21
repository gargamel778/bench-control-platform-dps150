<!-- Written without the instrument? Then the device stays `experimental` (`CONTRIBUTING.md`, "Devices"). Write "not recorded" for the hardware revision and the firmware, and "Not tried on the instrument." under Operating system, Tried on the hardware, Capture and Captured bytes. Under Captured bytes a driver names instead its tests built from its protocol document, whose names end in `_as_<source>_documents` (`docs/contributing/code-style.md`, "Names"). -->

## Instrument

- Maker and model:
- Hardware revision:
- Firmware:

## Operating system

<!-- The operating system the device was tried on. -->

## Tried on the hardware

<!-- This list is a supply's; leave out what the supply does not have. A scope, a meter or an instrument of a new kind lists its own operations here instead, each one you tried, with Read as below. -->

- [ ] Connect
- [ ] Read: each value compared with a reference on every range or setting that changes its scale or unit, in "What was tested" of the device page (`docs/contributing/adding-a-device.md`, "Values against a reference")
- [ ] Unlock control (an `experimental` supply: Unlock, right of Connect, two clicks)
- [ ] Each setpoint and protection level, read on the supply's display or in its menu, not through the app, in "What was tested"
- [ ] Output on and off
- [ ] Memory presets: store and recall (where the supply has them)
- [ ] Buzzer on and off (where the supply has one)
- [ ] A protection trip, as the page's protection chip shows it (where the supply reports trips)
- [ ] Disconnect
- [ ] Cable pulled while connected

## Capture

<!-- A capture of the device's page with the real device connected. -->

## Protocol knowledge

<!-- Where it comes from: the manual, documents from the vendor, your own captures, another project (name it and its license). -->

## Captured bytes

<!-- A driver: the name of its test built from bytes captured from the real instrument, which ends in `_captured_from_<model>` (`docs/contributing/code-style.md`, "Names"). A profile: the app's debug log of one session with the instrument, made as `docs/profiles.md` says under "From experimental to verified". -->

## Credit

<!-- Optional. The changelog and the README name you as your commits do (CONTRIBUTING.md, "Credit"). To be named on the website too, write the name here, and whether it links to your profile. Write "no credit" for no name outside the commits. -->

## Checklist

- [ ] `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `cargo deny check licenses` pass
- [ ] A new device: its status is `experimental` in this merge request until review
- [ ] `docs/devices/<id>.md` has its head table and its eight sections, and credits every source in "Sources and licenses"
- [ ] Only the files `AGENTS.md` lists for the device's way (a profile, a driver or an instrument of its own) under "You want to add a device"
- [ ] A supply driver: its `revision` raised when its writes change (`CONTRIBUTING.md`, "Devices")
- [ ] My contribution is under the project's license (see CONTRIBUTING.md)

Whether the device becomes `verified` is decided in review, by the rules of `CONTRIBUTING.md` under "Devices".
