use std::collections::HashMap;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use kchess_domain::color;
use kchess_domain::games::archive::{self, Identity, Snapshot};
use kchess_domain::games::computer::{self, ComputerGame, Effect};
use kchess_domain::games::local::{self, LocalClock, LocalGame};
use kchess_domain::games::session::{ComputerSession, LocalSession};
use kchess_domain::games::{Board, Clock, Host, Setup};
use kchess_domain::library::PlayedGame;

use super::{Out, side};

enum Problem {
    Missing(&'static str),
    Malformed(&'static str),
}

struct Reads<'a> {
    values: &'a Map<String, Value>,
    taken: HashMap<&'static str, usize>,
    problem: Option<Problem>,
    stored: Vec<Option<Value>>,
    sources: Vec<Value>,
    has_play: Vec<bool>,
    games: Option<Vec<Value>>,
    now: Option<f64>,
    id: Option<String>,
}

impl<'a> Reads<'a> {
    fn take(&mut self, kind: &'static str) -> Option<Value> {
        let index = self.taken.entry(kind).or_insert(0);
        let value = self
            .values
            .get(kind)
            .and_then(Value::as_array)
            .and_then(|list| list.get(*index))
            .cloned();
        *index += 1;
        if value.is_none() && self.problem.is_none() {
            self.problem = Some(Problem::Missing(kind));
        }
        value
    }

    fn typed<T: Default>(
        &mut self,
        kind: &'static str,
        read: impl FnOnce(&Value) -> Option<T>,
    ) -> T {
        let Some(value) = self.take(kind) else {
            return T::default();
        };
        read(&value).unwrap_or_else(|| {
            if self.problem.is_none() {
                self.problem = Some(Problem::Malformed(kind));
            }
            T::default()
        })
    }

    fn now(&mut self) -> f64 {
        let now = self.typed("now", Value::as_f64);
        self.now.get_or_insert(now);
        now
    }

    fn now_or(&mut self, at: Option<f64>) -> f64 {
        at.unwrap_or_else(|| self.now())
    }

    fn allowed(&mut self) -> bool {
        self.typed("allowed", Value::as_bool)
    }

    fn ready(&mut self) -> bool {
        self.typed("ready", Value::as_bool)
    }

    fn has_play(&mut self) -> bool {
        let has = self.typed("hasPlay", Value::as_bool);
        self.has_play.push(has);
        has
    }

    fn source(&mut self) -> Value {
        let source = self.take("source").unwrap_or(Value::Null);
        self.sources.push(source.clone());
        source
    }

    fn stored(&mut self, id: &str) -> Option<Value> {
        let games: Vec<Value> = self.typed("games", |v| v.as_array().cloned());
        let entry = games
            .iter()
            .find(|game| game.get("id").and_then(Value::as_str) == Some(id))
            .cloned();
        self.games.get_or_insert(games);
        self.stored.push(entry.clone());
        entry
    }

    fn new_id(&mut self) -> String {
        let id = self.typed("id", |v| v.as_str().map(str::to_string));
        self.id.get_or_insert(id).clone()
    }

    fn save(&mut self, state: &archive::State) {
        if !self.has_play() {
            return;
        }
        if !state.had_play && self.stored(&state.identity.id).is_none() {
            self.now();
        }
        self.source();
        self.now();
    }

    fn archive_reads(&self) -> Result<(Vec<PlayedGame>, Option<Snapshot>), String> {
        let games = self.games.clone().unwrap_or_default();
        let games = serde_json::from_value(Value::Array(games)).map_err(|e| e.to_string())?;
        let source = match self.sources.first() {
            None | Some(Value::Null) => None,
            Some(source) => {
                Some(serde_json::from_value(source.clone()).map_err(|e| e.to_string())?)
            }
        };
        Ok((games, source))
    }

    fn archive_host<'s>(
        &'s self,
        games: &'s [PlayedGame],
        source: Option<&'s Snapshot>,
    ) -> archive::Host<'s> {
        archive::Host {
            has_play: self.has_play.first().copied().unwrap_or(false),
            source,
            games,
            now: self.now.unwrap_or(0.0),
            new_id: self.id.clone().unwrap_or_default(),
        }
    }
}

#[derive(Default)]
struct Done {
    value: Value,
    state: Option<Value>,
    runtime: Option<Value>,
    written: Vec<&'static str>,
    effects: Vec<Value>,
}

