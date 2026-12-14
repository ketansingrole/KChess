# 0935. Client queues reserve recovery and cancellation

Status: Accepted. 2026-12-14. Amends ADRs 0258 and 0918.

## Context

When a full event queue lost its last update, the reader could wait forever for another
event to trigger a refresh. Dropping a call freed its pending slot even while its request
and cancellation were both waiting for the socket. A stalled socket could accumulate
unlimited frames. On the service side an answer could leave the running set and wait
indefinitely for the outgoing queue.

## Decision

- Each event queue has one producer and one extra slot. The first missed essential update
  fills that slot with a resync request immediately. Superseded progress needs no refresh.
  Closure follows queued data and any resync request.
- The client admits a call under the pending map lock and reserves its cancellation permit
  before sending. A reply releases that permit. Cancellation consumes it in FIFO order.
  The queue has two slots per allowed call plus two for focus and suspend. If even control
  traffic cannot fit, stop the writer and resolve unanswered calls as uncertain.
- Keep at most 4,096 active calls per connection. Charge estimated argument bytes to a
  64 MiB allowance per direction per connection and a 512 MiB pool per process. The
  client holds the charge until the write finishes, even for cancelled calls. The service
  holds it through execution. These initial limits allow four and 32 maximum wire payloads
  respectively before accounting for decoded values. Revisit them with workload measurements.
- Admission failure returns the existing busy error before dispatch. A service result that
  cannot fit cuts off that client so the client can reconcile an uncertain mutation.

## Consequences

The limits bound queued requests and active work. The byte estimate counts live JSON
values, keys and string capacities. It excludes allocator overhead, service working sets,
reply buffers and event payloads. Test saturation and recovery independently of process RSS.
