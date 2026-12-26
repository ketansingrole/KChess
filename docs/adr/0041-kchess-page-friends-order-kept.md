# 0041. Following keeps its list's order while you use it

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The list puts who can be watched or challenged now first. Resorted on every presence poll, a friend starting a game swapped rows with the one under the pointer, Challenge and all.

## Decision
Opening the page clears `order`, and the first presence poll answered in full since then sets it; later presence shows in place. Until that answer, or without one (offline), the list goes by the presence last known. A player followed since goes after, by presence.

## Consequences
Presence polls must not resort the list once `order` is set. Presence is not polled while the page is hidden (ADR 0042), so `order` must not be set from what was known before the page was left: it would keep a stale order for as long as the page is shown.

## Where
- `crates/kchess-page-friends/src/lib.rs`: `FriendsPage::order`
- `crates/kchess-page-friends/src/tests.rs`: `the_list_keeps_its_order_as_players_come_online`
- `crates/kchess-page-friends/src/tests.rs`: `returning_orders_the_list_by_who_is_online_now`
- `crates/kchess-page-friends/src/tests.rs`: `the_order_waits_for_every_part_of_a_long_list`
