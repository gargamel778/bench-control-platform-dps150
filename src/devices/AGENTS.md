# Device code

Local rules for `src/devices/`: the device list (`mod.rs`) and a folder per driver, one line each
with the link to its home. The steps of adding a device, from its page to the checks:
[the recipe](../../docs/contributing/adding-a-device.md). The [hard rules](../../AGENTS.md#hard-rules)
hold here as everywhere.

## A device's folder

- A new folder is the device's id with `_` for `-`
  (`the_drivers_are_listed_in_id_order_and_named_by_id`):
  [A device's files](../../docs/contributing/code-style.md#a-devices-files).
- Its `mod.rs` holds the `ENTRY`, with the id as a literal on a line of its own:
  [A device's files](../../docs/contributing/code-style.md#a-devices-files). A new device's status
  is `Status::Experimental` ([CONTRIBUTING.md](../../CONTRIBUTING.md#devices)).
- A new folder joins the list with two lines in `src/devices/mod.rs`:
  [the files of each way](../../AGENTS.md#you-want-to-add-a-device).
- Each file of the folder has one job:
  [A device's files](../../docs/contributing/code-style.md#a-devices-files).
- A supply has no worker of its own; the one supply worker runs it through its contract:
  [A device's files](../../docs/contributing/code-style.md#a-devices-files).
- A new device keeps its protocol in its own folder, not in `src/protocol/`:
  [A device's files](../../docs/contributing/code-style.md#a-devices-files).

## Imports

- A folder imports no other device's code, its tests neither (`no_device_folder_imports_another`):
  [what each layer imports](../../docs/architecture.md#what-each-layer-imports).
- No egui above a file's test module, a comment neither (`no_worker_names_egui`); a device's page
  and instrument live in `src/ui/console/`:
  [what each layer imports](../../docs/architecture.md#what-each-layer-imports).

## Tests

- Tests run against fakes, never against the instrument, and a folder's fake serves its own tests
  only: [Fakes](../../docs/contributing/testing.md#fakes).
- A test's name says where its bytes come from, `_as_<source>_documents` or
  `_captured_from_<model>`: [Names](../../docs/contributing/code-style.md#names). The worker test
  of a supply driver keeps its fixed name:
  [way 2 of the recipe](../../docs/contributing/adding-a-device.md#way-2-a-driver).
- A test that needs the instrument is `#[ignore = "<what it needs>"]` and runs only at the
  instrument, with its owner: [the hard rules](../../AGENTS.md#hard-rules).
- Bytes from a document, or captured with nothing known connected, pin the form of a reply, not
  its unit or scale; no unit, scale or meaning of a register or a reply is confirmed from a
  document alone:
  [Values against a reference](../../docs/contributing/adding-a-device.md#values-against-a-reference).
- Before you write a port, a client, a fake or a worker:
  [the reuse catalog](../../docs/contributing/reuse-catalog.md).
