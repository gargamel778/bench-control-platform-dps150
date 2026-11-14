# benchControlPlatform

`benchControlPlatform` is a Rust + egui desktop application for controlling bench
instruments from a single UI. The current implementation is optimized for a
small lab workflow and uses dedicated worker threads so the interface stays
responsive while devices are polled over LAN and serial links.

Today the project supports:

- Rigol DHO924S oscilloscope over TCP/SCPI
- Hanmatek HM310T power supply over USB serial/Modbus RTU
- FNIRSI IPS3608 power supply over USB CDC (FNIRSI binary protocol)
- FNIRSI FNB58 USB power meter over USB HID

The repository is also structured as a foundation for adding more instruments
and expanding beyond the currently tested macOS setup.

## Current Features

### Rigol DHO924S

- Connect over LAN with configurable host, port, and timeout
- Refresh identity, trigger, timebase, channel, and measurement state
- Configure acquisition type, memory depth, averaging, trigger slope, and
  bandwidth limit
- Capture and preview screenshots in-app
- Export screenshots and waveform CSV files
- Fetch and render live waveforms with multi-channel visibility
- Use interactive time and voltage cursors for waveform inspection
- Step the Focus channel's V/div from the plot toolbar or with the scroll
  wheel over the plot; the "Screen" view shows the plot like the scope
  screen (8 vertical divisions)
- Step the timebase and trigger level from the control bar; Shift+scroll
  (or horizontal scroll) over the plot steps the timebase, and the trigger
  level is marked in the plot
- Send raw SCPI commands through the debug console
- Run, stop, single, autoset, and trigger acquisition commands from an
  always-visible control bar that also shows connection, run state, sample
  rate, timebase, and trigger
- Keyboard shortcuts on the oscilloscope page (when no text field has focus):
  Space Run/Stop, S Single, F Force trigger, R refresh waveform, 1-4 toggle
  channel visibility, Esc disarm cursor
- The items above describe both interfaces; the new one lays them out as
  described under "Interface"

### Hanmatek HM310T

- Scan serial ports or enter the port manually
- Configure baud rate, slave address, and timeout
- Poll measured voltage, current, and power continuously
- Toggle the output state intentionally from the UI
- Apply voltage, current, OVP, and OCP setpoints
- Inspect basic protection and communication state

### FNIRSI IPS3608

- Auto-detect the port by USB ID (`2E3C:5740`) or pick it manually
- Poll output voltage, current, power, CV/CC mode, and protection state
- Toggle the output state intentionally from the UI
- Apply voltage, current, OVP, OCP, and OPP setpoints
- Save and recall memory presets M1-M6
- Inspect temperature, Ah/Wh metering, OTP/LVP, and device limits

The IPS3608 shares FNIRSI's DPS-150 frame format (`F1`/`F0` header, float32
little-endian values, 8-bit additive checksum). The app polls the `0xFF`
full-state dump every 500 ms and closes the PC session on disconnect so the
front panel is released.

### FNIRSI FNB58

- Auto-detect the meter by USB ID (`2E3C:5558`) and show its serial number
- Stream voltage, current, power, D+/D-, and temperature at 100 samples/s,
  shown as 100 ms averages
- Trend plot of voltage, current, or power over the last 30 s to 10 min
- Energy (mWh), capacity (mAh), duration, and peak current/power integrated
  from every 10 ms sample; reset from the UI or on connect
- Record every raw 10 ms sample to a CSV file (`t_s`, `voltage_V`,
  `current_A`, `power_W`, `dp_V`, `dn_V`, `temp_C`; `t_s` counts from the
  recording start); the recording stops on disconnect or a stream error

The FNB58 is a composite USB device (mass storage, CDC, HID); only the
64-byte HID reports carry measurements. The app sends a single `0x82` start
request and a `0x83` keepalive every second. Every write comes at least
100 ms after the previous one, also when that one went to an earlier
connection (before a disconnect, a reconnect or a failed connect). It never
sends the `0x81` probe that other tools use: on the tested meter, `0x81`
followed by back-to-back requests froze the firmware until a power cycle.

## Build and Run

Stable Rust is enough for local development. On Linux the build also needs
`pkg-config` and `libudev-dev` (Debian package names); see
[docs/platforms.md](docs/platforms.md).

```bash
cargo run
```

