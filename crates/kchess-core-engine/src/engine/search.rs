use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures_util::future::{BoxFuture, ready};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use super::job::{self, Line, Place};
use super::scheduler::Priority;
use super::slot::EngineSlot;
use super::status::{EngineTrust, computer_playing};
use super::uci::{UciController, truncate_for_log};
use super::{EngineContext, random_unit};
use crate::human_model::HumanModel;
use crate::tasks::{aborted as signal_aborted, lock};
use crate::time::now_ms;
use kchess_contracts::check::{Moves, check};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{BestMoveOptions, BestMoveOptionsFields};
use kchess_domain::games::human::{self, Candidate};
use kchess_domain::games::human_model;
use kchess_domain::js::number_to_string as js_number;
use kchess_domain::misc::constants::EngineLevel;
use kchess_domain::training::engine_levels::{self, EngineLevelInfo};
use kchess_domain::training::guess::Eval;
use kchess_domain::training::uci_info::parse_info;

pub const SUPERSEDED: kchess_contracts::said::Said =
    kchess_contracts::said::ENGINE_SEARCH_SUPERSEDED;
const INITIAL_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const WARM_IDLE: Duration = Duration::from_secs(120);

#[doc(hidden)]
pub type RandomSource = Arc<dyn Fn() -> f64 + Send + Sync>;

#[derive(Clone, Copy, Debug)]
enum Strength {
    Level(EngineLevel),
    Human(u32),
    Line,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub uci: String,
    pub score: Option<Eval>,
}

impl std::fmt::Display for Strength {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Strength::Level(level) => write!(f, "level={}", level.as_str()),
            Strength::Human(rating) => write!(f, "rating={rating}"),
            Strength::Line => write!(f, "line"),
        }
    }
}

struct Request {
    moves: Vec<String>,
    fen: Option<String>,
    movetime: Option<f64>,
    chess960: bool,
    fairy_variant: Option<&'static str>,
    strength: Strength,
    configured: String,
}

#[derive(Default)]
struct State {
    generation: u64,
    active: HashMap<u64, (u64, CancellationToken)>,
    ticket: u64,
    last_move_at: i64,
    line: Line,
}

struct Shared {
    ctx: EngineContext,
    random: RandomSource,
    trust: EngineTrust,
    human_model: OnceLock<HumanModel>,
    state: Mutex<State>,
    warm: Arc<EngineSlot>,
}

#[derive(Clone)]
pub struct Search {
    shared: Arc<Shared>,
}

struct Finish {
    shared: Arc<Shared>,
    connection: u64,
    ticket: u64,
}

impl Drop for Finish {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        if state
            .active
            .get(&self.connection)
            .is_some_and(|(ticket, _)| *ticket == self.ticket)
        {
            state.active.remove(&self.connection);
        }
        if state.active.is_empty() {
            self.shared.warm.release();
        }
    }
}

type Ticket = (u64, u64, CancellationToken, Place);

impl Search {
    pub fn new(ctx: EngineContext) -> Search {
        Search::with_random(ctx, Arc::new(random_unit))
    }

    #[doc(hidden)]
    pub fn with_random(ctx: EngineContext, random: RandomSource) -> Search {
        Search {
            shared: Arc::new(Shared {
                warm: EngineSlot::new(ctx.clone(), WARM_IDLE),
                ctx,
                random,
                trust: EngineTrust::default(),
                human_model: OnceLock::new(),
                state: Mutex::new(State::default()),
            }),
        }
    }

    pub fn use_human_model(&self, model: HumanModel) {
        let _ = self.shared.human_model.set(model);
    }

    pub fn engine_threads(&self) -> usize {
        self.shared.ctx.scheduler.search_threads()
    }

    pub fn trust_engine_path(&self, path: &Path) {
        self.shared.trust.trust(path);
    }

    pub fn is_trusted_engine_path(&self, path: &Path) -> bool {
        self.shared
            .trust
            .is_trusted(path, &self.shared.ctx.locations.managed_dir)
    }

    #[doc(hidden)]
    pub fn stop_engine(&self, close: bool) {
        let mut state = lock(&self.shared.state);
        state.generation += 1;
        for (_, token) in state.active.values() {
            token.cancel();
        }
        if close {
            self.shared.warm.close();
        }
    }

