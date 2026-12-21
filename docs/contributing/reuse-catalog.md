# Reuse catalog

Before you write a transport, a protocol client, a fake, a worker or a
piece of a page, look here. Each row leads from a need to the piece of the
tree that serves it, the file that defines it and one place where it is
used. The test `the_reuse_catalog_names_what_exists` in `src/guards.rs`
checks that each file defines the items its row names and that each example
still names one of them.

Rules that live elsewhere:

- which files a profile, a driver or a new kind of instrument adds or
  changes: [AGENTS.md](../../AGENTS.md#you-want-to-add-a-device);
- the hard rules (threads, layers, pages, theme and controls):
  [AGENTS.md](../../AGENTS.md#hard-rules);
- what each layer may import:
  [docs/architecture.md](../architecture.md#what-each-layer-imports);
- where a driver keeps its protocol code:
  [A device's files](code-style.md#a-devices-files);
- which fake goes with which port, and the test bench that runs the whole
  app without a window: [testing.md](testing.md#fakes) and
  [The test bench](testing.md#the-test-bench).

## Transports

| Need | Item | File | Example |
|---|---|---|---|
| A serial port that the driver reads and writes itself, 8N1 without flow control, each `read` bounded by the timeout: for a protocol whose set commands get no reply, or whose instrument sends frames unasked | `open_port`, `SerialConfig` | `src/transport/serial.rs` | `FnirsiIps3608::connect` in `src/devices/fnirsi/driver.rs` |
| One request and its reply over serial: it clears the port's buffers, writes the request and reads until `minimum_response_len` bytes or the timeout. Bytes and then the timeout end the reply, so a reply without a line ending fits. It expects a reply: without a byte before the timeout it returns `SerialError::Timeout`, so a command that gets no reply fails there after its timeout. A protocol whose set commands get no reply takes `open_port` above | `SerialTransport`, `Transport::send_and_receive` | `src/transport/serial.rs` | `Profile::open` in `src/kinds/supply/profile/mod.rs`, for the Modbus client |
| Bytes as hex for a trace or a log line: `01 03 AF` | `format_bytes` | `src/transport/serial.rs` | `FnirsiIps3608::send` in `src/devices/fnirsi/driver.rs` |
| A TCP connection with one timeout for connect, read and write: `send` adds a missing `\n` and sends the command and its `\n` in one write, since an instrument may fault a line ending that arrives in a packet of its own; `receive_line` reads one line without it, within one deadline for the whole line and at most `MAX_LINE` bytes, `receive_bytes` a count of bytes | `TcpConnection` | `src/transport/tcp.rs` | `connect_scope` in `src/devices/rigol/runtime.rs` |
| USB HID reports: a device opened by its vendor and product id, one report written, one read with a timeout. A driver over `ReportPort` runs on a fake in its tests | `ReportPort`, `HidPort` | `src/transport/hid.rs` | `Fnb58` in `src/devices/fnb58/driver.rs` |
| The attached HID devices with a vendor and product id | `find_devices` | `src/transport/hid.rs` | `handle_command` in `src/devices/fnb58/runtime.rs` |

Which port a new serial driver builds on follows from its protocol. Where
every command gets a reply, `SerialTransport` serves. Where set commands get
no reply, the driver opens its port with `open_port`, as the IPS3608 does:
it writes a set command without waiting for an answer (`write` in
`src/devices/fnirsi/driver.rs`) and reads the state back afterwards. Its
tests run on a fake port in its own folder ([testing.md](testing.md#fakes)).

## Protocol clients

| Need | Item | File | Example |
|---|---|---|---|
| SCPI over TCP: a command, a text query, a binary block query (`#`, the count of length digits, the length, the data; a length above the caller's limit is an error before the data is read) and a longer timeout for one slow call. After a query's timeout, `query_text` drops what arrives within 100 ms (`TcpConnection::drain`); a reply that comes later is read as the next query's. A caller that expects late replies reads lines with `read_line` until the one it waits for and drops the rest with `drain`, as `prove_in_step` in `src/devices/rigol_dm858/driver.rs` does. A driver that polls says on its device page what such a reply does to its session, as the DM858's does | `ScpiClient`, `command`, `query_text`, `read_line`, `drain`, `query_binary_block`, `with_timeout` | `src/protocol/scpi.rs` | `Dho900` in `src/devices/rigol/driver.rs` |
| Modbus RTU in a driver of its own, over any `Transport`: holding registers read, a single register written, the CRC and the slave checked in each reply, an exception reply as an error | `ModbusClient`, `read_holding_registers`, `write_single_register` | `src/protocol/modbus.rs` | `ProfileSupply` in `src/kinds/supply/profile/engine.rs` |
| The Modbus CRC-16 of a frame | `crc16_modbus`, `append_crc` | `src/protocol/modbus.rs` | `build_read_request` in `src/protocol/modbus.rs` |

## Fakes

What each fake stands in for and which one a driver's tests take:
[testing.md](testing.md#fakes). Any test may use these:

| Item | File |
|---|---|
| `FakeTransport` | `src/protocol/modbus.rs` |
| `FakeModbusDevice` | `src/protocol/modbus.rs` |
| `StandInDialog` | `src/app/instrument.rs` |
| `WorkerHandle::probe` | `src/core/worker.rs` |

These serve the tests of their own device folder alone. A new driver writes
its own fake in its own folder, after the one that fits its port:

| Item | File |
|---|---|
| `FakePort` | `src/devices/fnirsi/mod.rs` |
| `FakePort` | `src/devices/fnb58/driver.rs` |
| `ScriptedPort` | `src/devices/fnb58/runtime.rs` |
| `FakeScope` | `src/devices/rigol/fake.rs` |
| `FakeMultimeter` | `src/devices/rigol_dm858/fake.rs` |

## The supply kind

Every supply, from a profile or from a driver, has one contract, one worker
and one page: the supply kind in `src/kinds/supply/` and the supply page in
`src/ui/console/supply/`.

| Need | Item | File | Example |
|---|---|---|---|
| A Modbus RTU supply with plain registers: no code, a profile ([docs/profiles.md](../profiles.md)) that this engine runs | `ProfileSupply` | `src/kinds/supply/profile/engine.rs` | `Profile::open` in `src/kinds/supply/profile/mod.rs` |
| The contract a supply driver implements: `read` at a depth and `write` of one write, and `repeats` for a driver whose read can repeat the one before (the DPS-150's); `connect` opens the driver with the connection values; the error is the text the user reads | `SupplyDriver`, `Connect`, `SupplyError` | `src/kinds/supply/mod.rs` | `SimSupply` in `src/devices/sim_psu/driver.rs` |
| What the supply is: limits, field formats, the protection fields it lacks, preset slots, its rows, its connection parameters (the port, numbers with a range) | `SupplyInfo`, `Param`, `ParamKind` | `src/kinds/supply/model.rs` | `INFO` in `src/devices/fnirsi/supply.rs` |
| A connection value by its key | `ConnectionValues::number` | `src/kinds/supply/model.rs` | `connect` in `src/devices/fnirsi/supply.rs` |
| What a read reports | `SupplyData` | `src/kinds/supply/model.rs` | `SimSupply` in `src/devices/sim_psu/driver.rs` |
| One write, what it did, and how much a read gets | `Write`, `Written`, `SupplyField`, `Depth` | `src/kinds/supply/model.rs` | `SimSupply` in `src/devices/sim_psu/driver.rs` |
| A setting beyond the setpoints and OVP, OCP and OPP that the page's Settings section edits (a number with its unit and bounds, a level, an on and off toggle), what a read reports of it, with a maximum the supply reports, and the spec the page steps and limits it with; `Write::Setting` writes it | `SettingSpec`, `SettingKind`, `SettingValue`, `SettingSpec::field_spec` | `src/kinds/supply/model.rs` | `row_model` in `src/ui/console/supply/settings.rs` |
| A recall in two writes: which goes first, so that the new voltage never comes out under the old, higher current limit, and the error that says which of the two went out when the second fails | `recall_order`, `recall_cut_short` | `src/kinds/supply/model.rs` | `write` of `Write::Recall` in `src/devices/fnirsi/supply.rs` |
| The supply's serial port found by its USB vendor and product id: the supply worker's port scan marks the port with these ids as detected, so a driver writes no scan | `usb_ids` | `src/kinds/supply/model.rs` | `INFO` in `src/devices/fnirsi/supply.rs` |
| A thread for the supply: the one supply worker connects, polls every `POLL_INTERVAL`, reports a failed poll and ends the connection at the `FAILED_POLLS`-th in a row, writes and reads back, and scans the ports, for every supply | `SupplyHandle::spawn`, `POLL_INTERVAL`, `FAILED_POLLS`, `scan` | `src/kinds/supply/worker.rs` | `sim_psu_runs_end_to_end_through_the_worker` in `src/devices/sim_psu/mod.rs` |
| A page for the supply: the one supply page and its instrument serve every supply from its `SupplyInfo` and `SupplyData`, so a supply brings none | `SupplyInstrument` | `src/ui/console/supply/instrument.rs` | `instrument_for` in `src/app/mod.rs` |
| The demo: data, the wide state, the trip, the mixed demo, and 15 minutes of history along a curve | `SupplyDemo`, `history` | `src/kinds/supply/demo.rs` | `demo` in `src/devices/sim_psu/demo.rs` |

## Workers and the shell

Which files a new kind of instrument adds, its worker and its instrument
among them: [AGENTS.md](../../AGENTS.md#you-want-to-add-a-device).

| Need | Item | File | Example |
|---|---|---|---|
| A worker thread: commands go out on one channel, events come back on another, and dropping the handle sends `SHUTDOWN` and waits for the thread | `WorkerHandle`, `start`, `Shutdown` | `src/core/worker.rs` | `Fnb58RuntimeHandle::spawn` in `src/devices/fnb58/runtime.rs` |
| A handle without a thread, for demo mode | `WorkerHandle::idle` | `src/core/worker.rs` | `MeterInstrument::new` in `src/ui/console/meter/instrument.rs` |
| A command sent; the events drained every frame with `try_recv` | `send`, `receiver` | `src/core/worker.rs` | `drain` in `src/ui/console/meter/instrument.rs` |
| The UI woken with each event | `Wake` | `src/core/types.rs` | `RigolRuntimeHandle::spawn` in `src/devices/rigol/runtime.rs` |
| The connection state a worker reports and a page shows | `ConnectionState` | `src/core/types.rs` | `Fnb58Event` in `src/devices/fnb58/runtime.rs` |
| What an instrument does for the shell: send its worker's first commands in a normal run, drain its events, draw its page, keep its settings, show its demo, give its tab's summary. Its `new` starts the worker when it gets a `Wake` and holds `WorkerHandle::idle` without one, as in demo mode | `Instrument` | `src/app/instrument.rs` | `MeterInstrument` in `src/ui/console/meter/instrument.rs` |
| A line on the Logs page | `Shell::record` | `src/app/instrument.rs` | `drain` in `src/ui/console/meter/instrument.rs` |
| A file to save, named in the native save dialog, which opens without blocking a frame and answers the save that asked in a later one (`Instrument::save_answered`), and which tests answer | `Shell::pick_save_file`, `SaveKey`, `SaveDialog` | `src/app/instrument.rs` | `MeterInstrument::start_recording` in `src/ui/console/meter/instrument.rs` |
| The settings saved after a change | `Shell::mark_settings_changed` | `src/app/instrument.rs` | `ScopeInstrument::set_waveform_rate_hz` in `src/ui/console/scope/instrument/commands.rs` |
| What a tab shows: the name, a dot, chips, a line | `TabSummary` | `src/ui/console/tab_bar.rs` | `summary` in `src/ui/console/meter/mod.rs` |
| A tab's summary from the connection state: when connected the dot, the chips and the values an instrument gives, before that its note and action (Connect), or the error | `summary` | `src/ui/console/tab_bar.rs` | `summary` in `src/ui/console/meter/mod.rs` |

## Page pieces

For the page of a new kind of instrument. Where its controls, colours,
fonts and regions come from: [the UI rules](ui-rules.md).

| Need | Item | File | Example |
|---|---|---|---|
| A button, an on and off switch, a button that shows on or off | `button`, `switch`, `toggle` | `src/ui/console/controls.rs` | `buzzer_row` in `src/ui/console/supply/side.rs` |
| A value stepped with - and +, or clicked and typed | `stepper`, `value_field` | `src/ui/console/controls.rs` | `draw` in `src/ui/console/scope/toolbar.rs` |
| One of a list, one of a few side by side, a popup list, tabs | `dropdown`, `segmented`, `menu`, `tabs` | `src/ui/console/controls.rs` | `draw` in `src/ui/console/scope/toolbar.rs` |
| The name by which a test finds, measures and clicks a control | `id` | `src/ui/console/controls.rs` | `session_totals` in `src/ui/console/meter/side.rs` |
| A text in a fixed width: `fitted` records a cut in tests, `cut` is for free text such as an error | `fitted`, `cut` | `src/ui/console/controls.rs` | `stat_row` in `src/ui/console/meter/side.rs` |
| A hover text on controls, also while they are off: the whole text that `cut` shortened, or why a control does nothing | `tip` | `src/ui/console/controls.rs` | `cut_row` in `src/ui/console/widgets.rs` |
| A large reading and its unit: the digits right-aligned in their slot and drawn smaller when they have more characters than the slot is made for (`digit_size` in `src/ui/console/format.rs`), the unit after the slot on the same baseline; `digit_line` gives that baseline in a number row | `digits_and_unit`, `DigitSlot`, `digit_line` | `src/ui/console/controls.rs` | `show` in `src/ui/console/meter/readouts.rs` |
| A region of a page with its background and lines, named for the region checks | `region` | `src/ui/console/widgets.rs` | `show` in `src/ui/console/meter/mod.rs` |
| A status chip and a status dot | `chip`, `dot` | `src/ui/console/widgets.rs` | `tab` in `src/ui/console/tab_bar.rs` |
| A chip in the colours of `chip`, 22 high, for the chips under a large reading | `big_chip` | `src/ui/console/widgets.rs` | `show` in `src/ui/console/multimeter/band.rs` |
| A chip under a large reading that opens a list | `chip_menu`, `open_menu` | `src/ui/console/controls.rs` | `show` in `src/ui/console/multimeter/band.rs` |
| A text field that keeps the keyboard after Enter and after a click on its buttons | `keep_keyboard`, `hold_keyboard_while_pressed` | `src/ui/console/widgets.rs` | `input_row` in `src/ui/console/scope/drawer.rs` |
| The connection box of a page header | `connection_box` | `src/ui/console/widgets.rs` | `show` in `src/ui/console/meter/header.rs` |
| The cause of an error text, which a tab and a header show first: the part after the last ": " | `error_cause` | `src/ui/console/widgets.rs` | `model` in `src/ui/console/meter/header.rs` |
| A section label with a chip, and label and value rows | `section_header`, `kv_row` | `src/ui/console/widgets.rs` | `session_totals` in `src/ui/console/meter/side.rs` |
| A value with fixed decimals, a value with an SI prefix, a typed value in its unit | `reading`, `si`, `parse_value` | `src/ui/console/format.rs` | `totals` in `src/ui/console/meter/side.rs` |
| A trend axis from zero, or around the data | `Axis`, `axis_from_zero`, `axis_around` | `src/ui/console/axis.rs` | `axis` in `src/ui/console/meter/trend.rs` |
| A trend plot: its box, its grid, a line, the value and time labels | `plot_box`, `grid`, `line`, `left_labels`, `time_labels` | `src/ui/console/plotting.rs` | `paint` in `src/ui/console/meter/trend.rs` |
| The painter that `line` takes: clipped to the plot, 1 px wider for the line's width | `line_painter` | `src/ui/console/plotting.rs` | `paint` in `src/ui/console/meter/trend.rs` |
| The hold after a click on a button that changes its meaning; the two-click arming of an action that cannot be undone | `too_soon`, `arm_click`, `still_armed` | `src/ui/console/arming.rs` | `connect_click` in `src/ui/console/meter/mod.rs` |
| A value shown amber while it is stepped and not sent, or sent and not yet reported back, until 3 s after the send. It works on the supply's `FieldSpec`; a page of another kind follows its pattern | `Pending`, `check`, `CONFIRM_TIMEOUT` | `src/ui/console/supply/pending.rs` | `tick` in `src/ui/console/supply/instrument.rs` |
| Colours, fonts, the scope's channel colours | `palette`, `font`, `channel_color` | `src/ui/console/theme.rs` | `stat_row` in `src/ui/console/meter/side.rs` |

## Missing, welcome as a contribution of its own

The tree has none of these. Each is welcome as a merge request of its own,
with its tests, not inside a device's merge request; what a device's merge
request changes is in [AGENTS.md](../../AGENTS.md#you-want-to-add-a-device).

| Missing | What there is |
|---|---|
| SCPI over serial | `ScpiClient` holds a `TcpConnection` and is built from one alone (`src/protocol/scpi.rs`): SCPI runs over TCP only. |
| USBTMC | A USB instrument is reached only as a serial port (`open_port`, `SerialTransport`) or as HID (`HidPort`). |
| VISA | No VISA library and no binding to one. |
| Bluetooth LE | No Bluetooth transport. |
| A line-based text client over serial | `send_and_receive` ends a reply at a length or at the timeout, not at a line ending; `TcpConnection` reads lines over TCP only. |