Useful development checks:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny check licenses
```

`cargo deny` is a tool of its own (`cargo install cargo-deny --locked`).

The UI can be looked at without instruments. Demo mode fills the app with
fixed sample data and neither reads nor writes `settings.toml`. It runs
without the instrument workers, so nothing in it, Connect and Scan
included, reaches a device:

| Variable | Values | Effect |
|---|---|---|
| `BCP_DEMO` | `1`, `connected`, `mixed` | demo mode; `mixed` shows a disconnected, a failed and a missing instrument |
| `BCP_UI` | `classic`, `new` | interface to start in |
| `BCP_TAB` | `overview`, `rigol`, `hanmatek`, `fnirsi`, `fnb58`, `logs` | page to start on |
| `BCP_WINDOW` | `<width>x<height>`, e.g. `1200x740` | window size in points |
| `BCP_CAPTURE` | path of a `.png` file | save the window once, then quit |
| `BCP_STATE` | comma-separated: `scope-off`, `scope-failed`, `no-channel`, `no-waveform`, `wave-error`, `wide`, `drawer`, `tab-export`, `tab-device`, `fit`, `armed`, `supply-wide`, `supply-off`, `supply-trip`, `supply-pending`, `supply-armed`, `supply-power`, `meter-off`, `meter-idle`, `meter-wide`, `meter-cleared`, `meter-armed` | states of the demo data |

The last five only work together with `BCP_DEMO`. In demo mode nothing is
fetched from an instrument and no file dialog opens.

The six variables of the project's old name (`HCP_DEMO`, `HCP_UI`,
`HCP_TAB`, `HCP_WINDOW`, `HCP_CAPTURE`, `HCP_STATE`) end the start with exit
code 2 and a line that names the new variable; other names that start with
`HCP_` are left alone. Other names that start with `BCP_` are not read: a
mistyped name is ignored without a message, so a mistyped `BCP_DEMO` starts
a normal run.

```bash
BCP_DEMO=1 BCP_UI=new BCP_TAB=fnirsi BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/fnirsi.png cargo run
```

Hardware check against a connected IPS3608 (output must be off; it nudges the
voltage setpoint and restores it):

```bash
FNIRSI_PORT=/dev/cu.usbmodemXXXX cargo test hardware_round_trip -- --ignored
```

Hardware checks against a connected FNB58 (read-only). macOS opens the HID
device exclusively, so close the app first and run the tests one at a time:

```bash
cargo test fnb58_ -- --ignored --test-threads=1
```

## Settings and Local State

The app stores persistent settings in `settings.toml` under the OS config
directory.

- macOS: `~/Library/Application Support/benchControlPlatform/settings.toml`
- Linux: typically `~/.config/benchControlPlatform/settings.toml`

The first start outside demo mode copies `settings.toml` from the folder
`homeControlPlatform` when the new folder has none, and leaves the old file as
it is.

Persisted values include the selected tab, Rigol connection defaults, Hanmatek
and IPS3608 serial defaults, measurement slot configuration, waveform polling rate, the
last export directory, the four layout profile slots, and the interface
(`ui_mode`).

## Interface

The app has two interfaces that work on the same running state:

- **New** (default): fixed pages with nothing to drag or resize. A tab bar
  shows the connection, state and key values of all four instruments on
  every page, offers Connect for an instrument that is not connected, and
  has "All outputs off" for the supplies. The status bar shows the latest
  log entry, and there is a Logs page. All four instruments have their
  own pages.
- **Classic**: the movable cards described under "Card Layouts".

Oscilloscope page: a toolbar (run control, timebase, trigger, view, live,
capture, export, SCPI), the plot, four channel tiles, and an inspector with
measurements, cursors, acquisition and the tabs Screen, Export and Device;
the SCPI console opens as a drawer under the plot.

- A click on a tile makes its channel the focus channel for the wheel, the
  volt labels and the voltage cursors. The chip on a tile shows or hides
  its trace. When the scope reports the focus channel switched off, the
  focus moves to the lowest-numbered channel that is on and shown; a
  failed read of its state keeps the focus.
- "Screen" draws every channel in its own V/div and offset like the scope;
  "Fit" puts all traces on one volt axis. The dotted trigger level line is
  drawn where the level is on screen; a level outside the screen shows as
  the "T" tag pinned at the top or bottom edge.
- A click on the timebase, Pos, trigger level, V/div or offset lets you
  type the value, with or without a prefix and unit (`200u`, `1.5 ms`,
  `500 mV`, `500p`); Enter sends, Esc cancels. Enter on a value that was
  not changed sends nothing. A value is amber
  until the scope confirms it. A stepper button repeats while it is held
  with the pointer over it. A failed read shows `--`, with the read error
  on hover. A measurement shows `--` after its kind or channel is changed,
  until the scope reports it for the new setting.
- A drag on the plot moves the view; a middle click or a click on
  "Screen / Fit" puts it back, and so does a new time axis or a
  disconnect.
- Tab never reaches a button of the page, the tab bar or the status bar,
  so Space or Enter cannot press a control that shows no focus. It moves
  only between the page's text and number fields and its scroll areas: the
  SCPI log, and the inspector's tab body wherever the window is too low to
  show it whole. A scroll area shows no focus mark; while it has the focus
  the shortcuts pause until a click or Esc. Where the page shows none of
  these stops, Space stays Run/Stop after Tab. The shortcuts wait one
  frame after each Tab, until the focus has settled.
- The SCPI field keeps the keyboard after Enter and after Query or Send; Up
  and Down recall earlier commands with the caret at the end, Esc leaves
  the field.
- The toolbar has one row from 1409 px window width. A channel tile labels
  its offset "Offset" from 268 px tile width and "Off" below; tiles
  narrower than 258 px (window below 1312 px) show V/div without "/div".

Supply pages (HM310T and IPS3608): a header with the connection, Refresh
and Connect or Disconnect; readouts of voltage, current and power with the
output switch and the Set and Limit rows; six memory tiles; a trend; and a
column with Protection, Connection and Device.

- Each readout has a headroom bar: voltage against OVP, current against
  OCP, power against OPP.
- A click on - or + steps a value: Shift steps ten times as far, Alt one
  resolution step. A stepped value is amber with an apply and a discard
  button; nothing is sent until apply or Enter. Discard or Esc drops it.
  Set, Limit and the protection values go up to the HM310T driver's 30 V,
  10 A and 300 W; on the IPS3608 up to what it reports, at most its
  driver's 36 V and 8.2 A (OPP 295.2 W). The same limits hold for typed
  values.
- A click on a value lets you type it. Enter sends it at once, rounded to
  the field's resolution. A value outside 0 and the field's limit, or text
  that is no value, is refused: nothing is sent, the field stays open and
  is marked. Enter on unchanged text closes the field and sends nothing;
  a stepped value stays. Esc drops the typed text.
- A sent value stays amber until the supply reports it. If it does not
  within 3 s, the field shows what the supply reports and the log gets one
  warning, such as `HM310T did not confirm the voltage setpoint 12.10 V
  within 3 s`.
- Enter and Esc act only on the field stepped or opened last. A press
  anywhere outside its row, a text or number field or the Port list taking
  the keyboard ends that: the value stays amber with its buttons, and
  Enter does nothing until the field is stepped or opened again. On a
  stepped value Enter and Esc also do nothing in the frame in which a
  mouse button is pressed.
- Leaving the page drops what was not sent; a sent value keeps its 3 s
  check. The end of the connection drops every pending value, a sent one
  too, without a warning. A recall drops the Set and Limit values that
  were stepped or not yet confirmed, and leaves OVP, OCP and OPP alone.
- A click on the output switch sends the opposite of what the supply
  reports. A click less than 0.5 s after the previous click on the switch
  is ignored, so a double click counts once.
- One click on a memory tile recalls it, unless the output is on or the
  page switched it on less than 2 s ago. Then the first click arms the
  tile ("Click again") for 3 s, and a second click recalls if it comes at
  least 0.5 s and at most 3 s after the previous click on that tile. A
  click less than 0.5 s after it does not recall and arms the tile anew.
  A click on another tile arms that tile instead.
- The store button of a tile writes the setpoints the supply reports into
  that slot, with one click.
- The trend shows voltage and current, or power, over the last 1, 5 or 15
  minutes. It draws no line across more than 5 s without a sample.
- While a supply is not connected its last values are dimmed. Until it is
  connected and has reported since, only these controls work: Connect or
  Disconnect in the header and in the Connection section (Connect is off
  while connecting), the Connection section's fields and Scan ports, the
  trend controls, and Refresh once the supply is connected.
- Tab reaches only the page's text and number fields (Path, Baud, Slave
  and Timeout on the HM310T; Path and Timeout on the IPS3608), and the
  Port list while it is open. Space and Enter there send nothing.
- From 1440 px page width the readouts use their large digits.

FNB58 page: a header with the connection, the REC chip, Record or Stop
recording and Connect or Disconnect; readouts of voltage, current and power
with D+, D- and the temperature; a trend of three strips; and a column with
Session totals, Recording and Device.

- Voltage and current show four decimals, power three; D+ and D- three,
  the temperature one. From 1360 px page width the readouts use their
  large digits.
- Voltage, current and power are three strips over one time axis, the
  meter's own sample time, ending at the newest reading. Each strip has
  its own value axis with three rows: voltage around its data, at least
  0.1 V high; current and power from zero to above the largest value. The
  window is 30 s, 1 min, 5 min or 10 min, the same setting as Classic's
  trend. With fewer than two readings the strips show "No readings yet".
- A click or the wheel on the strips does nothing, and they show no values
  under the pointer, unlike Classic's trend.
- One click on Clear empties the trend, in both interfaces, and leaves the
  totals and the recording alone.
- Reset in Session totals needs two clicks. The first arms it ("Click
  again") for 3 s; a second click at least 0.5 s and at most 3 s after the
  previous click on it resets the totals. A click less than 0.5 s after the
  previous one does not reset and arms it anew, so a burst of clicks never
  resets. Leaving the page or losing the connection disarms it.
- A click on Connect or Disconnect, or on Record or Stop recording, less
  than 0.5 s after the previous click on the same button does nothing,
  also when that click did nothing itself. A double click on Disconnect
  does not connect again, and one on Stop recording opens no save dialog.
- When the meter goes away during a recording (Disconnect or an error),
  the page shows its last readings and totals, dimmed. Once the recording
  has ended, the header has no REC chip, Record is off until the meter is
  connected again, and the Recording section shows "Stopped" with the
  file, the elapsed time and the rows of the ended recording, dimmed.
- Connect is off while connecting; Record and Reset need a connection.
  While the meter is not connected and no recording runs, only Connect,
  Scan, Clear and the window work.
- Tab reaches nothing on the page; Space and Enter after Tab send nothing.

"Classic UI" in the status bar switches to the Classic interface, "New UI"
in its sidebar switches back. Instruments stay connected. The choice is
stored in `settings.toml` as `ui_mode` (`"New"` or `"Classic"`; the
lowercase spellings are read as well). The window cannot be made smaller
than 1200 x 740; while the new interface is shown that holds at any zoom
(Cmd and + or -), in Classic it is 1200 x 740 at zoom 1.

## Card Layouts

This section describes the Classic interface.

Every page is made of movable, resizable cards that snap to a 20 px grid.
The sidebar's "Apply preset" menu rebuilds all pages for the current window
size:

- Standard: waveform plot on the left, timebase, trigger, and measurements
  open on the right, other cards collapsed below them
- Scope Focus: largest plot; only measurements stay open
- Scope + Tools: plot plus SCPI console, screen preview, and instrument details

On the oscilloscope page the control bar above the cards covers connection
and run controls, so every preset starts Connection and Acquisition collapsed.

The app starts with Standard unless a layout profile is starred as the
startup profile. Profiles store positions, sizes, and collapse state.

## Architecture Summary

- `src/app/`: central app state, event draining, screenshot decode, and refresh logic
- `src/ui/`: egui rendering for overview, device pages, logs, and theme helpers
  (the Classic interface)
- `src/ui/console/`: the new interface (tab bar, status bar, pages, theme)
- `src/devices/`: device-specific models, drivers, and runtimes
- `src/protocol/`: reusable SCPI, Modbus, and FNIRSI framing/parsing helpers
- `src/transport/`: TCP, serial, and USB HID transport implementations
- `src/core/`: settings, logging, and shared UI/application types

Each device runtime owns a worker thread. The UI sends commands over channels,
the worker performs blocking I/O, and the UI consumes events on the next frame.

## Current Limitations

- macOS is where the app is used with the instruments. On Linux it builds
  and passes its tests (in an aarch64 container), but it was neither started
  nor tried with instruments. Windows is not supported. See
  [docs/platforms.md](docs/platforms.md)
- Rigol discovery is manual host/IP entry only
- Hanmatek support assumes the current HM310T register map
- OPP and protection bit decoding are still provisional
- IPS3608 CC/CV and protection codes follow the DPS-150 mapping; only the
  idle (CV, no trip) values have been observed on hardware
- Rigol status refresh is read-heavy and reconnects per operation by design
- FNB58: only the first attached meter is used; tested on one meter (firmware
  version not read). The protocol stays unverified for the FNB48/FNB48S/C1,
  so they are not detected. Totals live in the app, not on the meter, and
  restart on every connect
- Packaging and installers are not implemented yet
