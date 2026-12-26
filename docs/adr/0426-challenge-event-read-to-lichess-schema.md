# 0426. A challenge event is read to Lichess's challenge schema, and a malformed one is no challenge

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
An account's event stream, a challenge listing and a challenge's show all send a challenge in
Lichess's challenge schema. Lichess counts a text's length in UTF-16 code units. In the schema,
an optional key may be absent but not null, while `challenger` and `destUser` are required and
null when there is none. A time control's numbers depend on its `type` (`clock`, `correspondence`,
`unlimited`). The variant key is Lichess's, and standard chess from another start is
`fromPosition`; an `initialFen` of `startpos` names no position. Every other stream event is read
in `kchess-readers`; this reader is a pure rule in the domain, where the core's challenge inbox
and the frontends' contracts reach it.

## Decision
- `read_challenge_event` reads only the three challenge kinds (`challenge`, `challengeCanceled`,
  `challengeDeclined`) and answers None for any other event and for any challenge that does not
  match the schema: it is not a challenge at all, never an error.
- Unknown keys pass. An optional key is read with `present` and `if_present`: absent is None, and
  a present one, null included, must pass its check. A user's `title` is the one exception: null
  reads as no title. `challenger` and `destUser` are required and may be null (`nullable_user`).
- Lengths count UTF-16 units (`js::within`): `status` 20, a user's id and name 40, a
  title 8, the variant key 30 and name 40, `speed` 20, `initialFen` 100. `id` and `rematchOf` are
  game ids, 8 to 12 ASCII letters and digits (`is_game_id`).
- A time control is read by its `type`, and each type checks only its own numbers, so a present
  one that is not a number is held as `Loose` until its type reads it; an absent number reads 0,
  and a negative one fails.
- Without `direction`, a challenge is outgoing when its challenger is the account, compared
  without case. The opponent is the other side, or "Anyone" for an open challenge.
- A variant KChess cannot play, or a `compat.board` of false (Lichess keeps bullet and
  ultraBullet off the Board API), makes the challenge unplayable, with the reason in `problem`.
- `received_at` is the reader's `now`, in milliseconds since the Unix epoch.

## Consequences
A tighter or looser check changes which challenges the inbox lists; the tests in
`crates/kchess-domain/src/records/challenge.rs` hold the bounds, the game id and the three kinds.
A new optional key must be read with `present`, unless Lichess sends it null.

## Where
- `crates/kchess-domain/src/records/challenge.rs`: `read_challenge_event`, `StreamEvent`, `StreamChallenge`, `StreamUser`, `StreamTimeControl`, `challenge`, `time_control`, `if_present`, `is_game_id`, `ChallengeInfo`
- `crates/kchess-domain/src/decode.rs`: `present`, `Loose`, `Object`
- `crates/kchess-domain/src/js.rs`: `within`, `utf16_len`
