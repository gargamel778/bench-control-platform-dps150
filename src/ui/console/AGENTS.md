# Page code

Local rules for `src/ui/console/`: the pages, their instruments and the pieces they share. Each
rule links its home. How a page looks and behaves (regions, colours, fonts, controls, fit, amber
values, clicks): [the UI rules](../../../docs/contributing/ui-rules.md). The
[hard rules](../../../AGENTS.md#hard-rules) hold here as everywhere.

## An instrument and its page

- A page folder is named by its kind and holds its instrument next to the page:
  `src/ui/console/scope/instrument/` (`ScopeInstrument`), `src/ui/console/supply/instrument.rs`
  (`SupplyInstrument`), `src/ui/console/meter/instrument.rs` (`MeterInstrument`). The instrument
  implements `Instrument` (`src/app/instrument.rs`) and holds its worker's handle, what the worker
  reported and the session state of its page ([the map](../../../AGENTS.md#map)).
- Only the instrument sends to its worker. The scope's and the meter's handle is a private field:
  their pages call the instrument (`reset_click` in `src/ui/console/meter/mod.rs` calls
  `reset_totals`). The supply's handle is `pub(crate)`: the test bench sets it and tests in
  `src/app/mod.rs` read it; its page sends each `SupplyAction` through `SupplyInstrument::act`.
  Home: [the hard rules](../../../AGENTS.md#hard-rules).
- A page draws from its instrument, which `drain` fills from its worker's events every frame, and
  from the `Shell` each call lends (`src/app/instrument.rs`: the log, the settings flag, the save
  dialog, whether a page is shown). It writes the instrument's fields directly (settings, inputs,
  view flags); the save dialog is the one call that blocks. Home:
  [the hard rules](../../../AGENTS.md#hard-rules).

## Imports

What each layer imports: [the architecture](../../../docs/architecture.md#what-each-layer-imports).
The guards are in `src/guards.rs`; which of them stop at a file's test module:
[A device's files](../../../docs/contributing/code-style.md#a-devices-files).

- From `crate::devices` a page folder takes the list's own items (`DeviceEntry`, `Kind`, `find`
  and the like) and its own device's `model`; its instrument (`instrument.rs` or `instrument/`)
  also its device's `runtime` and `demo`. The supply page serves every supply and takes the list's
  items only. Guard: `a_device_page_imports_only_its_own_device`.
- Every other file of `src/ui`, the supply page among them, imports no device, only the list's
  own items: `the_shared_interface_imports_no_device`. The test bench (`testing.rs`) may name any.
- No file of `src/ui`, its tests included, imports `crate::protocol` or `crate::transport`:
  `ui_imports_neither_protocol_nor_transport`. A page sends typed commands.
- The console's own files (`mod.rs`, `tab_bar.rs`, `status_bar.rs`, `logs.rs`) and the supply page
  with its instrument name no device, by id, name, maker or folder: `the_shell_names_no_device`,
  `the_supply_page_and_the_supply_code_name_no_device`
  ([what a new device gets](../../../docs/contributing/testing.md#what-a-new-device-gets-for-free)).
- The page folder of a new kind joins both lists of page folders in `src/guards.rs`: `pages` in
  `a_device_page_imports_only_its_own_device` and `OWN` in `the_shared_interface_imports_no_device`.
  Without its row in `OWN` its import of its device's `model` fails as shared interface; without
  its row in `pages` no guard checks that it imports only its own device.

## Tests and pieces

- A page is tested with `Bench` (`src/ui/console/testing.rs`): the whole app in demo mode without a
  window and a probe for each worker; a test clicks a control by its name and reads what went out:
  [the test bench](../../../docs/contributing/testing.md#the-test-bench).
- A page of a new kind brings its own fit test over `SIZES` and `SCALES`, as the meter's
  `the_whole_meter_page_fits_in_every_state_at_every_size` (`src/ui/console/meter/mod.rs`):
  [every page fits](../../../docs/contributing/ui-rules.md#every-page-fits).
- Before you write a control, a widget, a number format or a plot helper:
  [the page pieces](../../../docs/contributing/reuse-catalog.md#page-pieces) of the reuse catalog.
