# 0296. GPUI mistakes that compile are caught by lints over the app's syntax, run by xtask

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Some GPUI mistakes compile and then fail at run time, or leave the app inconsistent. Zed finds
its own with dylint lints in its own repository, but those run inside rustc on a
pinned nightly with Zed's private crates, which would build the whole workspace a second time in
CI. Each of KChess's lints exists because of a failure seen in the app:

- `cx.notify()` in `render` asks for another frame every frame; `entity.update(cx, …)` there
  changes state while drawing it; `self.field = …` there changes the view's own state while
  drawing it: Home once made a new board in `render` whenever a key it formatted every frame
  changed. Mutating calls (`retain`, `insert`, `take`, `get_or_insert_with`…, and
  `mem::take(&mut self.field)`) count as assignment. The disk, a process or a sleep in `render`
  stops every window.
- `x.update(cx, |…| x.update(…))` borrows the entity twice, and GPUI panics.
- A failure's message that reaches the page (`Err(cause) => this.error = Some(cause.message)`)
  but not the log leaves no trace in the diagnostics; a core answer whose failure is thrown away
  (`answer.ok()`, `if let Ok(x) = answer` with no `else`, `let _ = answer.await`, an `Err(_)`
  arm) leaves the page showing what it showed, and nobody learns why.
- A GPUI Kit button made `.xsmall()` is 20 px tall, under the 24 px a target needs (WCAG 2.5.8);
  the layout audit holds that only in the states it draws. A kit button with neither `.label`
  nor `.accessibility_label` has no name for a screen reader: text as a child names nothing, and
  a tooltip only describes. A button with `.loading(…)` and no `.icon(…)` grows by a spinner
  while busy, moving what is beside it (Cancel beside Import, a dialog's whole footer).
- A detached task that asks the core and writes its answer into the view with no guard lets an
  earlier, slower answer overwrite a later one: open game 1, then game 2, and game 1 lands on
  the board (#715 fixed seven such races). Since the answer may be awaited in a task spawned
  after the call was made, a function counts as asking the core when it asks anywhere in it.
- `let _ = page.update(cx, …)` throws a weak entity's answer away as `let _ =` would any other
  failure; a closed view's `Err` is the one result that may go unread, and `.ok()` says so.
- The same label carried different icons on different pages: Follow player was a plus on one
  page and a person-plus on another, Reconnect a link on four and a sign-in arrow on two.
- The Online page's `chat_dock`, which `render` drew through `game_view`, marked the chat read
  while drawing it. `drawn_through` exists because of it.

## Decision
`cargo xtask lints` reads the app's sources (`app_sources`) with `syn`, from the syntax and not
the types, and runs in `check-fast` when an app source changes; CI runs it as the test
`the_app_keeps_the_gpui_rules`. Files that hold only tests, and test modules and functions, are
left out.

- A view's `render` is known by its trait (`impl Render for …`, `impl RenderOnce for …`), and the
  parts it draws through by their name (`fn render_…` in any other impl). `render` is read with
  every method of its type it calls on `self`, in any file of its crate, and the methods those
  call (`drawn_through`), so a helper `render` draws through is held to its rules. In an
  `impl Render` / `impl RenderOnce`, only `render` is collected: its siblings in the trait impl
  are never called as `self.…` from `render`. In any other impl every method is collected, and a
  `render_…` method is a starting point. A method is matched by its crate's source folder and its
  type, which together name the impl's `self`. Each finding names the file it is in (by its index
  in the files given) and the `render` or part it was first reached from.
- What a closure or async block in them does runs later, so it is left alone, as GPUI allows,
  unless the closure names a borrowed `self`: a listener is `'static` and cannot borrow the view,
  so such a closure runs while `render` does, and is read too.
- `BLOCKING_CALLS` names a blocking call by its path's last two segments (`fs::read`,
  `File::open`), `*` standing for any function of that module.
- `syn` leaves a macro's body as tokens; views build children in `vec![…]` and `format!`, so a
  macro's body is parsed as a list of expressions and read like any other code.
- A guard against a stale answer is `Loading`, `Live`, `runs::Records`, or an epoch or turn checked
  with `is_current` / `is_latest`; keeping the task where the next request drops it (`Epoch::hold`,
  `Loading::hold`, or a field it replaces) also guards it and cancels the superseded one. A guard
  is found as a word of any identifier in the spawned task, without case (`is_latest_open`,
  `Loading`, `login_reads_epoch`), from `GUARDS`: loading, live, latest, current, superseded,
  epoch, settle, records, turn. An `update` closure that compares one of the view's fields with
  something (`if state.resumes != attempt { return }`) is guarded too, whatever the field is named:
  it checks the request's own count or turn when the answer comes. The lint fires only when a
  detached `spawn…` both asks the core (anywhere in it) and assigns inside an `update`/`update_in`
  closure.
