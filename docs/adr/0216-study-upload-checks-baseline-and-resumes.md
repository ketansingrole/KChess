# 0216. A study upload takes turns per study, writes only over the baseline, and resumes where an earlier one stopped

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A study linked to Lichess is uploaded chapter by chapter: `POST …/{chapter}/moves`, then
`POST …/{chapter}/tags`, then `import-pgn` for each new chapter. None of these is atomic, so an
upload can stop partway, and Lichess may have been edited by someone else since the download
(the baseline). Two windows, or two collaborators' accounts, uploading one study at once both
found the cloud copy they started from, and the later replaced the first's edit while both said
they succeeded. Lichess's tags endpoint only sets the tags it is sent, so a tag removed here stays
on Lichess unless it is sent empty. Lichess answers `import-pgn` with success on a study that is
full (64 chapters) yet adds no chapter, and refuses to delete a study's only chapter.

## Decision
- `sync_lichess_study` holds `upload_turn` for the study, keyed by study id alone (never by
  account), from its read of the cloud copy to the copy it answers.
- `pending_chapters` compares the cloud copy with the baseline and the edit. A chapter equal to
  the baseline is uploaded in full (`Pending::MovesAndTags`); one that already holds the edit is
  skipped (`Pending::Nothing`); one that holds the edit's moves with the baseline's tags gets
  only its tags (`Pending::Tags`): moves already written are never sent again; chapters already
  appended are not appended again. Anything else changed on Lichess, and the upload writes
  nothing and asks for a download.
- A chapter's Lichess id is read from the baseline's `Site` (`chapter_ids`, `baseline_chapter`),
  never from the local chapter, which the person may have edited. `tags_pgn` sends the baseline's
  `Site` and every tag the edit dropped as an empty value.
- `imported_all` treats an `import-pgn` answer that lists fewer chapters than were sent as a
  failure. After writing, the study is read back; fewer chapters than the edit is a failure that
  asks to upload again, which resumes. A failed write is never retried.
- `export_to_lichess_study` never loses a study it made. When the import into a new study fails,
  the study is read back: if it holds every chapter sent the upload is done; otherwise the answer
  carries the study's id and `unfinished`, and the page links the local study to it at once with
  an empty baseline, reading nothing more that could fail first. The page links it the same way when
  the import succeeded but reading the study back for its baseline failed: uploading again would
  otherwise make a second study. An upload with an empty baseline
  (`fill_made_study`) reads the study, keeps the chapters already there that match the edit's
  first ones (`landed`), takes Lichess's lone empty first chapter as none, imports only the rest,
  and asks for a download if the study holds anything else. Lichess documents no call to delete a
  whole study, so a study made is never removed.
- `delete_chapter` is called only when the study keeps another chapter; the caller checks.

The study bar offers deleting a chapter on Lichess (`StudyAction::RemoveCloudChapter`) only while
the study keeps another chapter and its chapters stand as downloaded (no `structure_changed`): the
local chapter's place is what says which chapter it is on Lichess.

## Consequences
An upload never overwrites a cloud edit it did not make, and a partial upload is finished by
uploading again. A change to the upload must keep the per-study turn, the baseline's `Site` as
chapter identity, and the three-way comparison. Two accounts' uploads of one study wait for each
other.

## Where
- `crates/kchess-core-lichess/src/lichess/studies.rs`: `sync_lichess_study`, `upload_turn`, `pending_chapters`, `interrupted`, `uploaded`, `has_tags`, `Pending`, `chapter_ids`, `tags_pgn`, `baseline_chapter`, `imported_all`, `export_to_lichess_study`, `settle_created`, `landed`, `fill_made_study`, `delete_chapter`, test `a_linked_chapter_is_found_in_the_baseline`
- `crates/kchess-core/src/facade/library.rs`: `delete_cloud_chapter`
- `crates/kchess-page-studies/src/lib.rs`: `push_to_lichess`, tests `a_study_lichess_made_but_did_not_fill_is_linked_so_uploading_again_finishes_it`, `a_study_uploaded_but_not_read_back_is_linked_so_uploading_again_makes_no_second_one`
- `crates/kchess-page-analysis/src/study_bar/mod.rs`: `study_actions`