    pub fn stop_connection(&self, connection: u64) {
        if let Some((_, token)) = lock(&self.shared.state).active.get(&connection) {
            token.cancel();
        }
    }

    pub fn reset_engine(&self) {
        self.stop_engine(true);
        self.shared.trust.clear();
        lock(&self.shared.state).last_move_at = 0;
    }

    #[doc(hidden)]
    pub fn computer_playing(&self, within_ms: i64) -> bool {
        let state = lock(&self.shared.state);
        computer_playing(
            !state.active.is_empty(),
            state.last_move_at,
            within_ms,
            now_ms(),
        )
    }

    #[doc(hidden)]
    pub fn best_move(
        &self,
        moves: Value,
        level: EngineLevel,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<String>> {
        let strength = Strength::Level(level);
        moved(self.checked_search(moves, strength, configured, options))
    }

    #[doc(hidden)]
    pub fn best_line(
        &self,
        moves: Value,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<Found>> {
        self.checked_search(moves, Strength::Line, configured, options)
    }

    #[doc(hidden)]
    pub fn human_move(
        &self,
        moves: Value,
        rating: u32,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<String>> {
        moved(self.checked_search(moves, Strength::Human(rating), configured, options))
    }

    fn checked_search(
        &self,
        moves: Value,
        strength: Strength,
        configured: &str,
        options: Value,
    ) -> BoxFuture<'static, Result<Found>> {
        let checked = check::<Moves>(moves).and_then(|moves| {
            let options = match options {
                Value::Null => BestMoveOptions::default(),
                options => check::<BestMoveOptions>(options)?,
            };
            Ok((moves.into_vec(), options))
        });
        let (moves, options) = match checked {
            Ok(checked) => checked,
            Err(refusal) => {
                return Box::pin(ready(Err(CoreError::new(refusal))));
            }
        };
        self.search_with_settings(moves, strength, options, ready(Ok(configured.to_string())))
    }

    pub fn best_move_with_settings<'a>(
        &self,
        moves: Vec<String>,
        level: EngineLevel,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<String>> {
        let strength = Strength::Level(level);
        moved(self.search_with_settings(moves, strength, options, configured))
    }

    pub fn best_line_with_settings<'a>(
        &self,
        moves: Vec<String>,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<Found>> {
        self.search_with_settings(moves, Strength::Line, options, configured)
    }

    pub fn human_move_with_settings<'a>(
        &self,
        moves: Vec<String>,
        rating: u32,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<String>> {
        moved(self.search_with_settings(moves, Strength::Human(rating), options, configured))
    }

    fn search_with_settings<'a>(
        &self,
        moves: Vec<String>,
        strength: Strength,
        options: BestMoveOptions,
        configured: impl Future<Output = Result<String>> + Send + 'a,
    ) -> BoxFuture<'a, Result<Found>> {
        let mut request = match prepare(moves, options.into_inner(), strength, "") {
            Ok(request) => request,
            Err(cause) => return Box::pin(ready(Err(cause))),
        };
        let connection = crate::connection::current_or_app();
        let (epoch, ticket, token, place) = self.register(connection);
        let shared = Arc::clone(&self.shared);
        Box::pin(async move {
            let mut place = place;
            let _finish = Finish {
                shared: Arc::clone(&shared),
                connection,
                ticket,
            };
            let mut key = String::new();
            let outcome = async {
                place.turn().await;
                request.configured = job::configured(&token, configured).await?;
                attempt(&shared, &request, epoch, &token, &mut key).await
            }
            .await;
            outcome.map_err(|cause| {
                let fen = match &request.fen {
                    Some(fen) => format!("fen={}", truncate_for_log(fen, 60)),
                    None => "startpos".to_string(),
                };
                let shown_key = if key.is_empty() { "unstarted" } else { &key };
                let context = format!(
                    "{} moves={} engine={} {fen}",
                    request.strength,
                    request.moves.len(),
                    truncate_for_log(shown_key, 80),
                );
                let labels = ("Engine search superseded", "Engine search failed");
                if job::interrupted(
                    &*shared.ctx.host,
                    "engine",
                    labels,
                    &context,
                    &cause,
                    &token,
                ) {
                    CoreError::aborted(SUPERSEDED)
                } else {
                    cause
                }
            })
        })
    }

