# 0917. A subscription is a revised snapshot followed by newer revisions

Status: Accepted. 2026-12-13.

## Context
The app learned the network state by asking `network` and then listening for
`network:changed`. If the state changed after the core read its answer but before the answer
arrived, the event was applied first and the older answer then overwrote it, so the app could
show offline while online, until the next change. Every read-then-listen pair has the same gap.

## Decision
- A subscribed value is sent as `Revised<T>`: the value and a revision that the core raises,
  under the same lock as the value, each time it changes. The subscribe call answers the
  current `Revised<T>`; each later change is an event carrying its `Revised<T>`.
- The first subscription is the network state: `watchNetwork` answers it and
  `network:revised` carries each change. `network` and `network:changed` are kept unchanged for
  older clients.
- `kchess_contracts::subscription::Follow` is the client's rule, shared by every frontend:
  events that arrive while the snapshot is on its way are held, and when it arrives the newest
  of the snapshot and the held events wins. After that, only a revision above the last one
  applied is taken. More than `MOST_HELD` held events ask for one fresh snapshot instead.
- A reconnect resets the follow and subscribes again: a restarted core counts from its own
  first revision, and nothing from the old connection is applied in between.
- The desktop follows the network state this way. Until 2026-12-25, setting
  `KCHESS_NETWORK_LEGACY` when KChess started selected the old read instead. It was removed after
  three releases with this path as the default: 2026.12.0, 2026.12.1 (both 2026-12-16) and
  2026.12.2 (2026-12-19).

## Consequences
A change during registration is applied exactly once and an older answer never overwrites a
newer event. Answers stay under the service's existing maximum frame size, whose error the
client already reports. Setting `KCHESS_NETWORK_LEGACY` does nothing; going back means an earlier
release. Queue bounds between the service and the client are a separate change.

## Where
- `crates/kchess-contracts/src/subscription.rs`
- `crates/kchess-contracts/src/types/mod.rs`: `Revised`
- `crates/kchess-core-base/src/connectivity.rs`: `revised`
- `crates/kchess-core/src/facade/system.rs`: `watch_network`
- `crates/kchess-ui-app/src/follow.rs`: `Follows`, `start`
- `crates/kchess-ui-app/src/network.rs`
