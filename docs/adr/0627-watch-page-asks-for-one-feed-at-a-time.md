# 0627. The Watch page asks for a feed only once the one before has answered, and stops only the sessions it knows of

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
The core follows one feed at a time: a TV channel, a game or a broadcast round
([0171](0171-lichess-spectator-one-session.md)). Two requests sent together could reach it in
either order. Under load the older one then started last, replacing the feed the page waited
for, and was stopped as stale, leaving none. A bare stop handled after a newer watch began would
end that newer one instead ([0110](0110-core-api-online-and-spectate.md)). The page can move on
(a new target, a stop) while the core is still starting a feed it asked for.

## Decision
- `WatchPage::start_feed` waits, through `WatchPage::next_feed`, for the feed asked for before to
  have been answered (`FeedStarted`, held in `feed_started`) before asking for the next; the
  sender it returns is dropped once the core has answered.
- A feed the core answers after the page moved on (its epoch no longer current) is stopped at
  once with `stop_watching`, and its failure, if it failed, is dropped.
- `WatchPage::stop` stops only the sessions the page holds (`session`, `round_session`), each by
  its number; one still starting is stopped when its answer comes.

- A click on a live broadcast's card (`WatchPage::open_listed`) starts the listed round's feed
  beside the read of its tournament, since the card already names the round. The feed starts first,
  so both share its epoch, and anything that ends one ends the other. When the tournament answers,
  the feed is kept if it follows the round the tournament opens at and has not ended
  (`WatchPage::follows_round`), and otherwise replaced through `WatchPage::open_round`; when the
  tournament fails, the feed is stopped. Until it answers, a failure of the feed is not shown: the
  directory is still on screen, and the round is asked for again when the tournament opens.
- A broadcast between rounds or finished waits for its tournament, because the round listed for it
  is often not the one Lichess opens it at. Links, going back and forward, and reconnecting wait
  too.

## Consequences
A live broadcast's boards arrive about one round trip sooner. A card whose listed round is out of
date costs one stream opened and closed. At most one feed is open at any time, as before.

Switching feeds quickly costs one round trip per switch, in order. Any new way to start a feed
must go through `start_feed`, and any way to stop one must name its session.

## Where
- `crates/kchess-page-watch/src/feed.rs`: `WatchPage::start_feed`, `WatchPage::next_feed`,
  `WatchPage::stop`, `FeedStarted`, `stop_watching`
- `crates/kchess-page-watch/src/broadcasts/navigate.rs`: `WatchPage::open_listed`,
  `WatchPage::read_tour`, `WatchPage::follows_round`
