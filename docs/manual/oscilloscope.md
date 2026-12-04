# Oscilloscope page

[Manual](README.md)

## Rigol DHO924S

- Connect over LAN with configurable host, port, and timeout
- Refresh identity, trigger, timebase, channel, and measurement state
- Configure acquisition type, memory depth, averaging, trigger slope, and
  bandwidth limit
- Capture and preview screenshots in-app
- Export screenshots and waveform CSV files
- Fetch and render live waveforms with multi-channel visibility
- Use interactive time and voltage cursors for waveform inspection
- Step each channel's V/div on its tile, and the focus channel's with the
  scroll wheel over the plot; the "Screen" view shows the plot like the
  scope screen (8 vertical divisions)
- Step the timebase and trigger level from the toolbar; Shift+scroll (or
  horizontal scroll) over the plot steps the timebase, and the trigger
  level is marked in the plot
- Send raw SCPI commands through the debug console
- Run, stop, single, autoset and force trigger from the toolbar, which also
  shows the run state, timebase and trigger; the tab bar shows the
  connection and sample rate
- Keyboard shortcuts on the oscilloscope page (when no text field has focus):
  Space Run/Stop, S Single, F Force trigger, R refresh waveform, 1-4 toggle
  channel visibility, Esc disarm cursor

## The page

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
  the field. It sends one command at a time: a pasted text with a line
  break stays in the field and the log says why. While the scope is not
  connected, Query, Send and Enter send nothing; the drawer still opens to
  read the log.
- While connected, the status is read after one second without a
  command. Live waveforms put it off: during Live the measurements, the
  run state, the trigger values and the settings in the header do not
  update. Three status reads in a row that do not reach the scope end the
  connection with an error; Connect opens it again. During Live no status
  read runs, so a scope that goes away shows as failed waveform fetches,
  and the connection ends only once Live is off. A stepped value not sent
  yet is dropped at a disconnect.
- With channels on but none shown, the plot names the chips that show
  them. After a failed waveform fetch, the traces of the last good one are
  drawn dimmed until the next good one; the age of the last waveform is in
  ms below 1 s, in s from then on.
- The toolbar has one row from 1409 px window width. A channel tile labels
  its offset "Offset" from 268 px tile width and "Ofs" below; tiles
  narrower than 258 px (window below 1312 px) show V/div without "/div".
