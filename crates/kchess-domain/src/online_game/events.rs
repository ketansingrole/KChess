use serde_json::Number;

use super::connection::{Lane, OnlineConnection, OnlinePhase};
use super::model::{
    ChatEntry, ChatRoom, ClockConfig, Effect, FinishedGame, GamePhase, Offer, Run, Setup, Told,
};
use super::server::{ChatLine, GameFull, GameRef, GameState, OpponentGone, Player, ServerEvent};
use crate::color::{self, Color};
use crate::js;
use crate::misc::constants::NotificationKind;
use crate::named::Named;
use crate::records::games::GameStatus;
use crate::result::GameResult;
use crate::said::{self, Said};
use crate::variant::Variant;

const LICHESS_DAYS_PER_MOVE: [f64; 7] = [1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 14.0];

fn moves_of(text: Option<&str>) -> Vec<String> {
    js::trim(text.unwrap_or_default())
        .split(js::is_space)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Told {
    fn hear(&mut self, report: &OnlineConnection) {
        if report.lane != Lane::Game {
            self.failure = report.kind.or(self.failure);
            return;
        }
        self.failure = report.kind;
        self.failed = report.kind.is_some().then(|| report.clone());
        self.lost_game = match report.phase {
            OnlinePhase::Disconnected | OnlinePhase::AuthRequired => report.game_id.clone(),
            _ => String::new(),
        };
    }
}

impl Run<'_> {
    pub(crate) fn read_event(&mut self, event: &ServerEvent) {
        let default = GameRef::default();
        match event {
            ServerEvent::GameStart { game } => self.game_start(game.as_ref().unwrap_or(&default)),
            ServerEvent::GameFinish { game } => self.game_finish(game.as_ref().unwrap_or(&default)),
            ServerEvent::OpponentGone(gone) => self.opponent_gone(gone),
            ServerEvent::ChatLine(line) => self.chat_line(line),
            ServerEvent::GameFull(full) => self.game_full(full),
            ServerEvent::GameState(state) => self.game_state(state),
            ServerEvent::Other => {}
        }
    }

    pub(crate) fn read_connection(&mut self, report: &OnlineConnection) {
        let Ok(session) = report.epoch() else {
            return;
        };
        if session < self.m.state_epoch {
            return;
        }
        if session != self.m.state_epoch {
            self.m.state_epoch = session;
            self.effect(Effect::ConnectionChanged);
        }
        let ends_check = self
            .m
            .online_connection
            .as_ref()
            .is_some_and(OnlineConnection::checking);
        self.m.online_connection = Some(report.clone());
        self.m.told.hear(report);
        if !report.account.is_empty() {
            self.m.online_account = report.account.clone();
        }
        if !report.game_id.is_empty() {
            self.m.online_id = report.game_id.clone();
        }
        if report.lane == Lane::Events && !self.m.online_id.is_empty() {
            return;
        }
        if report.lane == Lane::Game && report.phase == OnlinePhase::Idle {
            if ends_check && self.m.online_phase == GamePhase::Seeking {
                return;
            }
            self.m.online_phase = GamePhase::Idle;
            self.m.online_id.clear();
            self.m.online_status = Some(said::NO_GAME_IN_PROGRESS);
            self.clock_pause();
        }
        if report.lane == Lane::Game
            && report.phase == OnlinePhase::Disconnected
            && self.m.online_id.is_empty()
            && matches!(
                self.m.online_phase,
                GamePhase::Idle | GamePhase::Disconnected
            )
        {
            self.m.online_phase = GamePhase::Idle;
            return;
        }
        if report.unreachable() {
            self.m.online_phase = GamePhase::Disconnected;
            self.m.online_status = Some(
                report
                    .message
                    .clone()
                    .unwrap_or(said::CONNECTION_INTERRUPTED_RECONNECT_TO_RECOVER),
            );
            self.clock_pause();
        }
    }

    pub(crate) fn checking(&mut self) {
        self.m.online_phase = GamePhase::Disconnected;
        self.m.online_status = Some(said::CHECKING_LICHESS_FOR_AN_ONGOING_GAME);
        self.m.online_connection = Some(OnlineConnection {
            session: Number::from(self.m.state_epoch),
            account: self.m.online_account.clone(),
            game_id: self.m.online_id.clone(),
            lane: Lane::Game,
            phase: OnlinePhase::Checking,
            message: self.m.online_status.clone(),
            kind: None,
        });
        self.clock_pause();
    }

    pub fn reset_game(&mut self) {
        self.effect(Effect::ResetView);
        let m = &mut self.m;
        m.online_moves = Vec::new();
        m.online_result = None;
        m.opponent_gone = false;
        m.claim_at = None;
        m.draw_offer = Offer::None;
        m.takeback_offer = Offer::None;
        m.first_move_by = None;
        m.berserked = false;
        m.chat.clear();
        m.told.clock = None;
        m.told.timings += 1;
        m.told.reads = 0;
        m.told.ended_by = None;
        m.online_initial = 0.0;
        m.online_setup = Setup::standard();
        m.online_unsupported = String::new();
        m.online_speed = None;
        m.online_clock_config = None;
        m.online_days_per_turn = None;
        m.online_tournament = String::new();
        m.online_opponent_rating = None;
        m.online_rating = None;
    }

    pub fn finish(&mut self, winner: Option<Color>, reason: &Named<GameStatus>, notify: bool) {
        let previous = self.m.online_phase;
        self.m.online_phase = GamePhase::Finished;
        self.m.online_status = Some(outcome_line(winner, reason, self.m.online_color));
        let aborted = reason.known().is_some_and(GameStatus::aborted);
        self.m.told.ended_by = Some(reason.clone());
        self.m.online_result = Some(if winner.is_none() && aborted {
            GameResult::Unknown
        } else {
            GameResult::won_by(winner)
        });
        self.m.draw_offer = Offer::None;
        self.m.takeback_offer = Offer::None;
        self.m.claim_at = None;
        self.m.first_move_by = None;
        self.clock_pause();
        if previous == GamePhase::Playing && !self.m.online_id.is_empty() {
            let id = self.m.online_id.clone();
            self.effect(Effect::LoadChat { id });
        }
        if !self.m.online_id.is_empty() && !self.m.opponent_id.is_empty() {
            let account = if self.m.online_account.is_empty() {
                self.ctx.active_account.clone()
            } else {
                self.m.online_account.clone()
            };
            let config = self.m.online_clock_config.clone();
            let days = self.m.online_days_per_turn.unwrap_or(0.0);
            self.m.last_game = Some(FinishedGame {
                id: self.m.online_id.clone(),
                account,
                opponent: self.m.opponent_id.clone(),
                color: self.m.online_color,
                rated: self.m.online_game_rated,
                setup: self.m.online_setup.clone(),
                minutes: config
                    .as_ref()
                    .map(|c| js::max(1.0, js::round(c.initial / 60.0))),
                increment: config.as_ref().map(|c| c.increment),
                days: self
                    .m
                    .online_days_per_turn
                    .filter(|_| LICHESS_DAYS_PER_MOVE.contains(&days)),
            });
        }
        if notify && previous == GamePhase::Playing {
            let (title, body) =
                ending(winner, reason, self.m.online_color, &self.m.online_opponent);
            self.notify(NotificationKind::GameEvents, title, body);
        }
    }

    fn game_start(&mut self, game: &GameRef) {
        let game_id = game.game_id.as_deref();
        if game.correspondence() && game_id != Some(self.m.online_id.as_str()) {
            return;
        }
        let id = game_id.unwrap_or("").to_string();
        if self.m.shown_game != id {
            self.reset_game();
        }
        self.m.shown_game = id.clone();
        self.m.online_id = id;
        self.m.online_color = game.color.unwrap_or(Color::White);
        let opponent = game.opponent.clone().unwrap_or_default();
        self.m.online_opponent = opponent.username.map_or(said::OPPONENT, Said::data);
        self.m.online_game_rated = game.rated.unwrap_or(false);
        self.m.opponent_id = opponent.id.unwrap_or_default();
        self.m.online_phase = GamePhase::Playing;
        self.m.online_status = Some(said::GAME_IN_PROGRESS);
        if !game.correspondence() {
            let body =
                said::you_are_playing_as(&self.m.online_opponent, color::name(self.m.online_color));
            self.notify(NotificationKind::GameEvents, said::GAME_STARTED, body);
        }
        if let Some(failed) = self.m.told.failed.clone()
            && failed.game_id == self.m.online_id
        {
            self.read_connection(&failed);
        }
    }

    fn game_finish(&mut self, game: &GameRef) {
        if game.game_id.as_deref() != Some(self.m.online_id.as_str()) {
            return;
        }
        let reason = game
            .status
            .as_ref()
            .and_then(|status| status.name.clone())
            .unwrap_or_else(|| Named::from("finished"));
        self.finish(game.winner, &reason, true);
    }

    fn other_game(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| id != self.m.online_id)
    }

    fn opponent_gone(&mut self, event: &OpponentGone) {
        if self.other_game(event.id.as_deref()) {
            return;
        }
        if self.m.online_phase != GamePhase::Playing {
            return;
        }
        let gone = event.gone.unwrap_or(false);
        self.m.opponent_gone = gone;
        let claim = event
            .claim_win_in_seconds
            .filter(|_| gone)
            .map(|seconds| self.ctx.now + seconds * 1000.0);
        self.m.claim_at = claim;
        self.m.told.timings += 1;
        self.m.online_status = Some(if gone {
            said::OPPONENT_DISCONNECTED
        } else {
            said::GAME_IN_PROGRESS
        });
    }

    fn chat_line(&mut self, event: &ChatLine) {
        if self.other_game(event.id.as_deref()) {
            return;
        }
        if !self.ctx.chat_enabled {
            return;
        }
        let room = event.room.unwrap_or(ChatRoom::Player);
        let line = ChatEntry {
            user: event.username.clone(),
            text: event.text.clone(),
            room,
        };
        self.m.chat.line(line, self.ctx.now);
    }

    fn game_full(&mut self, full: &GameFull) {
        if !self.m.online_id.is_empty() && self.other_game(full.id.as_deref()) {
            return;
        }
        let previous = self.m.online_moves.len();
        self.read_full(full);
        let state = full.state.clone().unwrap_or_default();
        self.read_state(&state, previous, true);
    }

    fn game_state(&mut self, state: &GameState) {
        if !self.m.online_id.is_empty() && self.other_game(state.id.as_deref()) {
            return;
        }
        let previous = self.m.online_moves.len();
        self.read_state(state, previous, false);
    }

    fn read_state(&mut self, state: &GameState, previous: usize, full: bool) {
        self.m.online_moves = moves_of(state.moves.as_deref());
        if previous > 0 && self.m.online_moves.len() > previous {
            let replayed = self.m.replayed();
            let san = replayed.played.last().cloned();
            let opponent_moved = crate::rules::fen_turn(&replayed.setup.fen) == self.m.online_color;
            self.effect(Effect::Moved {
                san: san.clone(),
                opponent: opponent_moved,
            });
            if opponent_moved {
                let body = match &san {
                    Some(san) => said::san_your_move(san),
                    None => said::YOUR_MOVE_NOTICE,
                };
                let title = said::opponent_moved(&self.m.online_opponent);
                self.notify(NotificationKind::OpponentMove, title, body);
                self.m.takeback_offer = Offer::None;
            }
        }
        let white = self.m.online_color == Color::White;
        let their_draw = state.draw(!white);
        let my_draw = state.draw(white);
        if their_draw && self.m.draw_offer != Offer::Theirs && !full {
            let body = said::opponent_offers_a_draw(&self.m.online_opponent);
            self.notify(NotificationKind::GameEvents, said::DRAW_OFFERED, body);
        }
        self.m.draw_offer = if their_draw {
            Offer::Theirs
        } else if my_draw {
            Offer::Mine
        } else {
            Offer::None
        };
        self.m.takeback_offer = if state.takeback(!white) {
            Offer::Theirs
        } else if state.takeback(white) {
            Offer::Mine
        } else {
            Offer::None
        };
        self.m.first_move_by = state.expiration.as_ref().map(|expiration| {
            let wait = expiration.millis_to_move.unwrap_or(f64::NAN)
                - expiration.idle_millis.unwrap_or(f64::NAN);
            self.ctx.now + js::max(0.0, wait)
        });
        let running = state.running();
        let white_left = state.wtime.unwrap_or(0.0);
        let black_left = state.btime.unwrap_or(0.0);
        if !self.m.online_tournament.is_empty()
            && let Some(config) = self.m.online_clock_config.clone()
        {
            let half = config.initial * 500.0;
            let mine_left = if white { white_left } else { black_left };
            if self.m.own_moves() == 0 && mine_left <= half + 1000.0 && mine_left > 0.0 {
                self.m.berserked = true;
            }
        }
        let ticking = (running && self.m.online_moves.len() >= 2).then(|| self.m.turn());
        let initial = self.m.online_initial;
        self.clock_set(
            white_left,
            black_left,
            ticking,
            (initial != 0.0 && !initial.is_nan()).then_some(initial),
        );
        if running {
            self.m.online_phase = GamePhase::Playing;
            if !self.m.opponent_gone {
                self.m.online_status = Some(said::GAME_IN_PROGRESS);
            }
        } else if let Some(reason) = &state.status {
            self.finish(state.winner, reason, true);
        }
    }

    fn read_full(&mut self, event: &GameFull) {
        let id = event.id.clone().unwrap_or_default();
        if self.m.shown_game != id {
            self.reset_game();
            self.m.shown_game = id.clone();
        }
        self.effect(Effect::LoadChat { id: id.clone() });
        self.m.told.reads += 1;
        self.m.online_id = id;
        let clock = event.clock.clone().unwrap_or_default();
        self.m.online_clock_config = clock.initial.map(|initial| ClockConfig {
            initial: initial / 1000.0,
            increment: clock.increment.unwrap_or(0.0) / 1000.0,
        });
        self.m.online_initial = clock.initial.unwrap_or(0.0) / 1000.0;
        self.m.online_game_rated = event.rated.unwrap_or(false);
        self.m.online_speed = event
            .speed
            .clone()
            .filter(|speed| !speed.as_str().is_empty());
        self.m.online_days_per_turn = event.days_per_turn;
        self.m.online_tournament = event.tournament_id.clone().unwrap_or_default();
        let key = event
            .variant
            .as_ref()
            .and_then(|variant| variant.key.as_deref());
        let variant = Variant::from_lichess(key);
        self.m.online_unsupported = if variant.is_some() {
            String::new()
        } else {
            key.unwrap_or("unknown").to_string()
        };
        let variant = variant.unwrap_or_default();
        let fen = match event.initial_fen.as_deref() {
            None | Some("") | Some("startpos") => variant.default_fen(),
            Some(fen) => fen.to_string(),
        };
        self.m.online_setup = Setup { variant, fen };
        let ours = if self.m.online_account.is_empty() {
            self.ctx.active_account.clone()
        } else {
            self.m.online_account.clone()
        }
        .to_lowercase();
        let (white, black) = (
            event.white.clone().unwrap_or_default(),
            event.black.clone().unwrap_or_default(),
        );
        let is_ours = |player: &Player| {
            player
                .id
                .as_ref()
                .is_some_and(|id| id.to_lowercase() == ours)
        };
        if is_ours(&white) {
            self.m.online_color = Color::White;
        } else if is_ours(&black) {
            self.m.online_color = Color::Black;
        }
        let (own, opponent) = if self.m.online_color == Color::White {
            (white, black)
        } else {
            (black, white)
        };
        self.m.online_rating = own.rating;
        self.m.online_opponent = opponent.shown_name();
        self.m.online_opponent_rating = opponent.rating;
        self.m.opponent_id = opponent.id.unwrap_or_default();
    }
}

