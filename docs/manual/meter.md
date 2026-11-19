# FNB58 page

[Manual](README.md)

## FNIRSI FNB58

- Auto-detect the meter by USB ID (`2E3C:5558`) and show its serial number
- Stream voltage, current, power, D+/D-, and temperature at 100 samples/s,
  shown as 100 ms averages
- Trend of voltage, current and power as three strips over the last 30 s
  to 10 min
- Energy (mWh), capacity (mAh), duration, and peak current/power integrated
  from every 10 ms sample; reset from the UI or on connect
- Record every raw 10 ms sample to a CSV file (`t_s`, `voltage_V`,
  `current_A`, `power_W`, `dp_V`, `dn_V`, `temp_C`; `t_s` counts from the
  recording start); the recording stops on disconnect or a stream error

## The page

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
  window is 30 s, 1 min, 5 min or 10 min. With fewer than two readings the
  strips show "No readings yet", as the trends of the other pages do.
- A click or the wheel on the strips does nothing, and they show no values
  under the pointer.
- One click on Clear empties the trend and leaves the totals and the
  recording alone.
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
- The tab shows the recording's time as the header does, such as
  `REC 00:03:12`, also past 99 minutes (`REC 123:45:59`). While the last
  scan found no meter, the tab reads "No meter found" with Connect, the
  same button as in the header; Scan is in the Device section.
- Connect is off while connecting; Record and Reset need a connection.
  While the meter is not connected and no recording runs, only Connect,
  Scan, Clear and the window work.
- Tab reaches nothing on the page; Space and Enter after Tab send nothing.
