# Supply pages

[Manual](README.md)

## Hanmatek HM310T

- Scan serial ports or enter the port manually
- Configure baud rate, slave address, and timeout
- Poll measured voltage, current, and power continuously
- Toggle the output state intentionally from the UI
- Apply voltage, current, OVP, and OCP setpoints
- Inspect basic protection and communication state

## FNIRSI IPS3608

- Auto-detect the port by USB ID (`2E3C:5740`) or pick it manually
- Poll output voltage, current, power, CV/CC mode, and protection state
- Toggle the output state intentionally from the UI
- Apply voltage, current, OVP, OCP, and OPP setpoints
- Save and recall memory presets M1-M6
- Inspect temperature, Ah/Wh metering, OTP/LVP, and device limits

## FNIRSI DPS-150

`experimental`: it starts in readings only, with Unlock right of Connect
(see below). Its id is `fnirsi-dps150`; it gets a tab when `BCP_DEVICES`
or the settings name it.

- Auto-detect the port by USB ID (`2E3C:5740`, which the IPS3608 shares)
  or pick it manually; Connect refuses a supply whose model is not a
  DPS-150, and the failed connect names the model it found
- Show the firmware and hardware versions, the input voltage and the
  temperature under Device; the header names the model and the limits
- Set OTP (degrees C, steps of 1), LVP (V, steps of 0.01), the display's
  brightness and the beeper's volume (levels 0 to 15) and the metering of
  energy and charge (on or off) in the Settings section, once unlocked;
  OTP and LVP go up to the maxima the supply reports in its state dump. An
  OTP below the supply's temperature or an LVP above its input voltage
  trips that protection at the supply, as an OVP below the output voltage
  trips OVP; the app itself never switches the output. Each setting was
  written and read back at a DPS-150; its brightness and volume run from 0
  to 15, and the page goes no higher
- Show the readings the supply pushes on its own, more than once a
  second, and a trip or a change between CC and CV at the next poll
- Apply voltage, current, OVP, OCP, and OPP setpoints, save and recall
  memory presets M1-M6, once unlocked; the voltage goes up to the most the
  supply gives on its input, at most 30 V, the current up to 5.1 A
- Its current reads low when something on the load's side also connects
  to the computer, such as an electronic load on USB: at the bench it read
  12 % low that way, because part of the return current went back through
  the USB cables. Set such a load over Bluetooth or by hand, or put a USB
  isolator in its cable
- From a USB-C charger it gives no more than the charger can: at the bench
  a 100 W charger held 65 W at the output, and 70 W tripped LVP. For more,
  use a stronger USB-PD source or a DC input

## The pages

Supply pages (HM310T, IPS3608 and DPS-150): one page for every supply,
with a header with the connection, Refresh and Connect or Disconnect;
readouts of voltage, current and power with the output switch and the Set
and Limit rows; a memory tile per preset slot (six on each); a trend with
Export CSV and Record, and the sequence drawer under it; and a column with
Protection, Settings for a supply that declares settings, Connection and
Device.

- The page shows what a supply has. On the IPS3608: the CV and CC lamps
  over the voltage and current readouts, energy and charge under the power
  readout, the OTP and LVP rows under Protection and the line below the
  connection buttons. On the HM310T: the Buzzer row under Device. The
  Connection section has the fields of the supply's settings: Port, Path
  and Timeout on both, Baud and Slave on the HM310T. Before a supply
  reports, its rows read `--`.
- Each readout has a headroom bar: voltage against OVP, current against
  OCP, power against OPP.
- Nothing moves for what a supply lacks. A supply without OVP, OCP or OPP
  keeps that row under Protection, with the label faded and "not available"
  in place of the stepper, and the headroom bar of that readout goes up to
  the supply's limit, captioned for example `max 30 V`; one without memory
  slots shows "not available" in the memory strip; one without a protection
  status shows no protection chip, in the header or under Protection.
  Nothing is sent for a field or a slot the supply lacks. The HM310T has
  no OPP: its power bar reads `max 300 W`.
- A click on - or + steps a value: Shift steps ten times as far, Alt one
  resolution step. A stepped value is amber with an apply and a discard
  button; nothing is sent until apply or Enter. Discard or Esc drops it.
  Set, Limit and the protection values go up to the HM310T profile's 30 V
  and 10 A; on the IPS3608 up to what it reports, at most its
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
- A supply whose driver declares settings beyond its setpoints and its
  OVP, OCP and OPP, such as a temperature limit, a display brightness or
  energy metering on or off, has a Settings section between Protection and
  Connection, a row per setting: the DPS-150 declares OTP, LVP,
  Brightness, Volume and Metering; a profile cannot declare one. A number
  or a level has a stepper and works as a protection value does: stepped
  or typed, amber, sent on apply or Enter, amber until the supply reports
  it, with one warning after 3 s, such as `<supply> did not confirm the
  LVP 10.50 V within 3 s`. It stays inside the setting's own bounds and,
  where the supply reports a lower maximum for it, below that one, typed
  values too. An on and off setting is a switch, as the buzzer is: a click
  sends the opposite of what the supply reports, and it is never amber. A
  setting the supply does not report reads "not available". A write of a
  setting never switches the output.
