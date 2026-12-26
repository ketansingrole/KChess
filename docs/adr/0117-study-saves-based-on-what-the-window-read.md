# 0117. A chapter save is refused once the chapter holds moves the window did not read

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Several KChess windows share one core and one study library (`docs/shared-core.md`). Two windows
editing the same chapter would overwrite each other's moves.

## Decision
A chapter save carries `based_on`, the chapter's PGN as the window last read or wrote it.
`check_based_on` refuses the save with `STALE_STUDY` (a `Conflict`) once the stored chapter holds
other moves, and refuses it the same way when the study or chapter was removed since, rather than
creating it again: the window keeps its moves as a copy. Renames and other chapters do not
conflict. It answers the study's stored name, which a content save keeps, since another window may
have renamed it. A restored study is never stale, and a restored chapter is checked against the
study's first chapter: what they bring back names their own ids.

In the app, each window's bases (`Bases`) are the moves each chapter held when the window last
opened or saved it, keyed by study and chapter. Only the writer keeps them, in its queue's order:
the board taking a chapter (`StudyLibrary::track`, sent as `Write::Track`) is queued like the
saves, so a save queued before it keeps the base it was made on and is refused as stale rather than
overwriting another window's moves. A library refresh leaves the bases alone; a successful save
makes its written moves the new base, and a removal forgets them.

When a library study the board shows is replaced (a cloud copy downloaded, `study_changed`), the
board reopens it only when it holds no unsaved edits to it. Edits made while the copy downloaded
are not replaced by it: the board saves them (`flush_study`), and that save, based on the chapter
the board read and refused against the new copy, keeps them as an unsaved copy.

On the analysis board, a chapter write refused as stale (`is_stale`) while the board still shows
that study and chapter unlinks the board from them: `AnalysisPage::persist_study` clears `study`,
`chapter` and `study_pgn` and shows `STALE_COPY`, so the board keeps its moves as an unsaved copy
rather than overwriting the other window's moves or having every later save refused.
`AnalysisPage::close_study` writes the board again when an edit landed while it saved, but stops,
keeping the board, once the board is no longer linked to its study: that copy is not written.
Opening anything else on the board (`replace_read`) waits the same way (`settle_study`) while
the board holds study edits not yet saved, or a save not yet answered, rather than replacing the
board under a save that may be refused: a refused save leaves an unsaved copy, and the board asks
before replacing it, as it does for any unsaved board.

before a downloaded cloud copy is kept, the Studies page
saves the board's own edits first (`kchess_ui_board::analysis::save_study`) and waits for that
save, so they reach the library before the cloud copy is merged in. "Make all available offline"
does the same before it keeps each study, and tells the board of each one whose chapters changed.

When the analysis board reopens its saved session (`AnalysisPage::reopen`) and the session's moves
differ from the chapter its study now holds, or the study is gone, the board is unlinked from the
study and shows `CONFLICT`: the recovered session stays an unsaved copy and never overwrites the
library.

## Consequences
A save is not retried after the refusal; reopening the study adopts the newer moves. A new
command that changes a chapter's moves must name its study and chapter so this check can find
them.

## Where
- `crates/kchess-core-store/src/store/studies.rs`: `check_based_on`, `STALE_STUDY`
- `crates/kchess-core-store/src/store/library.rs`: test `a_restore_is_checked_against_what_the_window_showed`
- `crates/kchess-ui-app/src/studies.rs`: `Bases`, `Write::Track`, `StudyLibrary::track`,
  `is_stale`, test `a_reopened_chapter_takes_its_base_after_the_saves_queued_before`
- `docs/shared-core.md`
- `crates/kchess-page-analysis/src/load.rs`: `study_changed`
- `crates/kchess-page-studies/src/lichess.rs`: `StudiesPage::fetch`, `StudiesPage::download_all`
- `crates/kchess-page-analysis/src/study.rs`: `AnalysisPage::persist_study`, `AnalysisPage::close_study`
- `crates/kchess-page-analysis/src/lib.rs`: `STALE_COPY`
- `crates/kchess-page-analysis/src/session.rs`: `AnalysisPage::reopen`
