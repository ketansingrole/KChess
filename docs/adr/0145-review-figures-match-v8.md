# 0145. Review figures are computed bit for bit as V8 computes them

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A review's winning chances, judgments and accuracy must be bit for bit what V8, the JavaScript
engine, computes from the same scores. Rust's own `f64::exp` and rounding do not
match V8 to the bit:

- V8's `Math.exp` is fdlibm's `__ieee754_exp`, as in V8's `base/ieee754.cc`.
- V8's C++ is built by clang, which contracts `a * b + c` into one fused multiply-add on arm64
  builds; x86-64 builds have no FMA in the baseline instruction set and round twice.
- JavaScript's `Math.round`, `Math.max` and `Math.min` treat halves and ±0 their own way.
- A sum's order changes its rounding, so a standard deviation must add its squares in the order
  that collecting them into a list and taking their mean would.

The expected values in the `exp` test were measured from V8's `Math.exp` on arm64, around every
branch of the routine and one bit either side of each threshold.

The winning-chances curve is Lichess's, 2 / (1 + e^(-0.00368208 * cp)) - 1 with the centipawns
clamped to ±1000, giving White's chances in −1…1 from a score taken from White's side;
`trainer::analysis_tree::winning_chances` draws the analysis board's evaluation bar by it.

## Decision
`js_exp` is a line-for-line port of fdlibm's `__ieee754_exp`, its constants keeping fdlibm's digits
so they can be checked against the source, and its multiply-adds going through `madd`, which fuses
on `aarch64` and rounds twice elsewhere. Rounding, `max` and `min` go through `crate::js`. The
standard deviation folds its squares in list order without allocating, since it runs once per
accuracy window.

## Consequences
A change to this arithmetic must keep the `exp_matches_v8_bit_for_bit` table passing on every
platform; reordering a sum, replacing `js_exp` with `f64::exp` or `madd` with `mul_add` changes
stored figures. The winning-chances curve is written once, in `review::winning_chances`, which
every other caller goes through.

## Where
- `crates/kchess-domain/src/review.rs`: `js_exp`, `madd`, `winning_chances`, `standard_deviation`,
  `rounded`
- `crates/kchess-domain/src/js.rs`: `round`, `max`, `min`
- `crates/kchess-domain/src/trainer/analysis_tree.rs`: `winning_chances`
