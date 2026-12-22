# 0947. A mention of a decision number that several records share links the record it means

Status: Accepted, 2026-12-22.

## Context
Eleven numbers belong to two or three records each, because branches written at the same time took
the same next number. [0401](0401-owner-pull-requests-kept-in-the-merge-queue.md) leaves them:
renumbering a record would break mentions in open pull requests. But a reader who met one of these
numbers alone could not tell which record was meant.

## Decision
In the documents, a number that several records share is written as a link to the record, or as its
file name. A test in `tooling/xtask/src/boundaries/documents.rs` works out which numbers are shared
and names each bare mention. ADR 0401 itself is excepted, since it speaks of the numbers.

## Consequences
Numbers may still collide and the merge queue still takes both records. When a new collision makes
an existing mention ambiguous, the test names it and the fix is a link.
