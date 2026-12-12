# Manual

## Every page

The app has fixed pages with nothing to drag or resize. A tab bar shows
the connection, state and key values of every active instrument (see
[Active devices](#active-devices)) on every page, offers Connect for an
instrument that is not connected, and has "All outputs off" for the
supplies; it skips a supply in readings only (see
[Settings](#settings-and-local-state)) and names it in its hover text and
its log line. While no connected supply it can switch has its output on,
the button is disabled, and its hover text names the supplies in readings
only with their output on and those whose connection ended while their
output was last reported on: switch these off at the supply itself. The
tab of a connected supply in readings only carries the chip `R/O`. A tab
never loses the instrument's name: where a trip's bits do not fit beside
it, the tab shows the chip `TRIP` in their place, without the regulation
mode, and the page shows the bits. A tab whose connection failed shows the
cause first, for an error such as `Failed to open <port>: <cause>` the
part after the last colon, cut at its end if it must be; the whole text is
on hover and in the log. A page's header shows the cause the same way. A
serial port whose device is gone, such as a supply whose USB plug was
pulled, gives the cause `the port is gone (<system text>)`, such as `the
port is gone (Broken pipe)`. The
status bar shows the latest log entry, and there is a Logs
page: each entry with its time, level, source and message. A device's
entries have its device id as the source, such as `fnirsi-ips3608` (each
device's id names its page in [docs/devices/](../devices/)), the app's own
entries `app`. Each instrument has its own page.

- [Oscilloscope page](oscilloscope.md): Rigol DHO924S
- [Supply pages](supplies.md): Hanmatek HM310T, FNIRSI IPS3608, FNIRSI
  DPS-150 and every other supply the app has
- [FNB58 page](meter.md): FNIRSI FNB58
- [Multimeter page](multimeter.md): Rigol DM858

Each device has its own document in [docs/devices/](../devices/).

The window cannot be made smaller than 1200 x 740, at any zoom (Cmd and +
or -).

## Demo mode

The UI can be looked at without instruments. Demo mode fills the app with
fixed sample data and neither reads nor writes `settings.toml`. It runs
without the instrument workers, so nothing in it, Connect and Scan
included, reaches a device:

| Variable | Values | Effect |
|---|---|---|
| `BCP_DEMO` | `1`, `connected`, `mixed` | demo mode; `mixed` shows a disconnected, a failed and a missing instrument |
| `BCP_DEVICES` | comma-separated device ids, e.g. `fnirsi-ips3608,fnirsi-fnb58` | the instruments that get a tab, in this order (see [Active devices](#active-devices)) |
| `BCP_TAB` | the id of an active device, e.g. `fnirsi-ips3608` (each device's id names its page in [docs/devices/](../devices/)), the old name of one that has one (`rigol`, `hanmatek`, `fnirsi`, `fnb58`) or `logs` | page to start on |
| `BCP_WINDOW` | `<width>x<height>`, e.g. `1200x740` | window size in points |
| `BCP_CAPTURE` | path of a `.png` file | save the window once, then quit |
| `BCP_STATE` | comma-separated: `scope-off`, `scope-failed`, `no-channel`, `no-waveform`, `wave-error`, `wide`, `drawer`, `tab-export`, `tab-device`, `fit`, `armed` (the oscilloscope), `supply-wide`, `supply-off`, `supply-trip`, `supply-pending`, `supply-armed`, `supply-power`, `supply-locked`, `supply-sequence` (every supply), `meter-off`, `meter-idle`, `meter-wide`, `meter-cleared`, `meter-armed` (the FNB58), `multimeter-off`, `multimeter-overload`, `multimeter-ac`, `multimeter-ohm`, `multimeter-raw`, `multimeter-waiting`, `multimeter-wide`, `multimeter-armed`, `multimeter-locked`, `multimeter-list`, `multimeter-console` (the multimeter) | states of the demo data |

`BCP_TAB`, `BCP_WINDOW`, `BCP_CAPTURE` and `BCP_STATE` only work together
with `BCP_DEMO`. In demo mode nothing is fetched from an instrument and no
file dialog opens. A wrong value ends the start with exit code 2 and one
line that says what is wrong, also a `BCP_TAB` of an instrument that is not
active and a state that no active instrument takes.

The six variables of the project's old name (`HCP_DEMO`, `HCP_UI`,
`HCP_TAB`, `HCP_WINDOW`, `HCP_CAPTURE`, `HCP_STATE`) end the start with exit
code 2 and a line that names the new variable; `HCP_UI` names none, because
its option went with the Classic interface. Other names that start with
`HCP_` are left alone. Other names that start with `BCP_` are not read: a
mistyped name is ignored without a message, so a mistyped `BCP_DEMO` starts
a normal run.

```bash
mkdir -p target/captures
BCP_DEMO=1 BCP_TAB=fnirsi-ips3608 BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/fnirsi.png cargo run
```

## Active devices

The tab bar has a tab for each active device, at most five. Which ones, and
in which order:

1. `BCP_DEVICES`, comma-separated device ids, for example
   `BCP_DEVICES=fnirsi-ips3608,hanmatek-hm310t`. It works in demo mode and in
   a normal start, and the app never writes it into the settings. An empty
   value (`BCP_DEVICES=` or only blanks) counts as unset, as for every `BCP_`
   variable. An unknown id (`all` is one), an id named twice, commas without
   any id (`BCP_DEVICES=" , "`) or more than five ids end the start with exit
   code 2 and one line that says which.
2. Else `active_devices` in `settings.toml`, for example
   `active_devices = ["fnirsi-ips3608", "fnirsi-fnb58"]`. The app keeps it
   as it is. An unknown or repeated id there is left out with a warning on
   the Logs page; of more than five, the first five get a tab, with another
   warning; if no id is left, the starter list. A value that is not a list
   of strings (device ids), such as `active_devices = "fnirsi-ips3608"`,
   counts as unset: it is left out with a warning on the Logs page, the rest
   of the file loads, and the next save does not write it back.
3. Else the starter list: `rigol-dho924s`, `hanmatek-hm310t`,
   `fnirsi-ips3608`, `fnirsi-fnb58`.

A device that is not active has no tab, no worker, no port scan and no demo
data, and "All outputs off" leaves it alone. Its settings stay in the file
as they are. Demo mode reads no settings: there `BCP_DEVICES` or the starter
list decides.

## Settings and Local State

The app stores persistent settings in `settings.toml` under the OS config
directory.

- macOS: `~/Library/Application Support/benchControlPlatform/settings.toml`
- Linux: typically `~/.config/benchControlPlatform/settings.toml`

Every start outside demo mode that finds no `settings.toml` in the new folder
copies the one from the folder `homeControlPlatform`, if there is one, and
leaves the old file as it is. So removing the new file brings the old values
back on the next start: to reset to the defaults, move the old file away too.

Persisted values include the selected tab, Rigol connection defaults, Hanmatek
and IPS3608 serial defaults, the DM858's connection, measurement slot configuration, waveform
polling rate, and the last export directory. The keys `card_layouts`, `layout_profiles` and
`ui_mode` of an older file are ignored and dropped at the next save; a stored
Overview tab opens the oscilloscope page.

The page that was open is stored twice: `tab` holds its device id or `logs`,
`selected_tab` its old name (`Rigol`, `Hanmatek`, `Fnirsi`, `Fnb58` or
`Logs`), which an older build reads; a device without an old name leaves
`selected_tab` as it was. At the start the page `tab` names opens if its
device is active; else the page `selected_tab` names, if its device is
active; else the first page. The active devices can be set with
`active_devices` (see [Active devices](#active-devices)). An older build
ignores `tab` and `active_devices`, and its next save drops them.

Each supply keeps its connection settings in a table of its own, named by its
device id. The app writes them like this:

```toml
[devices.fnirsi-ips3608]
port = "/dev/cu.usbmodem14201"
timeout_ms = 1000

[devices.hanmatek-hm310t]
baud = 9600
port = "/dev/cu.usbserial-1420"
slave = 1
timeout_ms = 400
```

The app reads each value from the table first. A value missing there, or one
of the wrong type, comes from the older keys (`hanmatek_port`,
`hanmatek_baud`, `hanmatek_slave`, `hanmatek_timeout_ms`, `fnirsi_port`,
`fnirsi_timeout_ms`), else from its default, so a file without tables loads
with all its values. A number outside the range of its field on the page is
brought to the nearer end of it, such as `slave = 0` to 1 and
`timeout_ms = 0` to 100 on the HM310T (Baud 1200 to 115200, Slave 1 to
247, Timeout 100 to 5000 ms; on the IPS3608 Timeout 200 to 5000 ms). On
every save the app writes the tables of the active supplies and the older
keys with the same values, so a build before 0.7.0 keeps working with the
file: it reads the older keys and ignores the tables. Tables with other
names, and keys in a supply's table that the app does not use, are kept as
they are. A build before 0.7.0 drops all the tables at its next save, and
with them the keys the app does not use and the tables with other names.

The oscilloscope keeps its settings in the same way, in the table
`[devices.rigol-dho924s]`:

```toml
[devices.rigol-dho924s]
host = "192.168.1.50"
port = 5555
timeout_ms = 3000
waveform_rate_hz = 4

[[devices.rigol-dho924s.measurement_slots]]
channel = 1
kind = "Frequency"
```

The table holds four `measurement_slots`, one shown here. Each value comes
from the table; one missing there, or of the wrong type, from the older keys
(`rigol_host`, `rigol_port`, `rigol_timeout_ms`, `rigol_measurement_slots`,
`rigol_waveform_rate_hz`), else from its default; a port of 0 is its
default, and a `timeout_ms` outside 100 to 20000 is brought to the nearer
end. Every save while the
oscilloscope is active writes the table and the older keys with the same
values; while it is not active, both stay in the file as they are and may
disagree. A slot list with fewer than four slots or a channel other than 1
to 4 is filled up from the default slots; a polling rate other than 2, 4, 8,
12 or 20 is used as 4 and kept in the file as it is.

A build of 0.7.0 or 0.8.0 reads the older keys and keeps the table as it is:
a change it saves reaches the older keys only, and this app, which reads the
table first, does not see it and, with the oscilloscope active, writes the
table's values over it at its next save. To keep such a change, remove the
table `[devices.rigol-dho924s]` (with its `measurement_slots` blocks) before
starting this app. A build before 0.7.0 drops the table, as it drops every
table.

The multimeter keeps its settings in the table `[devices.rigol-dm858]`,
beside the oscilloscope's:

```toml
[devices.rigol-dm858]
host = "192.168.1.60"
port = 5025
timeout_ms = 1000
```

It has no older keys. A value missing in the table, or of the wrong type,
is its default (no host, port 5025, 1000 ms), and so is a port outside 1
to 65535; a `timeout_ms` outside 200 to 5000 is brought to the nearer end.
Every save while the multimeter is active writes the table and keeps its
other keys. The DM858 is `verified`, so its page sets from the first
click; the app ignores a key `unlocked` in its table and leaves it as it
is. A multimeter with the status `experimental` starts locked: no write
and no line of its console leaves the app. It is unlocked only while its
table holds the key `unlocked` with the mark of the writes this build sends,
`revision` and a number, for example `unlocked = "revision 1"`. Unlock on
its page (see [Multimeter page](multimeter.md)) unlocks it, and the app
writes the key while it is unlocked. A mark that does not match, because
the writes changed, starts it locked again and stays in the table until
the next unlock writes the new one.

A supply whose device nobody has confirmed on the instrument
(`experimental`, such as the FNIRSI DPS-150) starts in readings only: the
app sends it no write, and "All outputs off" skips it and names it. It is
unlocked only while its table holds the key `unlocked` with the mark of
what it runs on now: `profile` and 16 hex digits for a profile, which change
with any value of the profile but not with its comments, blank lines or key
order, or `revision` and a number for a driver, for example
`unlocked = "profile 0123456789abcdef"`. Unlock on the supply's page (see
[Supply pages](supplies.md)) unlocks it, and the app writes the key while the
supply is unlocked. A mark that does not match, because the profile or the
driver changed, starts the supply in readings only again and stays in the
table until the next unlock writes the new one. A build from before the key
keeps it in the table as read; a build from before the tables drops it with
them.

An entry of `devices` that is not a table, such as
`devices.fnirsi-ips3608 = 5`, is left out with a warning on the Logs page,
and so is a `devices` that is not a table; the rest of the file loads. The
next save does not write a left-out value back: an active supply writes its
own table in its place, with the values it uses, and any other is gone from
the file. An `active_devices` that is not a list of strings is left out in
the same way (see [Active devices](#active-devices)). A slot list of the
wrong type, such as `rigol_measurement_slots = 5`, is kept in the file as it
is; the oscilloscope takes the table's slots or else the default slots, and
writes its slots over it at the next save while it is active. A value of the
wrong type under any other top-level key, such as `rigol_port = "5025"`,
still costs the whole file: the app starts with the default settings and the
warning `Using default settings: ...` on the Logs page, and its next save
writes them over the file.

## Hardware tests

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

Hardware check against a DM858 on the network (read-only: it asks for the
identity, one reading with its value in the base unit and the setup, and
prints them). The multimeter's
keys are locked while it runs and free again when it ends. Set the
multimeter's address; `DM858_PORT` sets a port other than 5025:

```bash
DM858_HOST=<address> cargo test dm858_hardware -- --ignored
```

Hardware checks against a connected DPS-150, one at a time, since both
open its port. The first only reads: it opens the session, reads the
identity, the state dump and a few seconds of what the supply pushes, and
prints them. The second needs the output off and refuses otherwise; it
nudges each setting one step to the side that protects more (brightness
and volume down a level, OTP down 1 degree, LVP up 0.1 V, metering
switched), prints the echo of each write, reads them back and restores
them, and writes nothing else:

```bash
DPS150_PORT=/dev/cu.usbmodemXXXX cargo test dps150_hardware_reads -- --ignored --nocapture
DPS150_PORT=/dev/cu.usbmodemXXXX cargo test dps150_hardware_settings -- --ignored --nocapture
```
