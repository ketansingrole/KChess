# 0645. Icons are Fluent UI System Icons drawn for each size, and KChess's own drawings are filled 16 px outlines

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
An icon set draws each icon on a pixel grid; scaled to another size its lines fall between
pixels. Microsoft's Fluent UI System Icons (MIT, `THIRD_PARTY_NOTICES.md`) ship a separate
drawing for each size, as filled outlines, in the npm package `@fluentui/svg-icons`. Fluent has
no icons for some of what KChess shows (chess pieces, swords, variants). GPUI, as KChess patches
it, draws an icon with the drawing that fits its size on screen
(`vendor/gpui/KCHESS-PATCH.md`).

## Decision
`cargo xtask icons` writes, into `apps/gpui/assets/icons`, each icon the app names (see
[0620](0620-icon-names-written-as-literals.md)) under the app's own name, which `ICONS` maps to a
Fluent icon or to KChess's own drawing in `tooling/xtask/icons`. A Fluent icon gets one file per
size in `SIZES` (`name@N.svg`) plus `name.svg`, the 16 px drawing; KChess's own drawing is drawn
the same way on the 16 px grid and gets `name.svg` and `name@16.svg`. The Fluent package is
downloaded at a fixed version and checked against npm's integrity hash (`PACKAGE`, `INTEGRITY`).
`icons --check` needs no network: every named icon has its files, every file is named, and no
KChess drawing uses strokes.

## Consequences
A new icon needs a Fluent name in `ICONS` or a filled-outline drawing on the 16 px grid. The
Fluent package is pinned here rather than in `tooling/xtask/src/pinned.rs`, so the weekly pin
check does not see it; moving it means changing `PACKAGE`, `INTEGRITY` and the cache name in
`fluent` together.

## Where
- `tooling/xtask/src/icons.rs`: `PACKAGE`, `INTEGRITY`, `SIZES`, `ICONS`, `fluent`, `write`, `check`
- `tooling/xtask/icons`
- `apps/gpui/assets/icons`
