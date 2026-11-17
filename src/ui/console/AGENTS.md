# Page code

Local rules for `src/ui/console/`: the pages, their instruments and the pieces they share. Each
rule links its home. How a page looks and behaves (regions, colours, fonts, controls, fit, amber
values, clicks): [the UI rules](../../../docs/contributing/ui-rules.md). The
[hard rules](../../../AGENTS.md#hard-rules) hold here as everywhere.

## An instrument and its page

- A page folder is named by its kind and holds its instrument next to the page:
  `src/ui/console/scope/instrument/` (`ScopeInstrument`), `src/ui/console/supply/instrument.rs`
  (`SupplyInstrument`), `src/ui/console/meter/instrument.rs` (`MeterInstrument`),
  `src/ui/console/multimeter/instrument.rs` (`MultimeterInstrument`). The instrument implements
  `Instrument` (`src/app/instrument.rs`) and holds its worker's handle, what the worker reported
  and the session state of its page ([the map](../../../AGENTS.md#map)).
- Only the instrument sends to its worker: [the hard rules](../../../AGENTS.md#hard-rules). The
  supply's handle is `pub(crate)` for the test bench and the tests in `src/app/mod.rs`; its page
  sends each `SupplyAction` through `SupplyInstrument::act`.
- A page draws from its instrument and the `Shell` each call lends (`src/app/instrument.rs`):
  [the hard rules](../../../AGENTS.md#hard-rules).

## Imports

The guards are in `src/guards.rs`; which of them stop at a file's test module:
[A device's files](../../../docs/contributing/code-style.md#a-devices-files).

- A page folder imports its own device only, the supply page none
  (`a_device_page_imports_only_its_own_device`):
  [what each layer imports](../../../docs/architecture.md#what-each-layer-imports).
- Every other file of `src/ui` imports no device, the test bench aside
  (`the_shared_interface_imports_no_device`):
  [what each layer imports](../../../docs/architecture.md#what-each-layer-imports).
- No file of `src/ui`, its tests included, imports `crate::protocol` or `crate::transport`
  (`ui_imports_neither_protocol_nor_transport`):
  [what each layer imports](../../../docs/architecture.md#what-each-layer-imports).
- The console's own files and the supply page with its instrument name no device
  (`the_shell_names_no_device`, `the_supply_page_and_the_supply_code_name_no_device`):
  [what a new device gets](../../../docs/contributing/testing.md#what-a-new-device-gets-for-free).
- The page folder of a new kind joins the two lists of page folders in `src/guards.rs`:
  [way 3 of the recipe](../../../docs/contributing/adding-a-device.md#way-3-an-instrument-of-its-own).

## Tests and pieces

- A page is tested with `Bench` (`src/ui/console/testing.rs`): the whole app in demo mode without a
  window and a probe for each worker; a test clicks a control by its name and reads what went out:
  [the test bench](../../../docs/contributing/testing.md#the-test-bench).
- A page of a new kind brings its own fit test over `SIZES` and `SCALES`, as the meter's
  `the_whole_meter_page_fits_in_every_state_at_every_size` (`src/ui/console/meter/mod.rs`):
  [every page fits](../../../docs/contributing/ui-rules.md#every-page-fits).
- Before you write a control, a widget, a number format or a plot helper:
  [the page pieces](../../../docs/contributing/reuse-catalog.md#page-pieces) of the reuse catalog.
