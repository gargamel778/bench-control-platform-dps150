# UI overhaul: findings and proposal

Status: 2026-10-17. Part 1 is implemented in the working tree (see CHANGELOG,
"Layout presets and oscilloscope page"). Part 2 is a prioritized backlog.

## Findings (state at 0.5.0)

| # | Problem | Effect |
|---|---------|--------|
| 1 | Scope factory layout assumed a window >= 1460 px wide; collapsed cards were placed on top of each other (Acquisition under Trigger, Timebase over Trigger, Measurements over the plot header) | On 1440 px and smaller windows cards overlap or sit off-screen |
| 2 | Every everyday scope control (Run/Stop, timebase, trigger, measurements, channels) started collapsed; Connection and Identity took the prime top row | One expand click per control, and each expanded card covers the plot |
| 3 | Plot height fixed at 420 px, cursor readout block (~190 px) below it | Resizing the card did not resize the plot; the card overflowed the window |
| 4 | egui windows shrink to their content, and the stored (outer) size was fed back as the inner size | Ragged card widths; "Reset Layout" and "Load" moved cards but did not restore sizes |
| 5 | Trace colors (orange/green/blue/yellow) differed from channel card colors (yellow/cyan/magenta/blue); CH1 used the UI accent orange | Hard to match traces to channels; time cursors looked like CH1 |
| 6 | Plot axes showed raw SI numbers (`-0.00001`, `0.002`) | Had to count zeros |
| 7 | Overview cards overlapped (IPS3608 over HM310T, Activity over Quick Actions) | |
| 8 | On a smaller display the OS shrinks the 1440x1080 start window after the first frame | Layouts computed for 1440 px were clipped on the right |

## Part 1: implemented

- Layout presets (sidebar "Apply preset"), computed for the current window
  size: **Standard**, **Scope Focus**, **Scope + Tools**. Unit tests check
  that every preset stays inside the window without overlaps at 1280x800,
  1200x1084, 1440x1080, 1920x1080 and 2560x1440.
- Standard is the new default: plot left at full height, a right column with
  Acquisition, Timebase, Trigger and Measurements open, rarely used cards
  stacked collapsed below. Short windows collapse the least important open
  cards first; wide and tall windows open Channels below the plot.
- Startup preset follows the real window size during the first second.
- Cards render at their stored size (aligned columns); presets and profile
  loads restore sizes; smaller title bars (collapsed card = 40 px).
- Waveform card: plot fills the card, cursor values inside the cursor
  buttons, dT / 1/dT / dV inline, waveform details in the status tooltip,
  axes with units, Connect button when disconnected.
- Rigol front-panel channel colors everywhere; compact measurement table.
- Narrow-column fixes for Identity, Connection, Screen Preview, SCPI
  console and Recent Activity.

## Part 2: proposed next steps

### P1: daily scope workflow

1. **Scope control bar.** (Done, see CHANGELOG.) One slim always-visible bar on the scope page:
   connection dot + host, Run/Stop as one toggle colored like the scope
   (green/red), Single, Auto, Force, run state, sample rate, timebase and
   trigger summary. Replaces Connection, Identity and Acquisition for daily
   use and frees the right column.
2. **Keyboard shortcuts.** (Done.) Space Run/Stop, S Single, F Force, R Refresh,
   1-4 toggle channel visibility, Esc disarm cursor.
3. **Step controls instead of text + Apply.** (Done: V/div in the plot
   toolbar, timebase and trigger level in the control bar, scroll wheel for
   V/div and timebase.) Timebase, V/div and trigger
   level as 1-2-5 steppers (buttons and scroll wheel on the value), apply
   immediately. Text entry stays for exact values.
4. **Channels as compact rows.** One row per channel (color, on/off,
   coupling, BW, V/div, offset) so all four fit the 360 px column; today
   two columns need about 940 px.
5. **Trigger level and channel offsets in the plot.** Draggable trigger
   level line and offset markers on the left edge, like the scope screen.
6. **Drawer behavior for collapsed cards.** Expanding a card from the
   collapsed stack should open as an overlay and return to its slot when
   collapsed. Today egui may push it inside the window and that position is
   saved.

### P2: layouts and profiles

7. Constrain cards to the card area (`Window::constrain_to`) instead of the
   sidebar X clamp, so cards cannot slide under the sidebar or status bar.
8. Profiles: rename slots, mark the active and modified profile, store the
   window size a profile was saved at and rescale when loading on another
   screen.
9. Optional "auto arrange on resize": rebuild the active preset when the
   window size changes, until the user moves a card.
10. One table of card metadata (id, title, icon) per page, used by the page
    and the presets, instead of duplicated call-site defaults.

### P3: other pages and polish

11. PSU pages: large V/A/P readouts, output toggle in the card header,
    setpoints as steppers with Enter to apply, V/I sparkline.
12. Overview as a dashboard: waveform thumbnail, measurement values and PSU
    readings instead of identity text.
13. Status bar: per-device state and last error, click opens Logs.
14. Clamp the initial window to `ViewportInfo::monitor_size` and remember
    window size and position.
15. Use the accent orange only for primary actions; it is still used for
    Apply buttons, the selected tab and selected toggles.
