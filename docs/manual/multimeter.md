# Multimeter page

[Manual](README.md)

## Rigol DM858

- Read the DM858 bench multimeter over LAN (SCPI over TCP, port 5025)
  twice a second: the reading with its function, range and rate
- Minimum, maximum, average and the number of samples, kept by the app
- Trend of the readings over the last 1, 5 or 15 minutes
- Function, range and rate set from the page
- Remote: the app locks the multimeter's keys again after Local
- A SCPI console for everything else

The multimeter is not among the devices the app starts with. It gets a tab
when `BCP_DEVICES` or `active_devices` in the settings names
`rigol-dm858`, for example `BCP_DEVICES=rigol-dho924s,rigol-dm858` (see
[Active devices](README.md#active-devices)).

## The page

Multimeter page: a band across the top with the reading in large digits
and, under it, the chips of its function, range and rate; a row of
statistics with Reset; the trend, with the console's drawer under it when
it is open; and a column with Connection, Device and Control. The right
part of the band, the place of a second reading, stays empty.

- Connection: Host, Port (5025 by default) and Timeout, the reply deadline
  of each query (1000 ms by default, 200 to 5000 ms), Connect or
  Disconnect, and Remote. The values are kept in the table `[devices.rigol-dm858]` of
  the settings (see [Settings](README.md#settings-and-local-state)).
  Without a host Connect sends nothing and the Logs page says so. A failed
  connect shows the cause of its error under the button, as a tab does,
  the whole text on hover; a model that
  does not start with `DM858` ends the connect as an error that names it.
  Device shows the model, the serial number and the firmware the
  multimeter names.
- While the app is connected, the multimeter locks its keys and shows its
  remote icon. Local at the multimeter frees them while the app stays
  connected and reads on, and the page follows a function or a range
  changed at the multimeter. After Local the multimeter stays local for
  the rest of the connection: then its panel and the page both set it.
  Disconnect frees the keys too.
- The reading has six significant digits in the unit of its magnitude: mV
  or V in DC and AC voltage, uA, mA or A in DC and AC current, Ohm, kOhm
  or MOhm in resistance, Ohm in continuity, nF, uF or mF in capacitance.
  The multimeter sends its number in the unit its display uses on the
  range; the app asks for the setup before and after each reading. It
  drops the reading when the two differ, or when the function of the
  reading and the function of the setup are both known and differ, so a
  poll in which auto range or the function moves shows nothing new. When
  the app knows only one of the two, the reading is shown as sent.
  From 1360 px page width the digits are larger. Without a connection, and
  while the multimeter has no reading yet, it shows `--`.
- The multimeter answers one value, `9.90000000E+37`, for three things and
  does not say which: no reading yet after a change of function, no
  reading while its range moves, and a value out of range. For up to ten
  polls after Connect or a change of function the page shows `--`, until
  the first value; after that it shows OVERLOAD in red, and OPEN in
  continuity. Its hover text says that the reply does not tell the cases
  apart.
- A frequency is shown as the multimeter sent it, the number and its
  token, such as `9.99990526E+01 FREQ`: the multimeter sends it in the
  unit of its display, Hz or kHz, and no reply says which, so read the
  unit on the multimeter's display. A line after the chips says so:
  `Shown as sent, not counted: read the unit, Hz or kHz, on the
  multimeter's display`; the reading's hover text too. So are shown a
  function the app does not know (4-wire resistance, diode, period and
  temperature were not seen at the instrument) and a reading on a range
  whose unit was not measured, with the line `Shown as sent, not counted`.
  None of them enters the statistics or the trend: while one is shown and
  nothing was counted, Samples reads `not counted` and the trend `A
  reading shown as sent is not counted`.
- After a failed poll the reading is grey until the next poll that
  answers, and the Logs page has the error. Three failed polls in a row
  end the connection with the last error; the next Connect opens it again.
  A reply that came so late that the multimeter's replies are out of step
  ends the connection at the next poll or the one after, with an error
  that says so; Connect again to read in step.
- The chips: the function; the range, `AUTO` while the multimeter picks
  the range itself, none in continuity and frequency; the rate, SLOW,
  MEDIUM or FAST (another in power line cycles, `PLC`), only in DC
  voltage, DC current and resistance, the functions that have one to read.
  The largest resistance range reads `50 MOhm`, as the multimeter's panel
  names it. A new function or range shows at the next poll, so the range
  follows auto range; whether the range is on auto and the rate are read
  with the first poll, at a new function or range and every ten polls, so
  a change of them alone shows within 5 s. Until they are read for the
  function shown, its chip stands alone.
- Control: the DM858 is `verified`, so its page sets from the first
  click. The block Control then has no button; its lines say what the
  page sets and what Local and Remote do. A multimeter with the status
  `experimental` starts locked and only reads, as `multimeter-locked`
  shows: the block Control says so, and its chips open no list. Unlock
  at the right of its header, enabled while connected, unlocks
  control with two clicks: the first arms it ("Click again") for 3 s, a
  second click at least 0.5 s and at most 3 s later unlocks; it then reads
  "Unlocked", disabled. Its hover text asks to check each setting on the
  multimeter's display, since nobody has confirmed yet that the app sets
  this multimeter right. The Logs page gets `Control unlocked`, and the
  settings keep the unlock for this version of the writes (see
  [Settings](README.md#settings-and-local-state)); a version whose writes
  changed starts locked again. While control is locked, no write and no
  line of the console leaves the app.
- Free or unlocked, the chips of function, range and rate are lists: the
  eight functions; `AUTO` and the ranges of the function; SLOW, MEDIUM and
  FAST, the rate's 20, 5 and 0.4 power line cycles. The row in use is
  marked. A pick sends its setting at once, the list closes, and the chip
  goes on showing what the multimeter reports: the app reads the setup
  back right after the write. Without a reading only the function chip
  has a list, and the range and rate chips have one only where the
  function has a range or a rate. Resistance, continuity and capacitance
  put the multimeter's test current on the leads, and the function list's
  hover text says to connect the leads for the function first.
- A setting the multimeter did not take, as read back, is a line in amber
  after the chips, such as `The multimeter did not take the range 10 V`,
  and a warning on the Logs page. It stays until the next pick, a change
  of the connection or Remote.
- Remote, right of Connect or Disconnect and enabled while connected, also
  while control is locked: the app closes the connection and opens it
  again, which locks the multimeter's keys after Local; its display shows
  "unlocked" for a moment. The page stays connected and keeps its
  statistics and its trend, and the Logs page gets `Remote: the
  connection was closed and opened again`. If the new connection does not
  open, or another instrument answers, the connection ends with its error.
  A click on Remote less than 0.5 s after the previous click on it does
  nothing.
- Console, at the right of the trend's head, opens the console's drawer
  under the trend, also while locked or not connected, to read its log;
  it stays closed in a window that leaves the trend less than 200 points.
  Type a line into the field and send it with Query, which waits for one
  line of reply, or with Send, for a command without a reply; Enter sends
  a line with a question mark as a query and any other as a command. Up
  and Down step through the lines sent. Query, Send and Enter send only
  while connected and control is not locked. The log shows each line with
  its time, its reply, a reply that came late as `late: <text>`, and an
  error in red, such as `no reply within 1000 ms`; the Logs page gets the
  reply and the errors too. The console refuses, and sends nothing, a
  line with a line break, a line with a question mark sent with Send (use
  Query, so that its reply is read), and `SYSTem:REMote`, which the
  multimeter's firmware does not know (Remote reconnects instead). After
  every line it sends, the app asks the multimeter `*IDN?` and reads until
  its identity comes, so that a late reply is never taken for a reading;
  without the identity the connection ends, and Connect opens it again.
  The console is your own tool: a LAN setting sent there can cut the
  connection, `*RST` resets the multimeter, and `SYSTem:ERRor?` empties
  its error queue.
- Stats: minimum, maximum and average of the values, and Samples, kept by
  the app, not the multimeter's own statistics. A sample is one poll's
  answer, two a second: the app cannot tell whether the multimeter has
  measured anew in between, so a slow measurement is sampled more than
  once, and the average is an average over time at that pace. Replies out
  of range are counted apart, named in the hover text of Samples, and
  enter neither minimum, maximum nor average. The statistics restart at a
  new function, at a new connection and on Reset, but not at Remote.
  They stay after Disconnect or a lost connection, grey.
- Reset needs a connection and two clicks. The first arms it ("Click
  again") for 3 s; a second click at least 0.5 s and at most 3 s after the
  previous click on it restarts the statistics and the trend. A click less
  than 0.5 s after the previous one does not reset and arms it anew, so a
  burst of clicks never resets. Leaving the page or a change of the
  connection disarms it. Reset sends nothing to the multimeter.
- The trend shows the values since the statistics restarted, over the last
  1, 5 or 15 minutes (5 minutes at the start), the newest at the right,
  with the function's name in its corner. Its axis has the unit of the
  largest value and three decimals. A reply out of range leaves a gap. The
  trend restarts with the statistics, and with fewer than two values in
  its window it shows "No readings yet", also while Samples counts one
  (with a reading shown as sent, the text above).
  The window sends nothing and works without a connection.
- A click on Connect or Disconnect less than 0.5 s after the previous click
  on it does nothing, also when that click did nothing itself, so a double
  click on Disconnect does not connect again. Connect is off while
  connecting.
- The tab shows the function's short text (DCV, ACV, DCI, ACI, R 2W, CONT,
  CAP, FREQ), or the token as sent, and the reading as the band shows it.
- The wheel over the page changes nothing.

In demo mode the multimeter is connected to `192.168.1.60` and has five
minutes of a DC voltage near 10 V on the fixed 10 V range, rate SLOW;
with `BCP_DEMO=mixed` its connect failed. Its page is free, as the DM858
is `verified`. Demo mode reaches no multimeter, so a pick in a
list of the demo's page sends nothing and shows nothing new. Its states
for `BCP_STATE`
([Demo mode](README.md#demo-mode)):

- `multimeter-off`: disconnected; reading, setup and identity are gone,
  the statistics and the trend stay.
- `multimeter-overload`: OVERLOAD in DC voltage.
- `multimeter-ac`: the mains in AC voltage on the fixed 750 V range, which
  has no rate.
- `multimeter-ohm`: a resistance in kOhm on auto range.
- `multimeter-raw`: a frequency, shown as sent.
- `multimeter-waiting`: frequency before its first value, its setup not
  read yet.
- `multimeter-wide`: the widest texts of the page: reading, chips, host
  and model.
- `multimeter-armed`: Reset armed.
- `multimeter-locked`: control locked, as a multimeter with the status
  `experimental` starts: Unlock in the block Control, the chips without
  lists, the console's Query and Send off.
- `multimeter-list`: the list of the function chip open.
- `multimeter-console`: the console's drawer open with four entries: two queries with their replies, a command, and
  `SYSTem:REMote` refused.
