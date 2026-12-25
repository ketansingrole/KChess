# 0715. Battery power is read from each OS's own source, and a computer that cannot tell reads as plugged in

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Background engine work yields on battery power (`engine::scheduler`, `engine::review`; ADR 0484,
ADR 0455). Each OS reports the power source its own way:

- macOS: IOKit names the source the computer draws from, as "AC Power", "Battery Power" or
  "UPS Power".
- Windows: `GetSystemPowerStatus` gives `ACLineStatus`, 0 off the mains, 1 on it and 255 when
  Windows cannot tell.
- Linux: `/sys/class/power_supply` holds one folder per supply; a supply that is not a battery is
  a charger, with an `online` file, and a battery has a `status` such as `Discharging`.

Some computers cannot tell: a desktop with no battery, or a sandbox that hides the power supplies.
Reading the OS is cheap but blocking.

## Decision
`power::on_battery` asks the OS directly:

- macOS: on battery only when the providing source is named exactly "Battery Power"; a missing
  snapshot, a missing name or a name that does not fit is plugged in.
- Windows: on battery only when the status was read and `ACLineStatus` is 0; 255 (unknown) is
  plugged in.
- Linux (`supplies_on_battery`): on battery when no charger is online and at least one battery is
  discharging; a folder that cannot be read is plugged in. A supply whose `scope` is `Device`
  powers a wireless mouse, keyboard or headset rather than the computer, and is left out.
- Any other OS reads as plugged in.

So any doubt reads as plugged in, and background work runs at full speed. The call reads the OS,
so it is made off the async workers (`Battery::refresh` runs it on a blocking thread).

## Consequences
A computer that hides its power state never has its background work slowed. A change must keep
the unknown cases on the plugged-in side, and keep the call off the async workers.

## Where
- `crates/kchess-core-base/src/power.rs`: `on_battery`, `supplies_on_battery`
- `crates/kchess-core-engine/src/engine/bridge.rs`: `Battery`