fn to_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn transition(
    args: &[Value],
    body: impl FnOnce(&[Value], &mut Reads) -> Result<Done, String>,
) -> Out {
    let (reads, inputs) = args.split_last().ok_or("the reads are missing")?;
    let values = reads.as_object().ok_or("the reads must be an object")?;
    let mut reads = Reads {
        values,
        taken: HashMap::new(),
        problem: None,
        stored: Vec::new(),
        sources: Vec::new(),
        has_play: Vec::new(),
        games: None,
        now: None,
        id: None,
    };
    let done = body(inputs, &mut reads);
    match reads.problem {
        Some(Problem::Missing(kind)) => return Ok(json!({ "read": kind })),
        Some(Problem::Malformed(kind)) => {
            return Err(format!("the host's {kind} read is malformed"));
        }
        None => {}
    }
    let done = done?;
    let mut out = Map::new();
    out.insert("value".into(), done.value);
    if let Some(state) = done.state {
        out.insert("state".into(), state);
    }
    if let Some(runtime) = done.runtime {
        out.insert("runtime".into(), runtime);
    }
    out.insert("written".into(), json!(done.written));
    out.insert("effects".into(), Value::Array(done.effects));
    Ok(json!({ "done": out }))
}

fn arg<T: DeserializeOwned>(args: &[Value], i: usize, name: &str) -> Result<T, String> {
    let value = args
        .get(i)
        .filter(|value| !value.is_null())
        .ok_or_else(|| format!("{name} is missing"))?;
    serde_json::from_value(value.clone()).map_err(|error| format!("{name}: {error}"))
}

fn optional_arg<T: DeserializeOwned>(args: &[Value], i: usize) -> Result<Option<T>, String> {
    match args.get(i).filter(|value| !value.is_null()) {
        None => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| error.to_string()),
    }
}

fn saved_session<T: Default + Serialize + DeserializeOwned>(args: &[Value]) -> Result<T, String> {
    let mut session = to_value(&T::default());
    let partial = args.first().and_then(Value::as_object);
    for (field, value) in partial.into_iter().flatten() {
        if field != "version" && !value.is_null() {
            session[field] = value.clone();
        }
    }
    serde_json::from_value(session).map_err(|error| error.to_string())
}

