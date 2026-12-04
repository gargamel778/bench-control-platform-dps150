# Sim PSU

[README](../../README.md)

| Maker | Model | Kind | Status | Transport |
|---|---|---|---|---|
| Simulated | Sim PSU | power supply | `simulated` | none (simulated in memory) |

A power supply that lives in memory: no instrument, no port, no protocol.
A new supply driver starts as a copy of its folder; the steps are
[way 2 of the recipe for adding a device](../contributing/adding-a-device.md#way-2-a-driver),
and a supply that speaks Modbus RTU with plain registers is a profile
instead ([way 1](../contributing/adding-a-device.md#way-1-a-profile)).
`SimSupply` in `src/devices/sim_psu/model.rs` is the supply;
`src/devices/sim_psu/driver.rs` puts it behind the supply contract
`SupplyDriver` of `src/kinds/supply/`. The supply worker shared by every
supply (`src/kinds/supply/worker.rs`) drives it, and the supply page draws
it from its `INFO` and its data, so it runs worker, events and page end to
end without hardware. How the page works is in the
[manual](../manual/supplies.md).

## Status

`simulated`: there is no instrument to try it on. The test
`sim_psu_runs_end_to_end_through_the_worker` in `src/devices/sim_psu/mod.rs`
runs it through the worker, and the tests of the supply page run for every
supply of the device list, this one included.

## What it simulates

- Voltage and current setpoints, OVP, OCP and OPP, an output and six
  presets, M1 to M6.
- A fixed 10 ohm load on the output. With the output on, the supply is in
  constant voltage (CV) while the load draws at most the current setpoint
  (`V / 10 <= I`): the voltage is the setpoint and the current `V / 10`.
  Else it is in constant current (CC): the current is the setpoint and the
  voltage `I * 10`. With the output off it measures nothing.
- A reading above OVP, OCP or OPP trips that protection: the output goes
  off and the page shows the trip. The next switch of the output, on or
  off, clears it; while the load still draws too much, switching on trips
  again at once.
- A recall sets the voltage and current setpoints from the preset and
  leaves the protection values as they are. The output stays as it was,
  unless the new setpoints take the reading above a protection value: then
  that protection trips, as after any setting.
- Connect opens nothing and always succeeds. Each connect starts a new
  supply: 5 V and 1 A, the protections at the limits, the output off.
  Nothing is kept after Disconnect.

## Limits

| Limit | Value | In the code |
|---|---|---|
| Voltage | 30 V for the setpoint, OVP and presets | `LIMITS` in `src/devices/sim_psu/model.rs` |
| Current | 5 A for the setpoint, OCP and presets | `LIMITS` in `src/devices/sim_psu/model.rs` |
| Power | 150 W for OPP | `LIMITS` in `src/devices/sim_psu/model.rs` |
| Presets | 6 slots, M1 to M6 | `PRESET_COUNT` in `src/devices/sim_psu/model.rs` |
| Load | 10 ohm | `LOAD_OHMS` in `src/devices/sim_psu/model.rs` |

A larger value is clamped to the limit, and the notice shows the value
kept; a negative or non-finite value is refused. The supply has no energy
or charge totals, no buzzer and no protection rows; its Device section has
one row, Load.

## Start it

It is not in the starter list: only `BCP_DEVICES` or `active_devices` in
the settings make it active (see
[Active devices](../manual/README.md#active-devices)).

```bash
BCP_DEMO=1 BCP_DEVICES=sim-psu cargo run   # demo mode: sample data, nothing connects
```

Without `BCP_DEMO` the start is a normal one: it loads your
`settings.toml`, saves it when a setting changes and starts the workers of
the active devices. With only the Sim PSU active, its Connect works
without hardware:

```bash
BCP_DEVICES=sim-psu cargo run              # normal start: your settings, only its tab
```

Next to the starter devices:
`BCP_DEVICES=rigol-dho924s,hanmatek-hm310t,fnirsi-ips3608,fnirsi-fnb58,sim-psu`.
In demo mode it shows 12 V at 1.2 A in constant voltage, with OVP 13 V,
OCP 2 A and OPP 20 W; the demo state `supply-trip` shows the trip of its
OCP, and `BCP_DEMO=mixed` shows it disconnected.

## Files

| File | What it holds |
|---|---|
| `src/devices/sim_psu/mod.rs` | `ENTRY`: id, name, maker, kind, transport, status; the end-to-end test through the worker |
| `src/devices/sim_psu/model.rs` | `SimSupply`: setpoints, protection, output, presets and the load |
| `src/devices/sim_psu/driver.rs` | `INFO`, `connect`, `SupplyDriver` on `SimSupply`, and `supply_data`, the one conversion into `SupplyData` |
| `src/devices/sim_psu/demo.rs` | the demo: its data, its wide state, its trip and the curve of its trend |
| `src/devices/mod.rs` | `pub mod sim_psu;` and `sim_psu::ENTRY,` in the device list |