- Enter and Esc act only on the field or setting stepped or opened last. A
  press anywhere outside its row, a text or number field or the Port list taking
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
- A recall writes the preset's voltage and current setpoints and never
  switches the output. When the preset's current is below the current
  setpoint, the current goes first, so the new voltage never comes out
  under the old, higher limit; else the voltage goes first. If the second
  write fails, the log says which of the two the supply got, for example
  `Preset M1: current limit 1.000 A written, voltage setpoint not: ...`.
- One click on a memory tile recalls it, unless the output is on or the
  page switched it on less than 2 s ago. Then the first click arms the
  tile for 3 s: it keeps its voltage and current, in amber with a thicker
  amber outline, and its hover text reads `Click again within 3 s to
  recall M3: 9.00 V, 1.000 A`. A second click recalls if it comes at
  least 0.5 s and at most 3 s after the previous click on that tile. A
  click less than 0.5 s after it does not recall and arms the tile anew.
  A click on another tile arms that tile instead.
- The store button of a tile writes the setpoints the supply reports into
  that slot, with one click.
- The trend shows voltage and current, or power, over the last 1, 5 or 15
  minutes. It draws no line across more than 5 s without a sample.
- Export CSV, in the trend's header, saves the readings the trend holds,
  the last 15 minutes and at most 3600, to a CSV file named in the save
  dialog (it suggests `<id>-trend-<date>-<time>.csv`). Record saves every
  reading from the click on, a row each, to a file named the same way
  (`<id>-record-<date>-<time>.csv`), until Stop recording or the end of
  the connection (Disconnect or an error); each row is in the file as soon
  as the reading comes. Its hover text names the file and counts the rows.
  A supply that pushes its readings, as the DPS-150 does, gives a reading
  at the first poll after it pushed one, at most 0.5 s later; a poll with
  nothing new adds no row.
- A file has the header
  `time,t_s,voltage_V,current_A,power_W,output,regulation,protection` and
  a row per reading: the local time at which the app took the reading, in
  RFC 3339 with milliseconds (`2026-12-12T14:30:05.250+02:00`); the
  seconds since the file's first row; voltage, current and power with the
  decimals of the readouts, empty for a value that is not a number; `on` or
  `off`; `CV`, `CC`, or `unknown` for a supply that reports no mode or one
  the app does not know; and `OK`, the trips as the page shows them
  (`OVP | OCP`), or `unknown` for a supply that reports no protection
  state. A field with a comma, a quote or a line break is quoted, as CSV
  does.
- The log gets `Exported 1800 readings to <file>` after an export,
  `Recording to <file>` when a recording starts and `Recorded 42 readings
  to <file>` when it ends. A file that cannot be written gets an error
  line, and a recording ends at its first failed write.
- Export CSV works whenever the trend has readings, also while the supply
  is not connected; Record needs a connected supply that has reported. Both
  work in readings only, and neither sends anything to the supply. A click
  on Record or Stop recording less than 0.5 s after the previous click on
  it does nothing. Demo mode opens no save dialog: both are off there, with
  the hover text `Demo mode saves no file`.
- A protection that trips writes one warning to the log, such as `OCP
  tripped; the output is off`; a trip that stays latched writes no second
  one, and another protection that trips later writes its own.
- A poll that fails writes `Poll failed: <error>` to the log and dims the
  readings of the last good poll; the supply stays connected, and the next
  poll that succeeds shows them as usual again. The third failed poll in a
  row ends the connection with its error. The header then shows `Error`
  and the cause of the error, as the tab does, with the whole text on
  hover. A failed read or write of the serial port reads `serial I/O
  failed: <cause>`; where the port's device is gone, as when its USB plug
  is pulled, the cause reads `the port is gone (<system text>)`, such as
  `the port is gone (No such device or address)`.
- While a supply is not connected its last values are dimmed, and the
  output switch shows the state it last reported with the caption
  `last reported state`: switch the output off at the supply itself if it
  may still be on. Until it is
  connected and has reported since, only these controls work: Connect or
  Disconnect in the header and in the Connection section (Connect is off
  while connecting), the Connection section's fields and Scan ports, the
  trend controls and Export CSV, the sequence drawer and its program (not
  Start), and Refresh once the supply is connected.