pub fn call(method: &str, args: &[Value]) -> Option<Out> {
    Some(match method {
        "computerState" => saved_session(args)
            .map(|saved: ComputerSession| to_value(&computer::State::from(saved))),
        "computerInit" => transition(args, |_, reads| {
            let now = reads.now();
            let host = Host {
                now,
                allowed: reads.allowed(),
                ready: false,
            };
            Ok(Done {
                runtime: Some(to_value(&computer::Runtime::start(&host))),
                ..Done::default()
            })
        }),
        "computerView" => transition(args, computer_view),
        "computerAvailability" => computer_change(args, |game, _, reads| {
            let had_times = game.state().times.is_some();
            let allowed = reads.allowed();
            let host = Host {
                now: reads.now(),
                allowed,
                ready: false,
            };
            let effects = game.availability_changed(&host);
            let mut written = Vec::new();
            if !effects.is_empty() && had_times {
                written.push("times");
            }
            if !effects.is_empty() {
                written.extend(["epoch", "thinking"]);
            }
            Ok((Value::Null, effects, written))
        }),
        "computerExpire" => computer_step(args, |game, inputs, reads| {
            let at = reads.now_or(inputs.get(2).and_then(Value::as_f64));
            let effects = game.expire(at);
            Ok((json!(!effects.is_empty()), effects))
        }),
        "computerMove" => computer_step(args, |game, inputs, reads| {
            let uci: String = arg(inputs, 2, "uci")?;
            let mut host = unread_host();
            if !game.runtime().disposed {
                host.allowed = reads.allowed();
                if host.allowed {
                    host.ready = reads.ready();
                    let state = game.state();
                    if host.ready
                        && state.ply == state.moves.len()
                        && !game.over()
                        && !state.thinking
                        && game.board().turn() == state.color
                    {
                        host.now = reads.now();
                    }
                }
            }
            let (played, effects) = game.play(&uci, &host);
            Ok((json!(played), effects))
        }),
        "computerSearchStart" => computer_change(args, |game, _, reads| {
            let mut host = unread_host();
            let state = game.state();
            if !game.runtime().disposed
                && !state.thinking
                && game.board().turn() != state.color
                && !game.over()
            {
                host.ready = reads.ready();
                if host.ready {
                    host.allowed = reads.allowed();
                    if host.allowed {
                        host.now = reads.now();
                    }
                }
            }
            let request = game.search_start(&host);
            let written = if request.is_some() {
                vec!["thinking"]
            } else {
                vec![]
            };
            Ok((to_value(&request), Vec::new(), written))
        }),
        "computerSearchReply" => computer_step(args, |game, inputs, reads| {
            let reply: Reply = arg(inputs, 2, "reply")?;
            let mut host = unread_host();
            if !game.runtime().disposed
                && reply.epoch == game.state().epoch
                && reply.count == game.state().moves.len()
                && !game.over()
            {
                host.allowed = reads.allowed();
                if host.allowed {
                    host.now = reads.now();
                }
            }
            let effects = game.reply(reply.epoch, reply.count, &reply.reply, &host);
            Ok((Value::Null, effects))
        }),
        "computerSearchFailed" => computer_change(args, |game, inputs, _| {
            let epoch = epoch_arg(inputs)?;
            Ok((Value::Null, vec![game.failure(epoch)], Vec::new()))
        }),
        "computerSearchEnd" => computer_change(args, |game, inputs, _| {
            let epoch = epoch_arg(inputs)?;
            let written = if epoch == game.state().epoch {
                vec!["thinking"]
            } else {
                vec![]
            };
            game.search_end(epoch);
            Ok((Value::Null, Vec::new(), written))
        }),
        "computerStart" => computer_change(args, |game, inputs, reads| {
            let setup: Setup = arg(inputs, 2, "setup")?;
            let clock: Option<Clock> = optional_arg(inputs, 3)?;
            let mut host = unread_host();
            if clock.is_none_or(|clock| clock.checked().is_ok())
                && !game.runtime().disposed
                && Board::new(setup.clone(), Vec::new()).is_ok()
            {
                host.now = reads.now();
            }
            let effects = game
                .start(Some(setup), Some(clock), &host)
                .map_err(|e| e.message())?;
            let fields = [
                "setup", "clock", "moves", "ply", "resigned", "flagged", "times",
            ];
            let written = after_cancel(&effects, &fields);
            Ok((Value::Null, effects, written))
        }),
        "computerTakeback" => computer_change(args, |game, _, reads| {
            let mut host = unread_host();
            let state = game.state();
            if !game.runtime().disposed && !state.moves.is_empty() && state.flagged.is_none() {
                host.now = reads.now();
            }
            let effects = game.takeback(&host);
            let written = after_cancel(&effects, &["resigned", "flagged", "moves", "ply"]);
            Ok((Value::Null, effects, written))
        }),
        "computerResign" => computer_change(args, |game, _, _| {
            let effects = game.resign();
            let written = after_cancel(&effects, &["resigned", "ply"]);
            Ok((Value::Null, effects, written))
        }),
        "localState" => {
            saved_session(args).map(|saved: LocalSession| to_value(&local::State::from(saved)))
        }
        "localInit" => transition(args, |_, reads| {
            let runtime = local::Runtime {
                turn_started: reads.now(),
            };
            Ok(Done {
                runtime: Some(to_value(&runtime)),
                ..Done::default()
            })
        }),
        "localView" => transition(args, local_view),
        "localExpire" => local_step(args, |game, inputs, reads| {
            let at = reads.now_or(inputs.get(2).and_then(Value::as_f64));
            let flagged = game.expire(at);
            Ok((json!(flagged), flagged))
        }),
        "localMove" => local_step(args, |game, inputs, reads| {
            let uci: String = arg(inputs, 2, "uci")?;
            let at = if game.over() { 0.0 } else { reads.now() };
            let (san, flagged) = game.play(&uci, at);
            Ok((json!(san), flagged))
        }),
        "localTakeback" => local_step(args, |game, _, reads| {
            let state = game.state();
            let timed_out = state
                .times
                .is_some_and(|times| times.white <= 0.0 || times.black <= 0.0);
            let at = if state.moves.is_empty() || timed_out {
                0.0
            } else {
                reads.now()
            };
            game.takeback(at);
            Ok((Value::Null, false))
        }),
        "localStart" => local_change(args, Method::Start, |game, inputs, reads| {
            let setup: Setup = arg(inputs, 2, "setup")?;
            let clock: Option<LocalClock> = optional_arg(inputs, 3)?;
            let legal = clock
                .is_none_or(|clock| clock.white.checked().is_ok() && clock.black.checked().is_ok())
                && Board::new(setup.clone(), Vec::new()).is_ok();
            let at = if legal { reads.now() } else { 0.0 };
            game.start(setup, clock, at).map_err(|e| e.message())?;
            Ok((Value::Null, false))
        }),
        "localResign" => local_step(args, |game, inputs, _| {
            let color: String = arg(inputs, 2, "color")?;
            game.resign(side(&color));
            Ok((Value::Null, false))
        }),
        "localAgreeDraw" => local_step(args, |game, _, _| {
            game.agree_draw();
            Ok((Value::Null, false))
        }),
        "localTogglePause" => local_step(args, |game, _, reads| {
            let at = reads.now();
            Ok((Value::Null, game.toggle_pause(at)))
        }),
        "archiveState" => transition(args, |inputs, reads| {
            let identity: Option<Identity> = optional_arg(inputs, 0)?;
            if identity.is_none() {
                reads.new_id();
                reads.now();
            }
            let state = archive::State::new(identity, &reads.archive_host(&[], None));
            Ok(Done {
                value: to_value(&state),
                ..Done::default()
            })
        }),
        "archiveInit" => archive_step(args, |archive, inputs, reads| {
            let resume: bool = arg(inputs, 1, "resume")?;
            if !resume {
                reads.stored(&archive.identity.id);
                reads.new_id();
                reads.now();
            }
            let (games, source) = reads.archive_reads()?;
            let effects = archive.init(resume, &reads.archive_host(&games, source.as_ref()));
            let written = if resume { vec![] } else { vec!["identity"] };
            let base = reads.stored.first().cloned().flatten();
            Ok((effects, written, Spread::over(base, &["finished"])))
        }),
        "archiveSave" => archive_step(args, |archive, inputs, reads| {
            let finished: bool = arg(inputs, 1, "finished")?;
            let had_play = archive.had_play;
            reads.save(archive);
            let (games, source) = reads.archive_reads()?;
            let effects = archive.save(finished, &reads.archive_host(&games, source.as_ref()));
            let base = reads.sources.first().cloned();
            Ok((
                effects,
                save_written(had_play, reads, 0),
                Spread::over(base, FRESH_SAVE_FIELDS),
            ))
        }),
        "archiveReset" => archive_step(args, |archive, _, reads| {
            let had_play = archive.had_play;
            let previous = reads.stored(&archive.identity.id);
            let latest = reads.source();
            if !previous.is_some_and(|previous| previous.get("moves") == latest.get("moves")) {
                reads.save(archive);
            }
            reads.new_id();
            reads.now();
            let (games, source) = reads.archive_reads()?;
            let effects = archive.reset(&reads.archive_host(&games, source.as_ref()));
            let previous = reads.stored.first().cloned().flatten();
            let latest = reads.sources.first().cloned().unwrap_or(Value::Null);
            let kept = previous
                .as_ref()
                .is_some_and(|previous| previous.get("moves") == latest.get("moves"));
            let mut written = if kept {
                Vec::new()
            } else {
                save_written(had_play, reads, 1)
            };
            written.extend(["hadPlay", "identity"]);
            let spread = if kept {
                Spread::over(previous, &["result", "finished", "reason"])
            } else {
                Spread::over(Some(latest), FRESH_SAVE_FIELDS)
            };
            Ok((effects, written, spread))
        }),
        _ => return None,
    })
}

