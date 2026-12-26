# 0001. Rust code carries no comments; decisions live in ADRs

Status: Accepted, 2026-12-09.

## Context

On 2026-12-09 the workspace held 36,706 comment lines in its Rust sources (`apps/`, `crates/`,
`tooling/`), about 8% of its 443,191 lines. Read one by one, they fell into four kinds:

- **Tautologies** that repeat what the name, signature or body already says.
- **Stale notes** about code, numbers or plans that are no longer true. Nothing checks a comment,
  so it drifts from the code it sits on.
- **Excuses**: a note that admits a workaround, a "for now" or a known-wrong case. It lets the
  shortcut through review, and the next change copies the shortcut along with the note.
- **Decision records**: why the code is this way and not the obvious other way. These are worth
  keeping, but a decision scattered through the code cannot be found, reviewed or superseded.

## Decision

- Rust code carries no comments. The exceptions are the comments a tool reads:
  - the `// SAFETY:` comments that clippy's `undocumented_unsafe_blocks` requires;
  - the `/// # Safety` section of an unsafe function's docs;
  - the `// gpui-lints: allow(<lint>) <reason>` markers that `tooling/xtask/src/gpui_lints.rs`
    reads.
- What a comment would say goes into a name, a type or a test.
- A shortcut becomes an issue labelled `comment-excuse`.
- A decision becomes an ADR in this folder, naming the files it governs.
- `tooling/xtask/src/boundaries/no_comments.rs` enforces this: it fails when a file holds any other
  comment. Until the last comment went (by 2026-12-14) it held each file to its count in a
  baseline file, which is gone.
- The `/delete-comment` skill (`.claude/skills/delete-comment/SKILL.md`) says how to remove one.

## Consequences

- The documents test reads this folder, so an ADR that names a file which has moved fails CI.
  That keeps the records from going stale the way the comments did.
- `rustdoc` output loses its prose.

## Where

- `tooling/xtask/src/comments.rs`
- `tooling/xtask/src/boundaries/no_comments.rs`
