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

## The pages

Supply pages (HM310T and IPS3608): one page for every supply, with a
header with the connection, Refresh and Connect or Disconnect; readouts of
voltage, current and power with the output switch and the Set and Limit
rows; a memory tile per preset slot (six on both); a trend; and a column
with Protection, Connection and Device.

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
  trend controls, and Refresh once the supply is connected.
- A supply whose device nobody has confirmed on the instrument
  (`experimental`) starts in readings only (see
  [Settings](README.md#settings-and-local-state)), and so does every supply
  in the demo state `supply-locked`. Its page shows the readings as on any
  other supply; the output switch reads `readings only` and the Connection
  section has the two lines `Readings only: nobody has confirmed yet that
  the` / `app sets this supply right. All outputs off skips it.` Every
  control that writes is disabled, with the hover text `Readings only:
  unlock control in the Connection section`: the output switch, Set, Limit,
  OVP, OCP and OPP, the memory tiles and their store buttons, and the
  buzzer; Enter applies nothing and no value becomes pending. Refresh,
  Connect, Disconnect, Scan ports, the connection fields and the trend
  work. "All outputs off" skips such a supply and names it. Its tab carries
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