pub(crate) fn ending(
    winner: Option<Color>,
    reason: &Named<GameStatus>,
    ours: Color,
    opponent: &Said,
) -> (Said, Said) {
    let outcome = if *reason == GameStatus::Aborted {
        said::GAME_ABORTED
    } else if winner.is_none() {
        said::DRAW_RESULT
    } else if winner == Some(ours) {
        said::YOU_WON_NOTICE
    } else {
        said::YOU_LOST_NOTICE
    };
    let how = reason
        .known()
        .and_then(GameStatus::label)
        .unwrap_or_else(|| Said::data(reason.to_string()));
    (outcome, said::against_opponent_how(opponent, how))
}

pub(crate) fn outcome_line(winner: Option<Color>, reason: &Named<GameStatus>, ours: Color) -> Said {
    let reason = reason.known();
    if reason.is_some_and(GameStatus::aborted) {
        return said::GAME_ABORTED;
    }
    let decided = winner.is_some();
    let how = match reason {
        Some(GameStatus::Mate) if decided => "checkmate",
        Some(GameStatus::Resign) if decided => "resignation",
        Some(GameStatus::Timeout) if decided => "abandonment",
        Some(GameStatus::Cheat) if decided => "cheat",
        Some(GameStatus::VariantEnd) if decided => "variant",
        Some(GameStatus::Stalemate) if !decided => "stalemate",
        Some(GameStatus::Draw) if !decided => "agreement",
        Some(GameStatus::OutOfTime) => "time",
        _ => "none",
    };
    match winner {
        Some(side) if side == ours => said::you_won(how),
        Some(_) => said::you_lost(how),
        None if how == "none" => said::GAME_OVER,
        None => said::draw(how),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::connection::ConnectionEpoch;
    use super::super::model::{Ctx, Model, RequestGeneration};
    use super::*;

    fn event(value: serde_json::Value) -> ServerEvent {
        ServerEvent::read(&value)
    }

    #[test]
    fn a_game_told_again_as_it_stands_plays_no_move_and_alerts_nobody() {
        let ctx = Ctx::default();
        let full = event(json!({
            "type": "gameFull", "id": "AbCd1234", "rated": true,
            "variant": { "key": "standard", "name": "Standard" }, "speed": "rapid",
            "white": { "id": "alice", "name": "Alice", "rating": 1500 },
            "black": { "id": "bob", "name": "Bob", "rating": 1500 },
            "initialFen": "startpos", "clock": { "initial": 600000, "increment": 0 },
            "state": { "type": "gameState", "moves": "e2e4", "wtime": 600000, "btime": 600000,
                       "winc": 0, "binc": 0, "status": "started" },
        }));
        let moved = event(json!({
            "type": "gameState", "id": "AbCd1234", "moves": "e2e4 e7e5", "wtime": 600000,
            "btime": 598000, "winc": 0, "binc": 0, "status": "started",
        }));
        let mut model = Model::idle();
        model.online_account = "alice".into();
        model.event(&full, &ctx);
        model.event(&moved, &ctx);
        let before = model.clone();
        let mut again = full.clone();
        if let (ServerEvent::GameFull(again), ServerEvent::GameState(latest)) = (&mut again, &moved)
        {
            again.state = Some(latest.clone());
        }
        let effects = model.event(&again, &ctx).effects;
        assert_eq!(model.online_moves, before.online_moves);
        let mut told = model.facts(0.0);
        assert_eq!(told.reads, before.facts(0.0).reads + 1);
        told.reads -= 1;
        told.timing.sample -= 1;
        assert_eq!(told, before.facts(0.0));
        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, Effect::Moved { .. } | Effect::Notify { .. })),
            "{effects:?}"
        );
    }

    #[test]
    fn the_facts_say_whether_a_game_is_on_and_whose_move_it_is() {
        let mut model = Model::idle();
        model.online_id = "AbCd1234".into();
        model.online_phase = super::super::model::GamePhase::Playing;
        assert!(model.facts(0.0).live());
        assert!(model.facts(0.0).my_move());
        model.online_moves = vec!["e2e4".into()];
        assert!(model.facts(0.0).live());
        assert!(!model.facts(0.0).my_move());
        model.online_color = shakmaty::Color::Black;
        assert!(model.facts(0.0).my_move());
        model.online_days_per_turn = Some(3.0);
        assert!(!model.facts(0.0).live());
        assert!(model.facts(0.0).my_move());
        model.online_days_per_turn = None;
        model.online_phase = super::super::model::GamePhase::Disconnected;
        assert!(model.facts(0.0).live());
        assert!(!model.facts(0.0).my_move());
        model.online_id.clear();
        assert!(!model.facts(0.0).live());
    }

    #[test]
    fn whose_move_it_is_counts_from_the_games_own_start() {
        let mut model = Model::idle();
        model.online_id = "AbCd1234".into();
        model.online_phase = super::super::model::GamePhase::Playing;
        model.online_setup.fen = "4k3/8/8/8/8/8/8/4K3 b - - 0 1".into();
        model.online_color = shakmaty::Color::Black;
        assert!(model.facts(0.0).my_move());
        model.online_moves = vec!["e8d8".into()];
        assert!(!model.facts(0.0).my_move());
    }

    #[test]
    fn a_state_of_another_game_is_ignored() {
        let ctx = Ctx::default();
        let mut model = Model::idle();
        model.online_id = "AbCd1234".into();
        let mut run = Run::new(&mut model, &ctx);
        run.read_event(&event(
            json!({ "type": "gameState", "id": "Other123", "moves": "e2e4" }),
        ));
        assert!(run.m.online_moves.is_empty());
        run.read_event(&event(
            json!({ "type": "gameState", "id": "AbCd1234", "moves": "e2e4" }),
        ));
        assert_eq!(run.m.online_moves, ["e2e4"]);
    }

    #[test]
    fn a_halved_clock_before_the_first_move_is_a_berserk() {
        let berserked = |wtime: f64| {
            let ctx = Ctx::default();
            let mut model = Model::idle();
            model.online_id = "AbCd1234".into();
            model.online_tournament = "arena".into();
            model.online_clock_config = Some(ClockConfig {
                initial: 180.0,
                increment: 0.0,
            });
            let mut run = Run::new(&mut model, &ctx);
            run.read_event(&event(json!({
                "type": "gameState", "id": "AbCd1234", "moves": "",
                "wtime": wtime, "btime": 180_000, "status": "started",
            })));
            model.berserked
        };
        assert!(berserked(90_000.0));
        assert!(berserked(91_000.0));
        assert!(!berserked(91_001.0));
        assert!(!berserked(180_000.0));
    }

    #[test]
    fn a_failed_check_with_no_game_leaves_the_page_idle() {
        let ctx = Ctx::default();
        let failed = |game: &str| OnlineConnection {
            session: Number::from(0),
            account: "tester".into(),
            game_id: game.into(),
            lane: Lane::Game,
            phase: OnlinePhase::Disconnected,
            message: Some(Said::data("Unavailable")),
            kind: None,
        };
        for answered in [false, true] {
            let mut model = Model::idle();
            Run::new(&mut model, &ctx).checking();
            if answered {
                model.online_phase = GamePhase::Idle;
            }
            Run::new(&mut model, &ctx).read_connection(&failed(""));
            assert_eq!(model.online_phase, GamePhase::Idle, "answered: {answered}");
        }
        let mut model = Model::idle();
        Run::new(&mut model, &ctx).checking();
        Run::new(&mut model, &ctx).read_connection(&failed("AbCd1234"));
        assert_eq!(model.online_phase, GamePhase::Disconnected);
        assert_eq!(model.online_id, "AbCd1234");
        let mut model = Model::idle();
        model.online_phase = GamePhase::Seeking;
        Run::new(&mut model, &ctx).read_connection(&failed(""));
        assert_eq!(model.online_phase, GamePhase::Disconnected);
    }

    #[test]
    fn a_checks_late_report_leaves_a_seek_begun_after_its_answer() {
        let ctx = Ctx::default();
        let idle = |session: u64| OnlineConnection {
            session: Number::from(session),
            account: String::new(),
            game_id: String::new(),
            lane: Lane::Game,
            phase: OnlinePhase::Idle,
            message: None,
            kind: None,
        };
        let mut model = Model::idle();
        Run::new(&mut model, &ctx).checking();
        model.online_phase = GamePhase::Seeking;
        Run::new(&mut model, &ctx).read_connection(&idle(2));
        assert_eq!(model.online_phase, GamePhase::Seeking);
        Run::new(&mut model, &ctx).read_connection(&idle(3));
        assert_eq!(model.online_phase, GamePhase::Idle);
    }

    #[test]
    fn a_report_whose_session_is_not_an_epoch_is_ignored() {
        let ctx = Ctx::default();
        let report = |session: Number, phase: OnlinePhase| OnlineConnection {
            session,
            account: "tester".into(),
            game_id: "AbCd1234".into(),
            lane: Lane::Game,
            phase,
            message: None,
            kind: None,
        };
        let mut model = Model::idle();
        model.online_phase = GamePhase::Playing;
        model.online_id = "AbCd1234".into();
        model.state_epoch = ConnectionEpoch::At(2);
        for session in [
            Number::from_f64(2.5).unwrap(),
            Number::from(-3),
            Number::from_f64(1e300).unwrap(),
        ] {
            Run::new(&mut model, &ctx).read_connection(&report(session, OnlinePhase::Disconnected));
            assert_eq!(model.online_phase, GamePhase::Playing);
            assert_eq!(model.state_epoch, ConnectionEpoch::At(2));
        }
        Run::new(&mut model, &ctx)
            .read_connection(&report(Number::from(3), OnlinePhase::Disconnected));
        assert_eq!(model.online_phase, GamePhase::Disconnected);
        assert_eq!(model.state_epoch, ConnectionEpoch::At(3));
    }

    #[test]
    fn a_connection_epoch_keeps_its_wire_number() {
        for (wire, epoch) in [
            (json!(-1), ConnectionEpoch::Unknown),
            (json!(-1.0), ConnectionEpoch::Unknown),
            (json!(0), ConnectionEpoch::At(0)),
            (json!(3.0), ConnectionEpoch::At(3)),
        ] {
            let read: ConnectionEpoch = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(read, epoch, "{wire}");
        }
        assert_eq!(
            serde_json::to_value(ConnectionEpoch::Unknown).unwrap(),
            json!(-1.0)
        );
        assert_eq!(
            serde_json::to_value(ConnectionEpoch::At(7)).unwrap(),
            json!(7.0)
        );
        assert!(serde_json::from_value::<ConnectionEpoch>(json!(0.5)).is_err());
        assert!(ConnectionEpoch::Unknown < ConnectionEpoch::At(0));
    }

    #[test]
    fn a_request_generation_keeps_its_wire_number_and_refuses_others() {
        let read: RequestGeneration = serde_json::from_value(json!(3.0)).unwrap();
        assert_eq!(read, RequestGeneration::default().next().next().next());
        assert_eq!(serde_json::to_value(read.next()).unwrap(), json!(4.0));
        for refused in [json!(-1), json!(2.5), json!(null)] {
            assert!(
                serde_json::from_value::<RequestGeneration>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }
}
