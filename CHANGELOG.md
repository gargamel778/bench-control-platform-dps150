# Changelog
## 2026-04-03

### Advanced Rigol acquisition controls

- Added controls for trigger slope, bandwidth limit, memory depth, acquisition
  type, and averaging.
- Improved measurement formatting for more readable numeric displays.

### Rigol measurement and waveform improvements

- Added Variance as a measurement statistic.
- Improved waveform decoding to handle voltage offset correctly.
- Refined SCPI command validation and error reporting.

### Rigol snapshot and UI refinements

- Simplified bandwidth limit options to a practical subset.
- Added inter-query delay to prevent response scrambling during snapshot reads.
- Refined UI interactions across configuration sections.

### Hanmatek UI refactor

- Modularized Hanmatek UI into discrete sections for cleaner rendering.
- Optimized layout and improved control interactions.

## 2026-04-02

### Rigol waveform visualization

- Added in-app waveform rendering for the Rigol oscilloscope, including raw data
  capture, waveform decoding, downsampling, and inline/pop-out plots.
- Added live waveform refresh controls with configurable polling rate.
- Added interactive time and voltage cursors with readouts and click-to-place
  behavior.
- Added multi-channel visibility controls so users can compare enabled channels
  in one plot view.
- Added waveform plot centering and reset behavior for quicker inspection.

### Internal waveform/runtime improvements

- Refined the Rigol waveform runtime flow so fetching, caching, and plot updates
  work more predictably.
- Improved waveform rendering logic and supporting helpers in the Rigol model,
  runtime, and UI layers.

## 2026-04-01

### Initial application baseline

- Created the initial Rust/egui desktop application structure.
- Added the shared app shell, overview page, logs page, settings persistence,
  logging store, protocol helpers, and transport layers.
- Added support for the Rigol DHO924S over TCP/SCPI and the Hanmatek HM310T
  over serial/Modbus RTU.

### UI and screenshot preview improvements

- Added a richer visual theme and improved layout across overview, Rigol,
  Hanmatek, and logs pages.
- Added Rigol screenshot capture, PNG decoding, in-app preview, and save/export
  workflows.
- Improved page organization and presentation details for both devices.

### Rigol configuration and acquisition controls

- Expanded Rigol support with typed editing flows for timebase, channel, trigger,
  and measurement configuration.
- Added acquisition actions such as run, stop, single, force trigger, and autoset.
- Improved measurement formatting and compact numeric display for more readable
  controls and status displays.
