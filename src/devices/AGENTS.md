# Device code

Local rules for `src/devices/`: the device list (`mod.rs`) and a folder per driver. Each rule links
its home. The steps of adding a device, from its page to the checks:
[the recipe](../../docs/contributing/adding-a-device.md). The [hard rules](../../AGENTS.md#hard-rules)
hold here as everywhere.

## A device's folder

- A new folder is the device's id with `_` for `-`: the id `sim-psu` has `src/devices/sim_psu/`.
  Only `fnb58`, `fnirsi` and `rigol` keep older names. Guard:
  `the_drivers_are_listed_in_id_order_and_named_by_id`.
- Its `mod.rs` holds the `ENTRY`, whose id is a literal on a line of its own, `id: "<id>",`: the
  guards find the id by that line. A new device's status is `Status::Experimental`
  ([CONTRIBUTING.md](../../CONTRIBUTING.md#devices)).
- The list takes a folder with two lines in `src/devices/mod.rs`: `pub mod <folder>;`, where
  `cargo fmt` puts it, and `<folder>::ENTRY,` in `DRIVERS`, in the order of the ids. A profile
  needs neither: `build.rs` finds it in `profiles/`.
- Each file has one job: `model.rs` the values and their decoding, no I/O; `driver.rs` the
  protocol, each command's bytes and the parse of its reply, over a port type parameter or a client
  (`ScpiClient`, as `Dho900` in `src/devices/rigol/driver.rs`); `demo.rs` the demo data, no I/O
  and no thread; `runtime.rs` the worker of a scope or a meter:
  [A device's files](../../docs/contributing/code-style.md#a-devices-files).
- A supply has no worker of its own: the one supply worker (`src/kinds/supply/worker.rs`) runs
  every supply through `SupplyDriver`. A supply driver brings `INFO`, `connect`, the contract and
  `supply_data`, as `src/devices/sim_psu/driver.rs` does.
- A new device keeps the frames and commands of its protocol in its own folder. `src/protocol/`
  holds the four formats of before (`scpi.rs`, `modbus.rs`, `fnirsi.rs`, `fnb58.rs`) and, later, a
  format more than one device speaks; a new file there changes a central file,
  `src/protocol/mod.rs`.

## Imports

- A folder takes its own modules and the list's own items (`DeviceEntry`, `Kind`, `Status` and the
  like), never another device's code, in its tests neither: `no_device_folder_imports_another`.
- No line above a file's test module names egui, a comment neither: `no_worker_names_egui`. The
  page and the instrument of a device live in `src/ui/console/`.
- What each layer imports: [the architecture](../../docs/architecture.md#what-each-layer-imports).

## Tests

- Tests run against fakes, never against the instrument: a fake port in the folder's own `fake`
  module, as in `src/devices/fnirsi/mod.rs`, or `FakeTransport` for a `Transport`. Which fake goes
  with which port: [Fakes](../../docs/contributing/testing.md#fakes). No test takes another
  device's fake.
- A test's name says where its bytes come from, `_as_<source>_documents` or
  `_captured_from_<model>`: [Names](../../docs/contributing/code-style.md#names). The worker test
  of a supply driver keeps its fixed name:
  [way 2 of the recipe](../../docs/contributing/adding-a-device.md#way-2-a-driver).
- A test that needs the instrument is `#[ignore = "<what it needs>"]` and runs only at the
  instrument, with its owner: [the hard rules](../../AGENTS.md#hard-rules).
- Before you write a port, a client, a fake or a worker:
  [the reuse catalog](../../docs/contributing/reuse-catalog.md).