    fn register(&self, connection: u64) -> Ticket {
        let mut state = lock(&self.shared.state);
        let epoch = state.generation;
        state.ticket += 1;
        let ticket = state.ticket;
        let token = CancellationToken::new();
        if let Some((_, superseded)) = state.active.insert(connection, (ticket, token.clone())) {
            superseded.cancel();
        }
        self.shared.warm.keep();
        state.last_move_at = now_ms();
        let place = state.line.join();
        (epoch, ticket, token, place)
    }
}

fn prepare(
    moves: Vec<String>,
    options: BestMoveOptionsFields,
    strength: Strength,
    configured: &str,
) -> Result<Request> {
    let chess960 = options.chess960 == Some(true);
    let start = options.fen.as_deref().unwrap_or(INITIAL_FEN);
    let invalid =
        || CoreError::new(kchess_contracts::said::INVALID_COMPUTER_POSITION_OR_MOVE_HISTORY);
    let fairy = options
        .variant
        .filter(|variant| variant.fairy_name().is_some());
    let fairy_variant = fairy.and_then(kchess_domain::variant::Variant::fairy_name);
    let moves = match fairy {
        Some(variant) => {
            kchess_domain::replay::replay_setup_count(variant, start, &moves)
                .filter(|count| *count == moves.len())
                .ok_or_else(invalid)?;
            moves
        }
        _ => kchess_domain::replay::engine_line(start, &moves, chess960).ok_or_else(invalid)?,
    };
    Ok(Request {
        moves,
        fen: options.fen,
        movetime: options.movetime.map(|ms| ms as f64),
        chess960,
        fairy_variant,
        strength,
        configured: configured.to_string(),
    })
}

async fn attempt(
    shared: &Arc<Shared>,
    request: &Request,
    epoch: u64,
    token: &CancellationToken,
    key: &mut String,
) -> Result<Found> {
    let wanted = || job::still_wanted(token, epoch, lock(&shared.state).generation);
    wanted()?;
    if let Some(uci) = modelled_move(shared, request, token).await {
        wanted()?;
        "maia".clone_into(key);
        return Ok(Found { uci, score: None });
    }
    wanted()?;
    let located = shared
        .warm
        .locate(&request.configured, request.fairy_variant.is_some())
        .await?;
    key.clone_from(&located.key);
    wanted()?;
    let target = shared.warm.open(&located, || token.is_cancelled())?.uci;
    shared
        .ctx
        .lease(Priority::Computer, token, async {
            wanted()?;
            target.ready().await?;
            wanted()?;
            target.write("ucinewgame")?;
            let level = match request.strength {
                Strength::Human(rating) => {
                    return human_search(shared, request, rating, &target, token)
                        .await
                        .map(|uci| Found { uci, score: None });
                }
                Strength::Level(level) => level,
                Strength::Line => EngineLevel::Max,
            };
            search_under_lease(shared, request, engine_levels::info(level), &target, token).await
        })
        .await
}

fn search_options<'a>(
    request: &'a Request,
    threads: &'a str,
    chess960: &'a str,
    strength: [(&'a str, &'a str); 3],
) -> Vec<(&'a str, &'a str)> {
    let mut options = vec![
        ("Threads", threads),
        ("Hash", "64"),
        ("UCI_Chess960", chess960),
    ];
    options.extend(strength);
    if let Some(variant) = request.fairy_variant {
        options.insert(0, ("UCI_Variant", variant));
    }
    options
}

async fn modelled_move(
    shared: &Arc<Shared>,
    request: &Request,
    token: &CancellationToken,
) -> Option<String> {
    let Strength::Human(rating) = request.strength else {
        return None;
    };
    if request.chess960 || request.fairy_variant.is_some() {
        return None;
    }
    let model = shared.human_model.get()?;
    let pos = human_model::position(request.fen.as_deref(), &request.moves)?;
    let thinking = request.movetime.unwrap_or(human::movetime(rating) as f64);
    let thought = tokio::time::sleep(Duration::from_millis(thinking.max(0.) as u64));
    let chances = model.chances(pos, rating).await?;
    let chosen = human_model::choose(&chances, (shared.random)())?.to_string();
    tokio::select! {
        () = thought => {}
        () = token.cancelled() => {}
    }
    Some(chosen)
}

