# UI rules

How a page of the app looks and behaves, so that the page of a new kind of
instrument fits next to the four there are: the scope's
(`src/ui/console/scope/`), the supply's (`src/ui/console/supply/`), the
meter's (`src/ui/console/meter/`) and the multimeter's
(`src/ui/console/multimeter/`). Each rule names the place in the code
that holds it. Where the pages differ, the rule says how.

Rules that live elsewhere:

- the hard rules for pages: pages that draw from their instrument, the UI
  thread that never blocks, and the one line on colours, fonts, controls
  and regions that leads here: [AGENTS.md](../../AGENTS.md#hard-rules);
- the pieces a page is built from, each with its file:
  [Page pieces](reuse-catalog.md#page-pieces) in the reuse catalog;
- the local rules of the page code (where an instrument lives, what a page
  folder imports): [src/ui/console/AGENTS.md](../../src/ui/console/AGENTS.md);
- the test bench, the demo states and the captures:
  [The test bench](testing.md#the-test-bench) and
  [Demo states and captures](testing.md#demo-states-and-captures);
- what each page does for the user: [the manual](../manual/README.md).

## Fixed pages

- The user arranges nothing: no region or control is dragged, resized,
  collapsed or moved (a drag on the scope's plot moves the plot's view, not
  the page). The tab bar spans the top, 52 points high (`TAB_BAR_HEIGHT` in
  `src/ui/console/tab_bar.rs`), the status bar the bottom, 24 points high
  (`STATUS_BAR_HEIGHT` in `src/ui/console/status_bar.rs`), and the page of
  the selected tab fills the rest.
- A page is a set of regions that never overlap. Each page's `layout.rs`
  computes them from the page's rect, in a pure function without a `Ui`:
  `regions` in `src/ui/console/{scope,supply,meter,multimeter}/layout.rs`
  (the scope's, the supply's and the multimeter's also take whether their
  drawer is open; the supply's sequence drawer and the multimeter's console
  take their room from the trend), with the
  sizes and the breakpoints as constants there (the meter's `HEADER`,
  `SIDE`, `READOUTS_LARGE`, `LARGE_FROM`; the multimeter's `BAND_LARGE`,
  `BAND_SMALL`, `STATS`, `SIDE`, `CONSOLE`, `MIN_TREND`, `LARGE_FROM`). In a page too small for all of it each
  size is cut to what is left. The tests in the same file check the
  regions at given window sizes and that none overlaps another or leaves
  the page (`regions_never_overlap_or_leave_the_page` in
  `src/ui/console/supply/layout.rs`).
- A breakpoint is a page width from which a region or a size step changes:
  the meter's readouts have the size step `Large` from `LARGE_FROM` (1360)
  on and `Small` below, and so do the multimeter's band and its digits
  (its own `LARGE_FROM`, 1360); the supply's from 1440, and its side column is wide
  from `SIDE_WIDE_FROM` (1360); the scope's toolbar is one row from
  `TOOLBAR_ONE_ROW_FROM` (1409), its inspector wide from `WIDE_FROM` (1360).
- A page's `show` fills an `egui::CentralPanel` with `bg1`, turns
  selectable labels off and draws each region with `widgets::region`,
  named `<kind>.region.<region>`: `show` in `src/ui/console/meter/mod.rs`
  draws `meter.region.header`, `meter.region.readouts`,
  `meter.region.trend` and `meter.region.side`.
- A region that opens takes its room from another and covers none: the
  scope's SCPI drawer opens only while the plot keeps `MIN_PLOT_HEIGHT`
  (`src/ui/console/scope/layout.rs`), the supply's sequence drawer only
  while the trend keeps `MIN_TREND` (`src/ui/console/supply/layout.rs`).
  Besides hover texts, the one thing
  drawn over a page is a popup list (`controls::menu`, which `dropdown`
  opens); it closes on a pick or a click outside.

## Colours

Every colour comes from `theme::palette()`, the tokens of `Palette` in
`src/ui/console/theme.rs`, and a scope channel's from
`theme::channel_color`. Add no colour literal outside `theme.rs`; the one
drawn today is the white knob of `controls::switch` (`Color32::WHITE` in
`src/ui/console/controls.rs`).

Each colour has one job:

| Colour | Tokens | Means | Where the code uses it |
|---|---|---|---|
| Green | `ok`, `ok_bg`, `ok_ink` | running, connected, regulating, an output that is on | `Dot::Ok`, `ChipKind::Ok`, `ChipKind::OkSolid` (`src/ui/console/widgets.rs`); RUN, AUTO and CV chips; a switch that is on |
| Amber | `warn`, `warn_bg` | limited, busy, not confirmed, armed for a second click | CC, `Dot::Busy` (connecting), SINGLE; a value not confirmed (`ValueSpec::pending` in `src/ui/console/controls.rs`); `Look::Armed`, an armed memory tile; the multimeter's notice of a write it did not take (`show` in `src/ui/console/multimeter/band.rs`) and a late reply in its console's log (`log` in `src/ui/console/multimeter/drawer.rs`), never its chips |
| Red | `bad`, `bad_bg`, `bad_line` | a fault, a stopped acquisition, a recording, a button that ends something, a reading out of range | a trip, `Dot::Error`, STOP, `ChipKind::Rec`, `Look::Danger` ("Stop recording"), typed text that does not parse, the multimeter's OVERLOAD and OPEN (`reading_color` in `src/ui/console/multimeter/band.rs`) |
| Grey | `text2`, `text3`, `bg3`, `bg4` | off, unknown, not connected; `text3` also labels and units | `ChipKind::Neutral` (OFF, an unknown mode), `Dot::Off`, a switch that is off; the label of `kv_row`, the unit of `digits_and_unit` |
| Selection | `sel_bg`, `sel_line`, `sel_text` | what is selected or on | `Look::Selected`, the selected segment of `segmented`, a toggle that is on, the selected menu row |
| Accent | `accent`, `accent_ink` | the one item chosen or in focus | the line of the selected tab, the outline of the field being typed, the frame of the scope's armed cursor button (the cursor the next click on the plot places, not a two-click arming), a checked checkbox, the memory tile that holds the setpoints |
| Channel | `channel_color` | a scope channel, nothing else | traces and channel controls in `src/ui/console/scope/` |
| Series | `series_v`, `series_a`, `series_w` | voltage, current and power in a trend; `series_v` also a trend's one series, whatever it measures | `src/ui/console/supply/trend.rs`, `src/ui/console/meter/trend.rs`; the line and the title of `src/ui/console/multimeter/trend.rs` |
| Plot | `plot_bg`, `plot_grid`, `plot_grid_center`, `plot_text`, `plot_cursor` | the inside of a plot, dark like an instrument's screen | `plotting::plot_box`, the scope's plot region |

- An output that is off is grey, not red: off is the safe state.
  `output_chip` in `src/ui/console/supply/mod.rs` gives `ON` as
  `ChipKind::OkSolid` and `OFF` as `ChipKind::Neutral`; `controls::switch`
  draws an off track in `bg4`.
- State colours show what a connected instrument reports now. A reading
  kept from before a disconnect is drawn in `text3` (`dim` in
  `src/ui/console/supply/readouts.rs` and
  `src/ui/console/meter/readouts.rs`), and so is a supply's reading kept
  after a failed poll (`stale` in `src/ui/console/supply/instrument.rs`),
  and so are the values a page
  derives from a session that ended, such as the meter's totals
  (`src/ui/console/meter/side.rs`) and the multimeter's statistics
  (`show` in `src/ui/console/multimeter/stats.rs`), and a reading kept
  after a failed poll (`reading_color` in
  `src/ui/console/multimeter/band.rs`). The supply's output column is
  green only while the supply is live (`output_lit`), and a tab shows chips
  only while its instrument is connected (`summary` in
  `src/ui/console/tab_bar.rs`).
- A tab's values have no colour of their own (`TabLine::Values` in
  `src/ui/console/tab_bar.rs`): the multimeter's OVERLOAD, red on its
  page, is drawn in the tab's text colour. A value in a colour there is a
  change to the shell.

## Fonts

Every font is `theme::font(family, size)` with a family of
`src/ui/console/theme.rs`. egui has no font weights, so each weight is a
family of its own:

| Family | Font | For | Example |
|---|---|---|---|
| `UI` | Inter Regular | interface text, labels, hints | the label of `kv_row` (`src/ui/console/widgets.rs`), 12 |
| `UI_MEDIUM` | Inter Medium | the text of buttons, segments and menu rows | `controls::button`, 12 |
| `UI_SEMIBOLD` | Inter SemiBold | section labels, chips | `controls::section_label`, 10, upper case and letter-spaced |
| `MONO` | JetBrains Mono Medium | numbers in rows, units | the values of the side columns, 12 (`mono` in `src/ui/console/meter/side.rs`) |
| `MONO_SEMIBOLD` | JetBrains Mono SemiBold | large readings, a stepper's value | `controls::digits_and_unit`, `controls::stepper` |
| `ICONS` | the Material icons, then the fonts of `UI` | icons | `controls::icon_button`, `controls::mini_button` |

Icons go through `ICONS`: Inter has glyphs of its own at some icon
codepoints (the doc comment of `ICONS`). Two older buttons are the
exception: Logs and "All outputs off" in the tab bar, egui buttons with
their icons in `UI_MEDIUM` (`tools` in `src/ui/console/tab_bar.rs`); a new
page does not copy them.

The controls carry their own font. Text a page draws itself takes a size
the pages use:

- 19 in `MONO_SEMIBOLD` for the values of the multimeter's statistics
  tiles (`VALUE_SIZE` in `src/ui/console/multimeter/stats.rs`);
- 15 in `UI_SEMIBOLD` for the instrument's name in the page header
  (`src/ui/console/meter/header.rs`, `src/ui/console/supply/header.rs`; the
  title of the Logs page);
- 14 in `MONO_SEMIBOLD` for the scope's measurement values
  (`src/ui/console/scope/inspector.rs`);
- 12 for interface text and the values of rows;
- 11 for hints and captions;
- 10 for section labels (`controls::section_label`).

## Numbers

- Numbers do not jump. A live value is drawn in a monospace family, with a
  fixed form, in a slot of fixed width (`src/ui/console/format.rs`,
  `src/ui/console/controls.rs`):
  - `format::reading(value, decimals)`: fixed decimals, `--` for a value
    that is not finite, never `-0.000`. The supply takes its decimals from
    `SupplyInfo::readout_decimals`; the meter has 4, 4 and 3 for voltage,
    current and power (`model` in `src/ui/console/meter/readouts.rs`).
  - `format::si(value, unit)`: four significant digits and an SI prefix
    (`1.000 kHz`, `500.0 us`), for the scope's measurements and cursor
    values.
  - A reading whose magnitude spans many decades, as a multimeter's, has
    no fixed decimals: `digits` in `src/ui/console/multimeter/values.rs`
    gives six significant digits, as the multimeter's display, in the unit
    of the magnitude (`9.99960 V`, `4.70230 kOhm`), and the statistics
    tiles use it too. Such a function of a page's own sits in the page
    folder's `values.rs`, not in `format.rs`.
  - `controls::digits_and_unit`: a large reading right-aligned in its slot
    (`DigitSlot`). With more characters than the slot is made for it is
    drawn smaller (`format::digit_size`), never wider; its unit stands after
    the slot in `text3`. `controls::digit_line` gives the baseline in a
    number row; the line it returns is the font's whole line, about 1.3
    times the size, centred on the row, so it reaches above and below the
    digits. The meter registers that line as the reading's control; a
    region without that room around the digits, such as the multimeter's
    band with its chips below, registers the number row, as high as the
    size, and takes only the baseline (`show` in
    `src/ui/console/multimeter/band.rs`).
- A large reading has a size per size step of the page: the supply's
  voltage and current 76 points in `Large`, 56 in `Small`, its power 56 and
  44 (`slot_of` in `src/ui/console/supply/readouts.rs`); the meter's three
  readings 56 and 44 (`LARGE` and `SMALL` in
  `src/ui/console/meter/readouts.rs`); the multimeter's reading 132 and 104
  (`LARGE` and `SMALL` in `src/ui/console/multimeter/band.rs`).
- A unit is written with `u` for micro (`500.0 us`), as `format::si`
  writes it; the rules for every text of the app:
  [Text](code-style.md#text) in the code style guide.
- A typed value is read with `format::parse_value(text, unit)`, which takes
  a prefix, the unit in any case and a decimal comma (`200u`, `1.5 ms`,
  `0,5`).

## Values sent to the instrument

- A value that is stepped or typed is amber until the instrument reports
  it: `controls::stepper` and `controls::value_field` draw it in `warn`
  while its `ValueSpec::pending` is set. The two pages that set values do
  it in two ways:
  - The supply (`src/ui/console/supply/pending.rs`): a stepped value is
    `Pending::Edited`, amber with an apply and a discard button, and
    nothing is sent until apply or Enter; a typed value is sent on Enter.
    A sent value is `Pending::Sent` and stays amber until the supply
    reports it (`check` gives `Outcome::Confirmed`) or `CONFIRM_TIMEOUT`
    (3 s) passes; then the field shows what the supply reports and the log
    gets a warning (`tick` in `src/ui/console/supply/instrument.rs`). A
    setting that is a number or a level goes the same way, from its own
    row of the Settings section (`src/ui/console/supply/settings.rs`).
  - The scope (`src/ui/console/scope/instrument/mod.rs`): a stepped or
    typed value is sent `STEP_SEND_DELAY` (250 ms) after the last step and
    stays amber until the next snapshot replaces it, at most
    `STEP_READBACK_TIMEOUT` (3 s), without a log line
    (`handle_pending_steps`).
- Switches, segmented controls, dropdowns and toggles that set the
  instrument are never amber, and neither are the lists of the
  multimeter's chips (`chip_menu` in `show` of
  `src/ui/console/multimeter/band.rs`), which, as the scope's dropdowns,
  send a pick at once: they show what it reports and change with its
  next report. Those that set only what the page shows or fetches show the
  page's own state (`scope.live`, `scope.view`, the trends' windows and
  modes). A click sends the state wanted, taken from the report, never a
  toggle: `output_click` in `src/ui/console/supply/readouts.rs` sends the
  opposite of what the supply reports, and `draw_tile` in
  `src/ui/console/scope/channels.rs` calls
  `set_channel_enabled(channel, !model.on)`.
- The scroll wheel changes a value only over the scope's plot
  (`scroll_plot_scales` in `src/ui/console/scope/plot.rs`: vertical scroll
  steps the focused channel's V/div, horizontal scroll or Shift and the
  wheel the timebase). Steppers and fields ignore it:
  `the_wheel_changes_nothing_on_a_stepper` (`src/ui/console/controls.rs`),
  `the_wheel_over_a_stepper_changes_nothing`
  (`src/ui/console/supply/setpoint.rs`),
  `the_wheel_over_the_page_changes_nothing`
  (`src/ui/console/meter/mod.rs`). A list longer than its room scrolls,
  which changes no value.

## Controls

- New controls come from `src/ui/console/controls.rs` and
  `src/ui/console/widgets.rs`. egui's own widgets remain in the tab bar
  (Connect, Logs, All outputs off), on the Logs page (Clear, Copy
  All), in the connection fields of the scope, supply and multimeter pages
  and in the two SCPI inputs, the scope's and the multimeter's (`TextEdit`
  in `src/ui/console/scope/drawer.rs` and
  `src/ui/console/multimeter/drawer.rs`). The multimeter's fields are a copy of the
  scope's (`connection_fields` in `src/ui/console/scope/mod.rs` and in
  `src/ui/console/multimeter/side.rs`): the scope's takes the scope's
  instrument, so a page for another instrument on the network copies it
  and does not share it.
- Each control has a name, and its egui id is `controls::id(name)`. By that
  name a test finds, measures and clicks it
  ([The test bench](testing.md#the-test-bench)). A name starts with the
  page's kind: `meter.trend.clear`, `supply.output`, `scope.screen.auto`.
- A value never changes a control's size (`src/ui/console/controls.rs`).
  `button`, `small_button`, `dropdown`, `toggle` and `value_field` take
  their width as an argument, `stepper` the width of its value slot,
  `segmented` the width of each segment; `icon_button`, `mini_button`,
  `channel_chip` and a `switch` without a label have a size of their own. A
  text wider than that is cut, and the control keeps its size. The controls
  with a label grow with it: a `switch` with a label, a `checkbox`, each
  tab of `tabs` (which spans the width it is given), a `chip_menu`, as
  wide as its text and its expand mark, and the rows of a `menu`, as wide
  as its widest row or its anchor.
- A control that does nothing at the moment is disabled and says why on
  hover: `controls::tip` gives the text to a disabled control too, and
  `widgets::NOT_CONNECTED` is the text while its instrument is not
  connected. Many enabled controls have a hover text that says what they
  do, not all (`meter.trend.window` has none). The meter's Reset and the
  multimeter's say in their hover text that they take two clicks
  (`reset_tip` in `src/ui/console/meter/side.rs` and
  `src/ui/console/multimeter/stats.rs`), and a memory tile says "click twice"
  while the output is on and "Click again within 3 s" while it is armed
  (`tiles` in `src/ui/console/supply/memory.rs`). An armed tile keeps its
  values, in amber with a 2 px amber outline (`draw_tile`): it shows what
  the second click sets.

## Text that fits

- A text in a control or a slot is drawn with `controls::fitted` or
  `fitted_format`: one line, at most the slot's width, cut with egui's
  truncation mark where it is wider. In tests every such cut is recorded
  and fails the fit tests: a slot must be wide enough for every realistic
  value. Each kind has a demo state with every value at its widest (`wide`,
  `supply-wide`, `meter-wide`, `multimeter-wide` in `DemoState::ALL`,
  `src/app/capture.rs`), and its fit test runs it. A slot that this state
  leaves empty gets a test of its own with its widest values: the
  multimeter's widest state has one reading, so its trend shows the hint
  and no value labels, and
  `the_widest_value_labels_fit_at_every_size_and_scale`
  (`src/ui/console/multimeter/trend.rs`) fills the trend with the widest
  labels instead.
- A note of more than one line is drawn as fixed lines, each with
  `fitted` in a row of its own (`LOCKED_NOTE` and `UNLOCKED_NOTE` in
  `src/ui/console/multimeter/side.rs`), not wrapped.
- Free text that may be longer, such as an error, an unknown state, a
  port or a file name, is drawn with `controls::cut`, which is not
  recorded, and the whole text goes on hover with `controls::tip`:
  `widgets::cut_row` and `widgets::connection_box` do both, and so does
  the multimeter's console drawer for each row of its log (`log` in
  `src/ui/console/multimeter/drawer.rs`).
- The scope's inspector and drawer still draw some text with egui's own
  `Label` and its `truncate` or `wrap` (`src/ui/console/scope/inspector.rs`,
  `src/ui/console/scope/drawer.rs`); a new page does not copy that.
- A tab shows the values its instrument gives, in that order, and drops
  from the end the ones that do not fit; the first always stays (`fitting`
  in `src/ui/console/tab_bar.rs`). A kind gives its most important value
  first.
- A tab never loses the instrument's name. Where its chips do not fit
  beside it, the tab draws the summary's `short_chips` if the kind gives
  them (`first_line_chips` in `src/ui/console/tab_bar.rs`): the supply's
  are `TRIP` in place of a trip's bits, without the regulation mode
  (`summary` in `src/ui/console/supply/mod.rs`). The role label is left
  out first. A failed connection shows the cause of its error first, the
  part after the last ": " (`error_cause` in `src/ui/console/widgets.rs`),
  cut at its end; the whole text goes on hover. A page's header and the
  multimeter's line under Connect show an error the same way. `five_tabs_fit_the_bar_at_1200` checks five tabs at
  1200 px, a trip and readings only among them.

## Every page fits

- The window is never smaller than 1200 x 740 points, at any zoom
  (`min_window_size` in `src/app/mod.rs`).
- Every page fits at each window size of `SIZES` (1200 x 740, 1280 x 800,
  1440 x 900 and 1920 x 1080) and each display scale of `SCALES` (1, 1.5
  and 2; text is wider in points at 1.5 and 2), both in
  `src/ui/console/testing.rs`, in the demo states its tests list.
- The model is the meter's
  `the_whole_meter_page_fits_in_every_state_at_every_size`
  (`src/ui/console/meter/mod.rs`): each region is where `layout.rs` puts
  it, each named control lies inside its region and reaches into no other,
  no two controls of a region overlap, no text was cut by `fitted` and
  every hover text found its control. Each region's file adds a test of
  its own, such as `the_meter_trend_fits_at_every_size_and_scale`
  (`src/ui/console/meter/trend.rs`). The supply's
  `the_whole_page_fits_in_every_state_at_every_size`
  (`src/ui/console/supply/mod.rs`) and the multimeter's
  `the_whole_multimeter_page_fits_in_every_state_at_every_size`
  (`src/ui/console/multimeter/mod.rs`) check the same. The scope's test of
  that name (`src/ui/console/scope/mod.rs`) checks the regions, the cut
  texts and the hover texts; its regions' own tests place the controls
  (`assert_laid_out` in `src/ui/console/testing.rs`).
- Every supply gets these tests for free
  ([What a new device gets for free](testing.md#what-a-new-device-gets-for-free)).
  The page of a new kind brings its own, as the meter's, with a bench for
  its page ([The test bench](testing.md#the-test-bench)).
- The fit tests do not see a wrong value, a wrong colour or a page that
  looks wrong: capture the page in its demo states and look at each PNG
  ([Demo states and captures](testing.md#demo-states-and-captures)).

## Clicks

The click rules are in `src/ui/console/arming.rs`.

- Click hold (`too_soon`): a click that comes less than `CLICK_HOLD`
  (0.5 s) after the previous click on the same control, acted on or not,
  does nothing, so that a double click counts once. Nine controls hold
  today: the meter's Connect and Disconnect and its Record and Stop
  recording (`connect_click` and `record_click` in
  `src/ui/console/meter/mod.rs`), the multimeter's Connect and Disconnect
  and its Remote (`connect_click` and `remote_click` in
  `src/ui/console/multimeter/mod.rs`), the supply's
  output switch (`output_click` in `src/ui/console/supply/readouts.rs`),
  its Record and Stop recording (`record_click` in
  `src/ui/console/supply/trend.rs`) and its sequence's Start, Pause and
  Resume, and Next (`run_click` in `src/ui/console/supply/sequence.rs`;
  Stop takes every click). The supply's
  Connect and Disconnect (`connect_or_disconnect` in
  `src/ui/console/supply/mod.rs`) and the scope's Run and Stop
  (`toggle_run_stop` in `src/ui/console/scope/toolbar.rs`) do not.
- Two-click arming (`arm_click`, `still_armed`): the first click arms the
  control for `ARM_SECS` (3 s), and it reads "Click again", in amber (a
  button in `Look::Armed`). A second click at least `ARM_MIN_GAP` (0.5 s)
  and at most 3 s later acts; a sooner one arms it anew, so a burst of
  clicks never acts. The page repaints just after the arming ends
  (`repaint_after_end`) and drops the arming when its instrument
  disconnects. Five actions arm today: the meter's Reset of the session
  totals (`reset_click` in `src/ui/console/meter/mod.rs`), the multimeter's
  Reset of its statistics and trend (`reset_click` in
  `src/ui/console/multimeter/mod.rs`) and its Unlock (`unlock_button` in
  `src/ui/console/multimeter/side.rs`), the supply's Unlock (`unlock_button` in `src/ui/console/supply/side.rs`), and a
  memory recall while the output is on or was switched on by the page less
  than `ON_SETTLE` (2 s) ago (`recall_click` and `counts_as_on` in
  `src/ui/console/supply/memory.rs`).
- Every other action takes one click, also where something is lost or an
  output changes: Clear of the meter's trend (`clear_click`) and of the
  Logs page (`src/ui/console/logs.rs`), Store of a memory tile, the output
  switch, the apply of a setpoint (`apply_field` in
  `src/ui/console/supply/mod.rs`), "All outputs off", a recall while the
  output is off, a pick in a list of the multimeter's chips, also of a
  function that puts its test current on the leads, and Start, Pause,
  Resume, Stop and Next of a supply's sequence
  (`src/ui/console/supply/sequence.rs`), which never switches the output.
- Which controls of a new kind hold and which of its actions arm is part
  of its page design (below).

## A page for a new kind

The page of a new kind of instrument is designed before it is written, and
its design goes to a maintainer first, in the instrument's issue (the
template `.gitlab/issue_templates/Instrument-request.md`). The design
names:

- the regions at 1440 x 900 and at 1200 x 740 with their sizes, and the
  breakpoints between, as its `layout.rs` will have them;
- each control with its name, its piece of `controls.rs` or `widgets.rs`
  and what it sends;
- the readings with their units, their decimals, the widest value of each
  slot and each large reading's size per size step;
- the page while its instrument is not connected, connecting and failed:
  what is disabled and what its hover text says;
- which values are amber until confirmed, and how they go out: the
  maintainer decides in the design review between the two patterns there
  are, apply first as the supply's values or out by themselves as the
  scope's;
- which controls hold a click and which actions arm;
- for a kind with an output: which control switches it, and whether "All
  outputs off" reaches it (`Instrument::output_live` and
  `Instrument::switch_output_off` in `src/app/instrument.rs`);
- its keys and their hints in the status bar (`Instrument::keys` and
  `Instrument::hints`: the scope's shortcuts; the supply takes Enter and
  Esc in its `show`);
- the tab's chips and values, the most important value first;
- the demo states, one with every value at its widest among them, and what
  the mixed demo (`DemoVariant::Mixed` in `src/app/capture.rs`) shows of
  it, such as a failed connect.

The page's code follows the design the maintainer agreed to. Which files a
new kind adds: [AGENTS.md](../../AGENTS.md#you-want-to-add-a-device).
