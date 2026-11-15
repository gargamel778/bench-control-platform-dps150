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

## Test from captured bytes

<!-- The test built from bytes captured from the real instrument. -->

## Checklist

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` and `cargo deny check licenses` pass
- [ ] `docs/devices/<id>.md` with its head table
- [ ] My contribution is under the project's license (see CONTRIBUTING.md)

With all of the above the device is `verified`, otherwise `experimental`.
