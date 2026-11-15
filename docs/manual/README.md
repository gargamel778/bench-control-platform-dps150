# Manual

## Every page

The app has fixed pages with nothing to drag or resize. A tab bar shows
the connection, state and key values of all four instruments on every page,
offers Connect for an instrument that is not connected, and has "All outputs
off" for the supplies. The status bar shows the latest log entry, and there
is a Logs page: each entry with its time, level, source and message. A
supply's entries have its device id as the source (`hanmatek-hm310t`,
`fnirsi-ips3608`), the oscilloscope's `rigol`, the FNB58's `fnb58` and the
app's own `app`. All four instruments have their own pages.

- [Oscilloscope page](oscilloscope.md): Rigol DHO924S
- [Supply pages](supplies.md): Hanmatek HM310T and FNIRSI IPS3608
- [FNB58 page](meter.md): FNIRSI FNB58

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
| `BCP_TAB` | `rigol`, `hanmatek`, `fnirsi`, `fnb58`, `logs` | page to start on |
| `BCP_WINDOW` | `<width>x<height>`, e.g. `1200x740` | window size in points |
| `BCP_CAPTURE` | path of a `.png` file | save the window once, then quit |
| `BCP_STATE` | comma-separated: `scope-off`, `scope-failed`, `no-channel`, `no-waveform`, `wave-error`, `wide`, `drawer`, `tab-export`, `tab-device`, `fit`, `armed`, `supply-wide`, `supply-off`, `supply-trip`, `supply-pending`, `supply-armed`, `supply-power`, `meter-off`, `meter-idle`, `meter-wide`, `meter-cleared`, `meter-armed` | states of the demo data |

The last four only work together with `BCP_DEMO`. In demo mode nothing is
fetched from an instrument and no file dialog opens.

The six variables of the project's old name (`HCP_DEMO`, `HCP_UI`,
`HCP_TAB`, `HCP_WINDOW`, `HCP_CAPTURE`, `HCP_STATE`) end the start with exit
code 2 and a line that names the new variable; `HCP_UI` names none, because
its option went with the Classic interface. Other names that start with
`HCP_` are left alone. Other names that start with `BCP_` are not read: a
mistyped name is ignored without a message, so a mistyped `BCP_DEMO` starts
a normal run.

```bash
mkdir -p target/captures
BCP_DEMO=1 BCP_TAB=fnirsi BCP_WINDOW=1440x900 BCP_CAPTURE=target/captures/fnirsi.png cargo run
```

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
and IPS3608 serial defaults, measurement slot configuration, waveform polling rate, and the
last export directory. The keys `card_layouts`, `layout_profiles` and
`ui_mode` of an older file are ignored and dropped at the next save; a stored
Overview tab opens the oscilloscope page.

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