#[derive(serde::Deserialize)]
struct Epoch {
    epoch: u64,
}

#[derive(serde::Deserialize)]
struct Reply {
    epoch: u64,
    count: usize,
    #[serde(rename = "move")]
    reply: String,
}

fn unread_host() -> Host {
    Host {
        now: 0.0,
        allowed: false,
        ready: false,
    }
}

fn epoch_arg(inputs: &[Value]) -> Result<u64, String> {
    Ok(arg::<Epoch>(inputs, 2, "epoch")?.epoch)
}

fn computer_load(inputs: &[Value]) -> Result<ComputerGame, String> {
    let state: computer::State = arg(inputs, 0, "state")?;
    let runtime: computer::Runtime = arg(inputs, 1, "runtime")?;
    Ok(ComputerGame::new(state, runtime)?)
}

fn written_by(before: &computer::State, effects: &[Effect]) -> Vec<&'static str> {
    let mut written = Vec::new();
    let mut i = 0;
    while i < effects.len() {
        match (&effects[i], effects.get(i + 1)) {
            (Effect::StopEngine, Some(Effect::Flagged)) => {
                written.extend(["times", "flagged", "epoch", "thinking"]);
                i += 1;
            }
            (Effect::StopEngine, _) => written.extend(["epoch", "thinking"]),
            (Effect::Moved { .. }, _) => {
                if before.times.is_some() {
                    written.push("times");
                }
                written.extend(["moves", "ply"]);
            }
            _ => {}
        }
        i += 1;
    }
    written
}