async fn human_search(
    shared: &Arc<Shared>,
    request: &Request,
    rating: u32,
    target: &UciController,
    token: &CancellationToken,
) -> Result<String> {
    let threads = shared.ctx.scheduler.search_threads().to_string();
    let chess960 = request.chess960.to_string();
    let lines = human::LINES.to_string();
    let strength = [
        ("UCI_LimitStrength", "false"),
        ("Skill Level", "20"),
        ("MultiPV", lines.as_str()),
    ];
    target
        .ensure_options(&search_options(request, &threads, &chess960, strength))
        .await?;
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    target.write(&job::position_command(
        request.fen.as_deref(),
        &request.moves,
    ))?;
    let movetime = request.movetime.unwrap_or(human::movetime(rating) as f64);
    let latest_by_rank: Arc<Mutex<Vec<Option<Candidate>>>> =
        Arc::new(Mutex::new(vec![None; human::LINES as usize]));
    let sink = Arc::clone(&latest_by_rank);
    let command = format!(
        "go depth {} movetime {}",
        human::depth(rating),
        js_number(movetime)
    );
    let timeout = Duration::from_millis(15_000f64.max(movetime + 10_000.0) as u64);
    let response = target
        .search(
            &command,
            move |line: &str| {
                let Some(info) = parse_info(line, true) else {
                    return;
                };
                let rank = info.line.rank;
                if !(rank >= 1.0 && rank <= f64::from(human::LINES)) {
                    return;
                }
                let Some(uci) = info.line.pv.first().cloned() else {
                    return;
                };
                if let Some(slot) = lock(&sink).get_mut(rank as usize - 1) {
                    *slot = Some(Candidate {
                        uci,
                        cp: info.line.cp,
                        mate: info.line.mate,
                    });
                }
            },
            Some(timeout),
            Some(token),
        )
        .await?;
    let candidates: Vec<Candidate> = lock(&latest_by_rank).iter().flatten().cloned().collect();
    let mv = human::pick(&candidates, rating, (shared.random)())
        .or_else(|| response.split_whitespace().nth(1).map(str::to_string));
    match mv {
        Some(mv) if !mv.is_empty() && mv != "(none)" && mv != "0000" => Ok(mv),
        _ => Err(CoreError::new(
            kchess_contracts::said::STOCKFISH_FOUND_NO_LEGAL_MOVE,
        )),
    }
}

async fn search_under_lease(
    shared: &Arc<Shared>,
    request: &Request,
    profile: &EngineLevelInfo,
    target: &UciController,
    token: &CancellationToken,
) -> Result<Found> {
    let threads = shared.ctx.scheduler.search_threads().to_string();
    let elo = profile.uci_elo.filter(|elo| *elo != 0.0);
    let strength = match elo {
        Some(elo) => ("UCI_Elo", js_number(elo)),
        None => ("Skill Level", js_number(profile.skill.unwrap_or(20.0))),
    };
    let chess960 = request.chess960.to_string();
    let limit = elo.is_some().to_string();
    let strength = [
        ("UCI_LimitStrength", limit.as_str()),
        (strength.0, strength.1.as_str()),
        ("MultiPV", "1"),
    ];
    target
        .ensure_options(&search_options(request, &threads, &chess960, strength))
        .await?;
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    let movetime = request.movetime.unwrap_or(profile.time);
    target.write(&job::position_command(
        request.fen.as_deref(),
        &request.moves,
    ))?;
    let random = (shared.random)() < profile.random_move.unwrap_or(0.0);
    let legal: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&legal);
    let best_line_score: Arc<Mutex<Option<Eval>>> = Arc::new(Mutex::new(None));
    let score_sink = Arc::clone(&best_line_score);
    let command = if random {
        "go perft 1".to_string()
    } else {
        format!("go movetime {}", js_number(movetime))
    };
    let timeout = Duration::from_millis(15_000f64.max(movetime + 10_000.0) as u64);
    let response = target
        .search(
            &command,
            move |line: &str| {
                if let Some(mv) = perft_move(line) {
                    lock(&sink).push(mv);
                } else if let Some(score) = best_score(line) {
                    *lock(&score_sink) = Some(score);
                }
            },
            Some(timeout),
            Some(token),
        )
        .await?;
    let mv = if random {
        let moves = lock(&legal).clone();
        if moves.is_empty() {
            None
        } else {
            let index = ((shared.random)() * moves.len() as f64).floor() as usize;
            moves.get(index.min(moves.len() - 1)).cloned()
        }
    } else {
        response.split_whitespace().nth(1).map(str::to_string)
    };
    match mv {
        Some(mv) if !mv.is_empty() && mv != "(none)" && mv != "0000" => Ok(Found {
            uci: mv,
            score: if random {
                None
            } else {
                *lock(&best_line_score)
            },
        }),
        _ => Err(CoreError::new(
            kchess_contracts::said::STOCKFISH_FOUND_NO_LEGAL_MOVE,
        )),
    }
}