- A supply whose device nobody has confirmed on the instrument
  (`experimental`) starts in readings only (see
  [Settings](README.md#settings-and-local-state)), and so does every supply
  in the demo state `supply-locked`. Its page shows the readings as on any
  other supply; the output switch reads `readings only` and the Connection
  section has the two lines `Readings only: nobody has confirmed yet that
  the` / `app sets this supply right. All outputs off skips it.` Every
  control that writes is disabled, with the hover text `Readings only:
  unlock control in the Connection section`: the output switch, Set, Limit,
  OVP, OCP and OPP, the settings, the memory tiles and their store buttons,
  and the buzzer; Enter applies nothing and no value becomes pending.
  Refresh, Connect, Disconnect, Scan ports, the connection fields and the
  trend, with Export CSV and Record, work. "All outputs off" skips such a
  supply and names it. Its tab carries
  the chip `R/O` while it is connected.
- Unlock, right of Connect, works while such a supply is connected and has
  reported. Its hover text says what it allows and to check each value at
  the supply: `Click twice to let the app set this supply: the output, the
  setpoints, the protection and the memory.` and `Nobody has confirmed yet
  that the app sets this supply right: check each value at the supply.`
  The first click arms it (`Click again`) for 3 s; a second click
  at least 0.5 s after the previous one unlocks control: the button reads
  `Unlocked`, the lines `Control unlocked. Check each value you set at` /
  `the supply: nobody has confirmed them yet.`, and the log gets `Control
  unlocked`. Nothing on the page moves. The unlock is kept in the settings
  until the profile's content or the driver's revision changes; then the
  supply starts in readings only again.
- Tab reaches only the page's text and number fields (Path, Baud, Slave
  and Timeout on the HM310T; Path and Timeout on the IPS3608), and the
  Port list while it is open. Space and Enter there send nothing.
- A trip shows in the tab as a chip with its bits, such as `OVP | OCP`;
  where they do not fit beside the supply's name, as `TRIP`, without the
  regulation mode. The page shows the bits in its header and under
  Protection.
- The IPS3608's Connection section has the line `Disconnect hands control
  back to the front panel.` only while it is connected; its row stays, so
  nothing moves. Its header and the Limits row of its Device section write
  the limits in one form, such as `36 V / 8 A`.
- From 1440 px page width the readouts use their large digits.

## Sequences

Every supply page has a sequence drawer: `Sequence` at the right of the
trend's header opens it in the bottom of the trend, and the cross at its
right closes it; the program stays for the next time. The app runs a
sequence on the supply's worker thread, not the supply: it needs the app
open and the supply connected until it ends.

- `List`: up to 50 steps, each with a voltage, a current and a dwell of
  0.1 s to 86400 s; + adds a step after the last, a copy of it, and - at a
  row removes it (one step stays). Cycles (1 to 9999), First and Last say
  which steps each cycle runs and how often. With `Manual: each step holds
  until Next` a step holds until Next instead of its dwell.
- `V sweep`: the voltage from Start to Stop by Step, at a fixed current,
  each step held for its dwell; `I sweep` the same for the current at a
  fixed voltage. The last step is Stop, also where it is closer to the
  step before than Step. The line beside them gives the number of steps
  and the time they take. A sweep runs once.
- Every voltage and current is kept to the limits the supply reports: a
  typed value above the limit becomes the limit, and each step is kept
  again to the limits the supply reports when the step goes out, since a
  supply's limit may follow its input voltage. Editing sends nothing.
- Start sends the program to the worker, which writes the first step at
  once and each next step when the dwell of the one before is over. Each
  step writes the current and the voltage in the order of a recall: the
  current first when it goes below the present current setpoint, else the
  voltage first. Every step is read back, and the polls go on between the
  steps. The log gets `Sequence started: steps 1 to 3, 2 cycles` or the
  sweep's values, but no line per step.
- A sequence never switches the output, on or off: it sets the values,
  and with the output off nothing comes out, which the drawer says.
  Switch the output on with the switch, before or during the sequence.
- Pause holds the step that runs with what is left of its dwell, Resume
  goes on with it, and Next writes the next step of a manual sequence.
  Stop ends the sequence; the supply keeps the setpoints of its last step.
  A click on Start, on Pause or Resume, or on Next less than 0.5 s after
  the previous click on the same button does nothing, so a double click
  counts once: it never writes two steps of a manual sequence at once or
  pauses and resumes at once. Stop takes every click.
- A sequence ends by itself on Disconnect, a new Connect, a connection
  that ends with an error, a protection trip the supply reports, the
  output switched off (by the switch or "All outputs off") and the output
  reported off after it was reported on during the sequence. "All outputs
  off" also ends a sequence on a supply whose output is off already, or
  that it skips in readings only, as Stop does, without a write. The log
  says why, such as `Sequence stopped: protection trip OVP`, as a warning
  for a trip, a lost connection or an output the supply reported off. A
  failed write of a step ends it too and says which setpoint the supply
  got.
- While a sequence runs, pauses or waits for Next it holds the voltage and
  current: Set, Limit, the memory tiles and their store buttons are off,
  with the hover text `A sequence sets the voltage and current: stop it
  first`, and the worker refuses a write of the voltage or the current
  setpoint and a recall; a store changes no setpoint, and the worker
  writes one. The protection values, the output switch and the buzzer
  work. The program cannot change until the sequence ends. Start drops a
  stepped or sent Set and Limit, as a recall does.
- Start works only while the supply is connected, has reported, is not in
  readings only and reports no trip. Pause and Stop work in readings only
  too; they write nothing.
- The drawer shows where the sequence stands, such as `Running: step 2 of
  1 to 3, cycle 1 of 2`, the setpoints the step wrote and what is left of
  its dwell; the row of the step that holds is marked. The trend's header
  shows `Sequence running`, `Sequence paused` or `Sequence waits for Next`
  while the drawer is closed too. The demo state `supply-sequence` opens
  the drawer with a list running at its second step.
