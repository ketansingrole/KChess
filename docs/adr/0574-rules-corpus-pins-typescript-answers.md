# 0574. Every rules method answers as the TypeScript suites recorded, pinned by a digest corpus

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Before the TypeScript test suites were removed (`tests/core` and the renderer's unit tests), the
calls they made through the Node module were recorded: 32k calls, up to 200 per method, chosen by
the hash of their arguments. These pin the behaviour those suites checked, including the Rust-only
rules their golden digests covered. Since then:

- some methods' rules were deleted, because nothing but the corpus called them;
- some methods' code left the domain for the one service that uses it;
- a game session refuses a setup that is not a legal position, where it used to play on from the
  standard start;
- the core's checks read arguments as JSON carries them, as every frontend now sends them. The 75
  cases recorded with an `undefined` property, NaN, an infinity or binary data, or a `null` handed
  straight to a validator (which a call reads as an argument not given), answer as that JSON does.

Recorded trees nest some 2,000 levels, and parsing, walking and dropping them as JSON values
recurses.

## Decision
`crates/kchess-testkit/fixtures/rules-corpus.jsonl.gz` holds each call with the first 16 hex
digits of the SHA-256 of its answer (keys sorted, fractions to 9 significant digits), or `e:` and
the error. The test calls each through the corpus's own dispatcher (`crates/kchess-domain/tests/corpus/`),
which reads each method's JSON arguments and calls the typed rules, and compares the digest.

- When a method's rules are deleted, its recorded cases are deleted with them. Until 2026-12-25
  they were kept and skipped, though no test read them.
- Methods that moved to a service are listed in `MOVED` with the test that checks them; that
  crate checks their recorded digests through the same reader (`kchess_testkit::rules_corpus`),
  and this test skips them.
- A case that now answers `Refusal::IllegalSetup` where it recorded something else is superseded:
  counted, held to `SUPERSEDED_BY_ILLEGAL_SETUP`, and skipped.
- The test runs on a thread with a 64 MiB stack (`STACK_FOR_DEEPLY_NESTED_JSON`) so the deepest
  recorded tree parses and drops.
- The dispatcher reads a number argument as `Number(…)` would (`js::to_number`: absent is NaN,
  `"NaN"` and `"Infinity"` read as numbers) and answers a non-finite number as its JavaScript text,
  since JSON holds no NaN or infinity; `openingAt`'s `ply` defaults to the number of moves.
- The dispatcher asks its groups in the order the recorded dispatch asked them; each answers its
  own methods and `None` for the others, so the first group that answers a method wins.
- Arguments nesting deeper than 4096 arrays and objects (`MAX_JSON_DEPTH`, as recorded) are refused
  with "arguments nest too deeply" before they are parsed; brackets inside strings do not count.
  Within that depth the parser's recursion limit is off.
- As the recorded calls named them, an empty variant key is standard chess, and a side other than
  `white` is Black.
- The recorded trainer corpus keeps only an error's text, not its kind, so when it replays a
  recorded failure `reply` maps the one message "Download the puzzle database" to
  `ErrorKind::NoPuzzleDatabase`. The domain itself decides by the kind, not the words
  (`a_missing_database_is_told_by_its_kind_not_its_words`).

## Consequences
Regenerate the corpus only for an intended change:
`KCHESS_WRITE_CORPUS=1 cargo test -p kchess-domain --test rules_corpus` rewrites each digest. The
total of checked and superseded cases is asserted, so a method dropped from the dispatcher fails
the test rather than going unchecked. A method that moved keeps its recorded cases in
the corpus for the crate that still checks them.

## Where
- `crates/kchess-domain/tests/rules_corpus.rs`: `MOVED`, `SUPERSEDED_BY_ILLEGAL_SETUP`,
  `STACK_FOR_DEEPLY_NESTED_JSON`, `check_the_corpus`
- `crates/kchess-domain/tests/corpus/mod.rs`: `call`, `MAX_JSON_DEPTH`, `nesting_depth`, `dispatch`,
  `variant`, `side`, `arg`
- `crates/kchess-domain/tests/corpus/trainer.rs`: `reply`
- `crates/kchess-domain/src/trainer/puzzle_session.rs`: test
  `a_missing_database_is_told_by_its_kind_not_its_words`
- `crates/kchess-testkit/src/rules_corpus.rs`: `digest`, `canonical`
- `crates/kchess-readers/tests/rules_corpus.rs`
- `crates/kchess-testkit/fixtures/rules-corpus.jsonl.gz`
- `crates/kchess-domain/tests/corpus/training.rs`: `number_arg`, `num_out`, `opening_at`
