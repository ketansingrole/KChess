# 0957. Maia plays like people of a rating, and says how many of them find a move

Status: Accepted, 2026-12-23. Changes who chooses the moves after the opening in 0458.

## Context
The computer that plays "like people of a rating" copied their opening moves, then drew among five
engine lines (0458). Measured on about 395 Lichess positions a band, it chose the move the person
played 32% of the time at 1000 and 42% at 2200, and in 19 to 30% of positions the person's move was
not among the five lines at all, so it could never play it. Maia-3 (University of Toronto CSSLab)
is a network trained on people's games that takes the rating as an input. On the same positions its
smallest version matched 48% at 1000, 49% at 1400, 54% at 1800 and 53% at 2200.

## Decision
- **Downloaded on request, never bundled.** The model is AGPL-3.0, which GPL-3.0 section 13 allows
  KChess to be combined with, and is 21 MB. Settings › Storage downloads it from a pinned revision
  on Hugging Face; its size and SHA-256 are pinned in `kchess-upstream` and checked before it is
  kept. The download shares `pinned_file` with the endgame tables.
- **Run in the core, in Rust.** `tract-onnx` runs it on the processor: no C++ runtime to ship for
  three systems. It loads in about a second, once, and answers in about 12 ms.
- **The rules stay in the domain.** `games/human_model.rs` turns a position into the network's input,
  keeps only legal moves, and draws a move by its share, leaving out moves under 1%.
- **The opening explorer still comes first**, then Maia for standard chess, then 0458's engine
  lines: for variants and Chess960, before the model is downloaded, and if it cannot be read.
- **A review says what people do.** At a mistake in a game that names the mover's rating, the review
  says which share of players at that rating find the best move and play the one played. It asks
  under the same rule as other engine help, so nothing shows during a live game.

## Consequences
The order of the promotion outputs after the queen (rook, bishop, knight) is read from the
conversion, not documented by its authors; an underpromotion could be mislabelled, and is rare.
Ratings are held within 600 and 2600, where the model was trained. A new model means a new pin and
a new measurement.

## Where
- `crates/kchess-domain/src/games/human_model.rs`
- `crates/kchess-core-engine/src/human_model/`, `crates/kchess-core-engine/src/engine/search.rs`: `modelled_move`
- `crates/kchess-core-store/src/pinned_file.rs`, `crates/kchess-upstream/src/human_model.rs`
- `crates/kchess-page-settings/src/human_model.rs`, `crates/kchess-page-analysis/src/human.rs`
