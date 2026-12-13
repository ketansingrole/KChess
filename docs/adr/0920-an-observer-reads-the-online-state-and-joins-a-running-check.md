# 0920. An observer reads the online state and joins a running check

Status: Accepted. 2026-12-13.

## Context
A window that opened while another was seeking, challenging or playing had one way to learn
the online state: `resumeOnline`. That call is a recovery: it starts a new attempt, which
cancels the attempt already running (the first window's check failed with "Recovery
cancelled.") and asks Lichess again. Two windows that both checked on start sent two checks
and lost one answer.

## Decision
- `watchOnline` answers the last online state the core reported, with its revision, and asks
  Lichess nothing. Each state is also sent as `online:revised`, so a window follows it as it
  follows the network (ADR 0917). `online:state` is still sent for windows that read it.
- `resumeOnline` called while a check is running, and nothing has superseded it, joins that
  check: one request reaches Lichess and every caller gets its answer. A start, an attach or a
  cancel still supersedes the check, and the next `resumeOnline` begins a new one.
- Retrying after a failure stays explicit: a caller asks `resumeOnline` again once the shared
  check has answered.

## Consequences
- A window that only wants to show the state reads it without a recovery.
- A cold core with several windows performs one recovery cycle.
