# 0931. A saved document is checked by its content, and a repeated save is accepted

Status: Accepted. 2026-12-14.

## Context
A chapter save and an unfinished game's save say what they are based on: the text or session the
window last knew to be stored. The KChess 2.0 plan proposed replacing that with a revision number
kept per chapter.

Testing a save that is committed but whose answer is lost showed the check refusing the window's
own work: sent again, the save was "changed in another window", and so was the next edit, because
the window still named the base from before. A revision number has the same fault, since the window
does not know its save advanced the revision.

## Decision
- The check stays by content. It needs no migration, so a profile stays readable by the release
  before, and it cannot be fooled: a chapter edited and edited back is the chapter the window saw,
  and a chapter's id is random, so one made again never takes a removed one's place. A window
  already holds the whole chapter, so it costs nothing to say.
- A save of what is already stored is accepted and changes nothing, whatever it is based on
  (`crates/kchess-core-store/src/store/studies.rs`, `check_based_on`, and
  `crates/kchess-core-store/src/store/library.rs`, `save_session_over`).
- A window remembers each save whose answer was lost until the next one is answered. When a save
  is refused as a conflict, it is tried over those, newest first, before it is called one
  (`crates/kchess-ui-app/src/studies.rs`, `crates/kchess-ui-app/src/played.rs`).

## Consequences
- A chapter or a game goes on being saved after a lost connection, and a retry before quitting
  succeeds.
- Another window's edit is still a conflict: what it stored is neither the base nor one of this
  window's own saves.
