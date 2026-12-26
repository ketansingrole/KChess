# 0206. Page hooks that may reach other views run on the entity, outside any update

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
GPUI panics when an entity already being updated is borrowed again. A page's action may reach
another view before its own (open another page, update the workspace), and most pages have no
hook for being shown or hidden at all.

## Decision
- `PageView::shown`, `PageView::hidden`, `PageView::act` and `PageView::new_here` take
  `&Entity<Self>` and `&mut App`, not `&mut self`: the page borrows itself only if and when it
  needs to, and a page that keeps the default hook is never borrowed.
- The shell acts on the current page through a `PageHandle` (`Pages::current_handle`), taken out
  of the workspace, so the action runs outside the workspace's update and may open another page.

An action that opens another page from inside the page's own update defers the opening with
`window.defer`, so it runs after this update, since opening another page leaves (and updates)
this one.

The analysis menu's items that open another page (`leave_page`)
read the position, and for Edit this position the orientation, from the page first and follow
the link outside any update of the page: leaving switches pages, which stops this page's engine,
and that must not happen inside an update of this page.

The Books page's Edit position and Analyse buttons (`leave` in `BooksPage::render_position_row`)
take the position and orientation from the page first and follow the link outside any update of the
page: leaving hides the page, which stops its engine, and that must not happen inside an update of
this page.

## Consequences
A new hook that can reach beyond the page takes the entity too. Calling one of these from inside
the page's or the workspace's `update` brings the double borrow back.

## Where
- `crates/kchess-ui-nav/src/page.rs`: `PageView`, `run_role`, `PageHandle`, `Pages::current_handle`
- `apps/gpui/src/shell.rs`: `current_handle`, `copy_on_page`, `new_on_page`
- `crates/kchess-page-puzzles/src/lib.rs`: `PuzzlesPage::analyse`
- `crates/kchess-page-analysis/src/view.rs`: `leave_page`
- `crates/kchess-page-watch/src/broadcasts/navigate.rs`: `WatchPage::analyse_broadcast` (opens the
  analysis board with `window.defer`, once Watch is no longer being updated, since leaving Watch
  tells it it is hidden)
- `crates/kchess-page-books/src/panel.rs`: `BooksPage::render_position_row`
