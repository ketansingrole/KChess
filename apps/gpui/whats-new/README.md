# The next release's notes

Each item of the next release's notes (`../WHATS_NEW.md`) is a file of its own here, so pull
requests that add one never edit the same lines. A pull request a player would notice adds one:

- Name it `<name>.added.md` (something you can do now), `<name>.changed.md` (something that
  works differently or better) or `<name>.fixed.md` (something that went wrong and no longer
  does). Any short name of what it is about will do: `missed-puzzles-return.added.md`.
- Write the item in it: one plain sentence, two at most, 280 characters at most, for players:
  what the app or a screen now does, in everyday words (`cargo nextest run -p xtask wording`
  checks the rest). No `- `, heading or title.
- An item for some platforms only names each before the group: `fonts.linux.fixed.md`,
  `fonts.linux.windows.fixed.md`, `menu-bar.macos.added.md`. Only `macos`, `windows` and
  `linux` go there. Only those platforms' apps show it, and the Mac App Store gets only shared
  and macOS items. Most items are for every platform and name none.
- A later change that grows the same feature edits its file.

`cargo xtask release-version` lists them under `## Unreleased`, by group and name, ends a
platform item with its tag (`*(Linux)*`, `*(Windows, Linux)*`), dates the section and deletes
the files. The summary is written there by whoever releases, once the items are in. The Mac App
Store's What's New must describe the Mac app: when the summary is about Linux or Windows, add a
paragraph that starts with `Mac App Store:` for the store, which shows it instead of the summary
(the app never shows it). `release-version` refuses a summary that names only Linux or Windows
without one.
