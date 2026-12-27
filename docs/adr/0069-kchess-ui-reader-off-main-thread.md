# 0069. Reading a picture and drawing or reading a book's page run off the main thread

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Reading a board picture compares it with every bundled piece set (`kchess_recognise`), and a book's page is rendered from a PDF, has its diagrams found (`picture::find_boards`), and is drawn again sharper to read one (`picture::read_board_image`). All of it is slow.

## Decision
The functions in `kchess-ui-reader` are plain blocking functions, and every caller runs them with `background_spawn` (the app's paste and drop in `apps/gpui/src/links.rs`; `book::open`, `book::draw_page`, `book::find_diagrams`, `book::cover` and `book::read_diagram` from `kchess-page-books`).

Finding a page's diagrams takes several times as long as drawing it, so the Books page shows a page
as soon as it is drawn (`DrawnPage::diagrams` is `None` until they are found) and then searches one
page at a time (`BooksPage::find_diagrams`), the page being read first, which leaves the other
background threads free to draw the next page turned to. (2026-12-26)

## Consequences
A new caller of `picture::read_board_picture` or of anything in `book` must run it off the main thread too, or the window stalls while it reads.

## Where
- `crates/kchess-ui-reader/src/picture.rs`: module
- `crates/kchess-ui-reader/src/book.rs`: module
- `apps/gpui/src/links.rs`: `open_picture`, `open_dropped_picture`
- `crates/kchess-page-books/src/pages.rs`: `BooksPage::find_diagrams`