type Stepped = (Value, Vec<Effect>, Vec<&'static str>);

fn computer_step(
    args: &[Value],
    body: impl FnOnce(&mut ComputerGame, &[Value], &mut Reads) -> Result<(Value, Vec<Effect>), String>,
) -> Out {
    computer_change(args, |game, inputs, reads| {
        let before = game.state().clone();
        let (value, effects) = body(game, inputs, reads)?;
        let written = written_by(&before, &effects);
        Ok((value, effects, written))
    })
}

fn computer_change(
    args: &[Value],
    body: impl FnOnce(&mut ComputerGame, &[Value], &mut Reads) -> Result<Stepped, String>,
) -> Out {
    transition(args, |inputs, reads| {
        let mut game = computer_load(inputs)?;
        let (value, effects, written) = body(&mut game, inputs, reads)?;
        Ok(Done {
            value,
            state: Some(to_value(game.state())),
            runtime: Some(to_value(game.runtime())),
            written,
            effects: effects.iter().map(to_value).collect(),
        })
    })
}

fn after_cancel(effects: &[Effect], fields: &[&'static str]) -> Vec<&'static str> {
    if effects.is_empty() {
        return Vec::new();
    }
    let mut written = vec!["epoch", "thinking"];
    written.extend_from_slice(fields);
    written
}

fn computer_view(inputs: &[Value], reads: &mut Reads) -> Result<Done, String> {
    let game = computer_load(inputs)?;
    let query: Value = arg(inputs, 2, "query")?;
    let value = match query
        .get("view")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "over" => json!(game.over()),
        "winner" => json!(game.winner().map(color::name)),
        "result" => {
            let verdict = game.result();
            let mut value = to_value(&verdict);
            if let Some(verdict) = &verdict {
                value["title"] = json!(verdict.title.english());
                value["detail"] = json!(verdict.detail.english());
            }
            value
        }
        "running" => json!(game.running()),
        "draw" => json!(game.draw().map(kchess_domain::said::Said::english)),
        "remaining" => {
            let color = side(
                query
                    .get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("white"),
            );
            let at = reads.now_or(query.get("at").and_then(Value::as_f64));
            json!(game.remaining(color, at))
        }
        "snapshot" => {
            let mut saved = to_value(&game.session(0.0));
            saved["clock"] = to_value(&game.state().clock);
            if game.state().times.is_some() {
                let white = game.remaining(color::Color::White, reads.now());
                let black = game.remaining(color::Color::Black, reads.now());
                saved["times"] = json!({ "white": white, "black": black });
            }
            saved
        }
        "archiveSnapshot" => to_value(&game.archive_snapshot()),
        other => return Err(format!("unknown computer view {other}")),
    };
    Ok(Done {
        value,
        ..Done::default()
    })
}

fn local_load(inputs: &[Value]) -> Result<LocalGame, String> {
    let state: local::State = arg(inputs, 0, "state")?;
    let runtime: local::Runtime = arg(inputs, 1, "runtime")?;
    Ok(LocalGame::new(state, runtime)?)
}

fn local_written(
    method: Method,
    before: &local::State,
    after: &local::State,
    flagged: bool,
) -> Vec<&'static str> {
    if flagged {
        return vec!["times", "result"];
    }
    match method {
        Method::Start => vec!["setup", "clock", "moves", "result", "paused", "times"],
        _ if after.moves.len() > before.moves.len() => {
            let mut written = if before.times.is_some() {
                vec!["times"]
            } else {
                vec![]
            };
            written.extend(["paused", "moves"]);
            written
        }
        _ if after.moves.len() < before.moves.len() => vec!["moves", "result"],
        _ if before.paused != after.paused => {
            let mut written = if before.paused { vec![] } else { vec!["times"] };
            written.push("paused");
            written
        }
        _ if before.result.is_none() && after.result.is_some() => vec!["result"],
        _ => Vec::new(),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Start,
    Other,
}

fn local_step(
    args: &[Value],
    body: impl FnOnce(&mut LocalGame, &[Value], &mut Reads) -> Result<(Value, bool), String>,
) -> Out {
    local_change(args, Method::Other, body)
}

fn local_change(
    args: &[Value],
    method: Method,
    body: impl FnOnce(&mut LocalGame, &[Value], &mut Reads) -> Result<(Value, bool), String>,
) -> Out {
    transition(args, |inputs, reads| {
        let mut game = local_load(inputs)?;
        let before = game.state().clone();
        let (value, flagged) = body(&mut game, inputs, reads)?;
        Ok(Done {
            value,
            state: Some(to_value(game.state())),
            runtime: Some(to_value(game.runtime())),
            written: local_written(method, &before, game.state(), flagged),
            effects: if flagged {
                vec![json!({ "type": "flagged" })]
            } else {
                Vec::new()
            },
        })
    })
}

fn local_view(inputs: &[Value], reads: &mut Reads) -> Result<Done, String> {
    let game = local_load(inputs)?;
    let query: Value = arg(inputs, 2, "query")?;
    let value = match query
        .get("view")
        .and_then(Value::as_str)
        .unwrap_or_default()
    {
        "over" => json!(game.over()),
        "result" => to_value(&game.result()),
        "running" => json!(game.running()),
        "remaining" => {
            let color = side(
                query
                    .get("color")
                    .and_then(Value::as_str)
                    .unwrap_or("white"),
            );
            let at = reads.now_or(query.get("at").and_then(Value::as_f64));
            json!(game.remaining(color, at))
        }
        "snapshot" => {
            let mut saved = to_value(&game.session(0.0));
            saved["clock"] = to_value(&game.state().clock);
            if game.state().times.is_some() {
                let white = game.remaining(color::Color::White, reads.now());
                let black = game.remaining(color::Color::Black, reads.now());
                saved["times"] = json!({ "white": white, "black": black });
            }
            saved
        }
        "archiveSnapshot" => to_value(&game.archive_snapshot()),
        other => return Err(format!("unknown local game view {other}")),
    };
    Ok(Done {
        value,
        ..Done::default()
    })
}

fn save_written(had_play: bool, reads: &Reads, stored_read_index: usize) -> Vec<&'static str> {
    let has_play = reads.has_play.first().copied().unwrap_or(false);
    if has_play
        && !had_play
        && reads
            .stored
            .get(stored_read_index)
            .is_some_and(Option::is_none)
    {
        vec!["identity", "hadPlay"]
    } else {
        vec!["hadPlay"]
    }
}

const FRESH_SAVE_FIELDS: &[&str] = &["id", "startedAt", "reason", "updatedAt", "finished"];

struct Spread {
    base: Value,
    fields: &'static [&'static str],
}