- A failure is shown through `Loading` or `loading::failure`, which log it too, or logged with
  `.warn_on_err()`.
- `widgets::text_button` is xsmall with a 24 px `min_h`; `widgets::trailing_icon(button, label,
  glyph)` names the button it is given.
- `icon_per_label` compares every labelled kit button whose label and icon are both written out
  across all files: one label, one icon.
- A line that must stay says why on the line before: `// gpui-lints: allow(<lint>) <reason>`.
- `trailing_icon` exists because a kit button's own icon goes before its label, and text drawn as
  a child names nothing, so a button reading a label with a glyph after it (Next →, Show all →)
  is named with `accessibility_label(label)`.
- `dropped_failure` knows a core call by its name and its one argument, the call itself
  (`core.request(calls::Library {})`): `request`, `request_now` or `lookup`. An HTTP client's
  `request(method, url)` takes two, so it is not taken for one.
- A value is a core answer when it is the call, awaited or not, a closure's answer
  (`this.update(cx, |_, cx| core.request(…))`), a block's or a branch's last value, one wrapped
  (`Some(core.request(…))`), or one of several calls made at once in a tuple and awaited later by
  position (`calls.0.await`). A value merely computed after a call asked the core
  (`let rebuilt = { let rated = core.request(…).await…; Some(series(rated)) }`) is not one, and
  a named field (`saved.profile` in `Ok(saved) =>`) is a value already answered.
- An answer passed to any call (`loading.settle(turn, area, &answer)`, `this.show(answer)`) is
  that call's to handle and no longer the function's. A function nested inside another is read
  as its own.
- A failure is thrown away by `let _ = answer.await`; by `let Ok(x) = answer else { … }` whose
  `else` does not log; by `if let Ok(x) = answer` (alone or joined with `&&`) with no `else`; by
  `.ok()`, `.unwrap_or(…)`, `.unwrap_or_default()`, or `.unwrap_or_else(|_| …)` that does not
  log (`|cause|` may log it, `|_|` cannot); and by an `Err(_)` arm that does not log, unless a
  guarded arm that binds the failure comes before it (`Err(cause) if !cause.aborted => …`), so
  `Err(_)` is only what that one leaves (a cancelled search).

## Consequences
The lints see names, not types: a rename of `render_…` helpers, `trailing_icon`, the guard types
or the logging helpers must be followed in the lints, and a mistake hidden behind an unusual
name or a macro whose body is not a list of expressions goes unseen. In exchange the check needs
no nightly and no second build. An `allow` marker must sit directly on the line before the
finding and give its reason.

## Where
- `tooling/xtask/src/gpui_lints.rs`: `Lints`, `macro_exprs`, `button_named_by_trailing_icon`,
  `allowed`, `check`, `is_test_file`
- `tooling/xtask/src/gpui_lints/render.rs`: `InRender`, `borrows_self`, `names_self`,
  `BLOCKING_CALLS`, `BLOCKING_METHODS`, `FIELD_WRITES`
- `tooling/xtask/src/gpui_lints/drawn_through.rs`: `drawn_through`, `Impls`, `SelfCalls`, `Method`
- `tooling/xtask/src/gpui_lints/unguarded_answer.rs`: `Lints::detached`, `GUARDS`, `WritesBack`,
  `Assigns`, `AsksCore`
- `tooling/xtask/src/gpui_lints/buttons.rs`
- `tooling/xtask/src/gpui_lints/icon_per_label.rs`: `mixed_icons`
- `crates/kchess-ui-app/src/loading.rs`: `failure`
- `crates/kchess-ui/src/widgets/panel.rs`: `text_button`, `trailing_icon`
- `tooling/xtask/src/gpui_lints/dropped_failure.rs`: `is_core_call`, `asks_core`, `Answers`
- `tooling/xtask/src/gpui_lints/unlogged_failure.rs`: `FailureUse::visit_macro` (a macro's body,
  `format!("…{}", cause.message)`, parsed as a list of expressions), `failures` (syn 3 keeps an
  arm's guard in its pattern, `Err(cause) if !cause.aborted`, so `Pat::Guard` is read through)
