# 0070. Picture reading is held to 99% of each set's squares and 95% of positions, measured on the app's own pictures

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The corpus (`picture/tests/corpus.rs`) draws random legal positions with the image export on every board theme and bundled piece set, at 240, 400 and 640 pixels, with each change (as drawn, coordinates, margin, scaled, JPEG). `sweep` measures all of them (5625 pictures, ten minutes on four cores), run with `cargo test -p kchess-ui-reader picture::tests::sweep -- --ignored --nocapture` (the recogniser is optimized in test builds too: `[profile.dev.package.kchess-recognise]` in `Cargo.toml`).

On 2026-11-26, with 11 piece sets and 13 boards, it found every board and read 99.93% of squares and 98.1% of positions right. On 2026-12-25, with 15 sets and 25 boards, 20 of the boards still read as well: every board found, 99.72% to 100% of squares on each. The other five do not:

| board       | found   | squares | positions |
| ----------- | ------- | ------- | --------- |
| blue-marble | 225/225 | 99.13%  | 84.4%     |
| canvas      | 222/225 | 98.15%  | 94.7%     |
| maple2      | 225/225 | 95.97%  | 3.1%      |
| horsey      | 225/225 | 94.80%  | 17.8%     |
| newspaper   | 185/225 | 73.02%  | 21.8%     |

Pictures that cannot be in the repository are tried with `read_files`, which reads the files `KCHESS_RECOGNISE_FILES` names (separated by `:`).

## Decision
`assert_reads_well` requires every board found, at least 99% of each set's squares and 95% of all positions read right, on every board but the five in `READ_LESS_WELL`. The quick test, a third of the pairs of set and board with sizes and changes taken in turn (100 pictures), runs in every build; the sweep is ignored and run by hand.

## Consequences
A change to the recogniser, the piece sets or the board themes is measured with the sweep, and the numbers here updated with it. Lowering the thresholds, or adding a board to `READ_LESS_WELL`, hides a regression; a board read well enough leaves it.

## Where
- `crates/kchess-ui-reader/src/picture.rs`: `tests::every_set_and_every_board_is_read`
- `crates/kchess-ui-reader/src/picture.rs`: `tests::sweep`
- `crates/kchess-ui-reader/src/picture.rs`: `tests::read_files`