fn best_score(line: &str) -> Option<Eval> {
    let info = parse_info(line, true)?;
    if info.line.rank != 1.0 {
        return None;
    }
    match (info.line.mate, info.line.cp) {
        (Some(mate), _) => Some(Eval::Mate(mate as i32)),
        (None, Some(cp)) => Some(Eval::Cp(cp as i32)),
        (None, None) => None,
    }
}

fn moved<'a>(search: BoxFuture<'a, Result<Found>>) -> BoxFuture<'a, Result<String>> {
    Box::pin(async move { search.await.map(|found| found.uci) })
}

fn perft_move(line: &str) -> Option<String> {
    let (mv, count) = line.split_once(": ")?;
    let bytes = mv.as_bytes();
    let square =
        |file: u8, rank: u8| (b'a'..=b'h').contains(&file) && (b'1'..=b'8').contains(&rank);
    let shaped = match bytes {
        [piece, b'@', file, rank] => b"PNBRQ".contains(piece) && square(*file, *rank),
        [from_file, from_rank, to_file, to_rank, rest @ ..] => {
            square(*from_file, *from_rank)
                && square(*to_file, *to_rank)
                && matches!(rest, [] | [b'n' | b'b' | b'r' | b'q' | b'k'])
        }
        _ => false,
    };
    let counted = !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit());
    (shaped && counted).then(|| mv.to_string())
}

#[cfg(test)]
mod tests {
    use super::{BestMoveOptionsFields, Strength, perft_move, prepare};

    #[test]
    fn a_variant_game_replays_by_its_rules() {
        let moves: Vec<String> = ["e2e4", "d7d5", "e4d5", "d8d5", "P@e4"]
            .map(String::from)
            .to_vec();
        let options = BestMoveOptionsFields {
            variant: Some(kchess_domain::variant::Variant::Crazyhouse),
            ..BestMoveOptionsFields::default()
        };
        let max = || Strength::Level(super::EngineLevel::Max);
        let request = prepare(moves.clone(), options, max(), "").expect("a crazyhouse game");
        assert_eq!(request.moves, moves);
        assert_eq!(request.fairy_variant, Some("crazyhouse"));
        assert!(prepare(moves, BestMoveOptionsFields::default(), max(), "").is_err());
    }

    #[test]
    fn perft_lists_moves_drops_and_promotions() {
        assert_eq!(perft_move("e2e4: 1").as_deref(), Some("e2e4"));
        assert_eq!(perft_move("P@e3: 1").as_deref(), Some("P@e3"));
        assert_eq!(perft_move("a7a8q: 1").as_deref(), Some("a7a8q"));
        assert_eq!(perft_move("a7a8k: 1").as_deref(), Some("a7a8k"));
        for line in [
            "K@e3: 1",
            "e2e9: 1",
            "a7a8x: 1",
            "Nodes searched: 20",
            "e2e4: x",
        ] {
            assert_eq!(perft_move(line), None, "{line}");
        }
    }
}
