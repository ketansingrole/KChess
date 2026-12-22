# 0070. Picture reading is held to 99% of each set's squares and 95% of positions, measured on the app's own pictures

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
The corpus (`picture/tests/corpus.rs`) draws random legal positions with the image export on every board theme and bundled piece set, at 240, 400 and 640 pixels, with each change (as drawn, coordinates, margin, scaled, JPEG). Measured 2026-11-26:

- `every_set_on_every_board_is_read`, every set on every board once, sizes and changes taken in turn (143 pictures): every board found, 99.93% of squares and 98.6% of positions read right; the least, pixel, 99.52% of squares.
- `sweep`, the whole sweep (2145 pictures), half a minute, run with `cargo test -p kchess-ui-reader picture::tests::sweep -- --ignored --nocapture` (the recogniser is optimized in test builds too: `[profile.dev.package.kchess-recognise]` in `Cargo.toml`). Every board found; squares and positions read right:

| set       | squares | positions |   | change      | squares | positions |
| --------- | ------- | --------- | - | ----------- | ------- | --------- |
| cburnett  | 100.00% | 100.0%    |   | as drawn    | 100.00% | 99.8%     |
| merida    | 99.99%  | 99.5%     |   | coordinates | 99.96%  | 98.4%     |
| chessnut  | 100.00% | 100.0%    |   | margin      | 99.99%  | 99.5%     |
| pirouetti | 99.85%  | 93.3%     |   | scaled      | 99.75%  | 95.3%     |
| letter    | 99.93%  | 95.9%     |   | JPEG        | 99.96%  | 97.7%     |
| mpchess   | 99.98%  | 98.5%     |   |             |         |           |
| fantasy   | 99.99%  | 99.5%     |   | 240 px      | 99.82%  | 95.8%     |
| spatial   | 99.97%  | 98.5%     |   | 400 px      | 99.97%  | 98.9%     |
| celtic    | 99.99%  | 99.5%     |   | 640 px      | 100.00% | 99.7%     |
| rhosgfx   | 99.98%  | 99.0%     |   |             |         |           |
| pixel     | 99.57%  | 95.9%     |   | all         | 99.93%  | 98.1%     |

83 of the 95 squares read wrongly were marked doubtful. The misses gather at the smallest squares: pixel art and Pirouetti's outline-less white pieces on light squares, scaled to 25-pixel squares.

Pictures that cannot be in the repository are tried with `read_files`, which reads the files `KCHESS_RECOGNISE_FILES` names (separated by `:`).

## Decision
`assert_reads_well` requires every board found, at least 99% of each set's squares and 95% of all positions read right. The quick test runs in every build; the sweep is ignored and run by hand.

## Consequences
A change to the recogniser, the piece sets or the board themes is measured with the sweep, and the numbers here updated with it. Lowering the thresholds hides a regression.

## Where
- `crates/kchess-ui-reader/src/picture.rs`: `tests::every_set_on_every_board_is_read`
- `crates/kchess-ui-reader/src/picture.rs`: `tests::sweep`
- `crates/kchess-ui-reader/src/picture.rs`: `tests::read_files`
