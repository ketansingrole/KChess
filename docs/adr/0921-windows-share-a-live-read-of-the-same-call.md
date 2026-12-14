# 0921. Windows share a live read of the same call

Status: Accepted. 2026-12-13.

## Context
Every `Live` read was its own: two windows showing the notification centre, the game
database status or the tournaments a player joined each asked the core, each reloaded on
every profile change and each kept its own copy. Nothing bounded how many there were, and a
value one window adopted after a write was not seen by the other until its own reload.

## Decision
- `Live::new` looks for a mounted read of the same call (the same type and equal arguments) in
  the app and returns it instead of making another. Within one app every window uses the same
  profile and connection, so an equal call is an equal read.
- A read is held by its entities: when the last window drops it, the read and its subscription
  to profile changes go with it, and the registry forgets it on its next look.
- Adopting a written value, editing and refreshing act on the shared read, so every window
  sharing it shows the same value. A write is adopted only if no edit came after it, as before.
- On `Reconnected` a shared read reloads once, however many windows show it.
- `Live::with_source` stays unshared for tests that supply their own source.

## Consequences
- Mounting and dropping a read any number of times leaves the registry as it was.
- One window's optimistic edit shows in every window sharing the read until the core answers.
