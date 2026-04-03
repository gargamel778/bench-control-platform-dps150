# Changelog
## 2026-04-03

### Hanmatek OPP, memory presets, and buzzer control

- Added OPP (over-power protection) settings to the Hanmatek driver, runtime, and UI.
- Added support for memory presets M1–M6: save and recall device state from the UI.
- Added buzzer control with optional buzzer handling in the driver.
- Enhanced device detail interactions and expanded the Hanmatek model with new fields.

### Hanmatek driver and runtime refactor

- Refactored Hanmatek runtime to cache device extras, reducing redundant queries.
- Made buzzer read/write optional to handle devices that don't support it gracefully.
- Improved refresh logic for better performance and UI accuracy.

### Rigol pop-out control windows and waveform interaction

- Added pop-out windows for Channels, Timebase, Trigger, and Measurements controls.
- Added auto-fit functionality to the waveform view.
- Added user panning state tracking and middle-click to reset auto-fit.

### Rigol snapshot performance

- Skip disabled channel queries during snapshots to reduce unnecessary SCPI traffic.
- Reduced inter-query delay for faster snapshot reads.
- Clarified SCPI connection model handling in the driver.

### UI icon updates

- Refined Rigol and Overview page icons for better visual clarity.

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
