# 0067. The picture corpus scales and encodes JPEG through the image crate's own compiled code

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Dependencies are optimized in test builds (`[profile.dev.package."*"]` in `Cargo.toml`), but generic code instantiated in `kchess-ui-reader`'s tests compiles unoptimized. Calling `imageops::resize` directly compiled it in this crate's test build and took 7% of the corpus's time. A JPEG written to memory here was likewise compiled unoptimized.

## Decision
`corpus::draw` scales through `DynamicImage::resize_exact`, which the image crate compiles optimized, and saves a JPEG as a file (`save_with_format`, the image crate's own encoder, at quality 75) and reads it back.

## Consequences
Rewriting these to the generic `imageops` functions or an in-memory encoder slows the corpus tests.

## Where
- `crates/kchess-ui-reader/src/picture/tests/corpus.rs`: `draw`