impl Spread {
    fn over(base: Option<Value>, fields: &'static [&'static str]) -> Spread {
        Spread {
            base: base.unwrap_or(Value::Null),
            fields,
        }
    }

    fn write(&self, game: &PlayedGame) -> Value {
        let typed = to_value(game);
        let mut out: Map<String, Value> = self.base.as_object().cloned().unwrap_or_default();
        for key in self.fields {
            if let Some(value) = typed.get(*key) {
                out.insert((*key).to_string(), value.clone());
            }
        }
        Value::Object(out)
    }
}

fn archive_step(
    args: &[Value],
    body: impl FnOnce(
        &mut archive::State,
        &[Value],
        &mut Reads,
    ) -> Result<(Vec<archive::Effect>, Vec<&'static str>, Spread), String>,
) -> Out {
    transition(args, |inputs, reads| {
        let mut state: archive::State = arg(inputs, 0, "state")?;
        let (effects, written, spread) = body(&mut state, inputs, reads)?;
        let effects = effects
            .into_iter()
            .map(|effect| match effect {
                archive::Effect::Save(game) => {
                    json!({ "type": "save", "game": spread.write(&game) })
                }
                archive::Effect::Remove(id) => json!({ "type": "remove", "id": id }),
            })
            .collect();
        Ok(Done {
            state: Some(to_value(&state)),
            written,
            effects,
            ..Done::default()
        })
    })
}
