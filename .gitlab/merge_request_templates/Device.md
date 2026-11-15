## Instrument

- Maker and model:
- Hardware revision:
- Firmware:

## Operating system

<!-- The operating system the device was tried on. -->

## Tried on the hardware

<!-- Leave out what the instrument does not have. -->

- [ ] Connect
- [ ] Read
- [ ] Each setpoint
- [ ] Output on and off
- [ ] Disconnect
- [ ] Cable pulled while connected

## Capture

<!-- A capture of the device's page with the real device connected. -->

## Protocol knowledge

<!-- Where it comes from: the manual, documents from the vendor, your own captures, another project (name it and its license). -->

## Captured bytes

<!-- A driver: the test built from bytes captured from the real instrument. A profile: the app's debug log of one session with the instrument (`RUST_LOG=bench_control_platform::protocol::modbus=debug BCP_DEVICES=<id> cargo run`), see docs/profiles.md. -->

## Checklist

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `cargo deny check licenses` pass
- [ ] `docs/devices/<id>.md` with its head table
- [ ] A profile: only its two files, `profiles/<id>.toml` and `docs/devices/<id>.md`
- [ ] My contribution is under the project's license (see CONTRIBUTING.md)

With all of the above the device is `verified`, otherwise `experimental`.
