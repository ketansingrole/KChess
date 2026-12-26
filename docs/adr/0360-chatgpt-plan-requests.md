# 0360. ChatGPT plan requests run only when asked, never retry, and count only a completed stream

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A person's ChatGPT plan pays for every request KChess sends on it. OpenAI's Responses API
streams an answer as server-sent events, each a single `data:` line, and can fail it after text
has arrived (`response.failed`, `response.incomplete`). Its errors carry an `error.code` that
OpenAI's recovery guide sorts into limits, ineligible accounts, sign-ins to redo and unsupported
features; not every error is an `error` object, some are `{"detail": "…"}`. A server that sent
its headers and then stalled the body kept a call, and the sign-in refresh lock it held, forever,
so every later AI call waited.

## Decision
- Nothing here runs but at the person's asking, and nothing retries a limit.
- An answer counts only once its stream says `response.completed`; a stream that ends without it
  is an error. `Stream::feed` reads one event per `data:` line, and bytes are fed only up to the
  last whole UTF-8 character (`whole_characters_len`).
- `problem_of` maps `error.code` as the recovery guide sorts it; `refused` falls back to the HTTP
  status, and reads `error.message` or `detail` only for the log.
- `answered_in_time` holds the whole exchange, headers and body, to `ANSWER_TIMEOUT`, and
  `Ai::answered` also ends it when the core closes. Bodies read whole are bounded by `BODY_LIMIT`;
  a streamed answer by `ANSWER_LIMIT`. A refused answer's body is read only for the log, so past
  `BODY_LIMIT` the status alone says what went wrong.
- An answer already saved is shown without a request. Answers are saved by model, so with no model
  chosen `Ai` remembers the first one of the last list, with the email of the account it was read
  for: another account, or one without an email, is asked for its own list first. Only a question
  with no saved answer lists the models again before asking.

## Consequences
A change must not add retries or count partial text as an answer, and must keep every request
bounded in time and size, or one stalled server holds the refresh lock for every later call.
Listing the models also renews a sign-in that is due, so a saved answer renews nothing and still
shows with an expired sign-in, whether the model was chosen or remembered. It never shows once
ChatGPT is disconnected.

## Where
- `crates/kchess-core/src/ai.rs`: `ANSWER_TIMEOUT`, `ANSWER_LIMIT`, `BODY_LIMIT`, `problem_of`, `refused`, `Stream`, `whole_characters_len`, `answered_in_time`, `Ai::answered`, `Ai::respond`, `Ai::first_model_of`
- `crates/kchess-core/src/facade/ai.rs`: `explain`, `ai_model_list`
