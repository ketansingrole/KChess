# 0612. Restore defaults puts a category's settings back as a new profile has them, with Undo rather than a question, and keeps the chosen engine

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Settings are grouped in categories (`Section`), and a person who has changed many of one may want
them all back as they were. A question before each restore slows the common case, while the Undo
notice (ADR 0264) already takes a change back. The engine is a file the person chose on their
computer, not a preference: a new profile's engine path would lose that choice with no way to
choose the same file but by finding it again.

## Decision
- A category's Restore defaults (`restore`, in Settings' header) puts each of its stored settings
  back as a new profile has them (`kchess_contracts::defaults::default_settings`), shown only while
  one differs. A row's reset button (`Reset::button`) does the same for its one setting.
- Neither asks first: the change goes through the Undo notice, which names a changed setting by
  what its row or Quick Pick calls it (`name`).
- The engine path (`KEPT`) is left by both.
- Every stored setting has one name, from its toggle (`TOGGLES`, its key found by flipping it on a
  new profile's settings, `flipped_key`) or from `OTHERS`, and one category;
  `every_setting_is_named_and_restored_with_one_category` holds this.

## Consequences
A new stored setting must be named in a toggle or `OTHERS` with its category, or the test fails. A
setting that, like the engine, records a choice of something outside KChess belongs in `KEPT`.

## Where
- `crates/kchess-page-settings/src/defaults.rs`: `OTHERS`, `KEPT`, `name`, `restore`, `Reset::button`, `section_keys`
- `apps/gpui/src/setting_notice.rs`
