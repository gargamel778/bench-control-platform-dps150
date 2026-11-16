<!-- Written without the instrument? Then the device stays `experimental` (`CONTRIBUTING.md`, "Devices"). Write "not recorded" for the hardware revision and the firmware, and "Not tried on the instrument." under Operating system, Tried on the hardware, Capture and Captured bytes. Under Captured bytes a driver names instead its tests built from its protocol document, whose names end in `_as_<source>_documents` (`docs/contributing/code-style.md`, "Names"). -->

## Instrument

- Maker and model:
- Hardware revision:
- Firmware:

## Operating system

<!-- The operating system the device was tried on. -->

## Tried on the hardware

<!-- This list is a supply's; leave out what the supply does not have. A scope, a meter or an instrument of a new kind lists its own operations here instead, each one you tried. -->

- [ ] Connect
- [ ] Read
- [ ] Unlock control (an `experimental` supply: Unlock, right of Connect, two clicks)
- [ ] Each setpoint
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

## Checklist

- [ ] `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` and `cargo deny check licenses` pass
- [ ] A new device: its status is `experimental` in this merge request until review
- [ ] `docs/devices/<id>.md` has its head table and its eight sections, and credits every source in "Sources and licenses"
- [ ] A profile: only its two files, `profiles/<id>.toml` and `docs/devices/<id>.md`
- [ ] A supply driver: its folder in `src/devices/`, its page `docs/devices/<id>.md` and, when new, the two lines in `src/devices/mod.rs` (its `pub mod` and its `ENTRY` in `DRIVERS`), nothing else; its `revision` raised when its writes change
- [ ] A new instrument of its own: only the files `AGENTS.md` lists for it under "You want to add a device"
- [ ] My contribution is under the project's license (see CONTRIBUTING.md)

Whether the device becomes `verified` is decided in review, by the rules of `CONTRIBUTING.md` under "Devices".
