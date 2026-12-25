use serde::{Deserialize, Serialize};

use super::connection::OnlineConnection;
use super::events::ending;
use super::model::{
    ClockConfig, Effect, FinishedGame, GamePhase, Model, Offer, Rematch, Replayed, Setup, own_moves,
};
use crate::color::{self, Color};
use crate::misc::constants::{ErrorKind, NotificationKind};
use crate::named::Named;
use crate::records::games::GameStatus;
use crate::result::GameResult;
use crate::said::{self, Said};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClockReading {
    pub white: f64,
    pub black: f64,
    #[serde(default, with = "color::option_by_name")]
    #[schemars(with = "Option<color::ColorName>")]
    pub ticking: Option<Color>,
    #[serde(default)]
    pub initial_seconds: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    pub sample: u64,
    #[serde(default)]
    pub clock: Option<ClockReading>,
    #[serde(default)]
    pub first_move_in: Option<f64>,
    #[serde(default)]
    pub claim_in: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameFacts {
    pub phase: GamePhase,
    pub checking: bool,
    #[serde(default)]
    pub status: Option<Said>,
    #[serde(default)]
    pub connection: Option<OnlineConnection>,
    #[serde(default)]
    pub failure: Option<ErrorKind>,
    pub lost: bool,
    pub id: String,
    pub shown: String,
    pub reads: u64,
    pub account: String,
    pub setup: Setup,
    pub moves: Vec<String>,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub color: Color,
    #[serde(deserialize_with = "crate::said::or_text")]
    pub opponent: Said,
    pub opponent_id: String,
    #[serde(default)]
    pub opponent_rating: Option<f64>,
    #[serde(default)]
    pub rating: Option<f64>,
    #[serde(default, with = "crate::result::empty_as_none")]
    #[schemars(with = "String")]
    pub result: Option<GameResult>,
    #[serde(default)]
    pub ended_by: Option<Named<GameStatus>>,
    pub rated: bool,
    pub opponent_gone: bool,
    pub draw_offer: Offer,
    pub takeback_offer: Offer,
    pub correspondence: bool,
    #[serde(default)]
    pub clock_config: Option<ClockConfig>,
    pub tournament: String,
    pub berserked: bool,
    #[serde(default)]
    pub last_game: Option<FinishedGame>,
    pub timing: Timing,
}

impl GameFacts {
    pub fn starting() -> GameFacts {
        Model::starting().facts(0.0)
    }

    pub fn live(&self) -> bool {
        self.in_progress() && !self.correspondence
    }

    pub fn in_progress(&self) -> bool {
        match self.phase {
            GamePhase::Playing => true,
            GamePhase::Disconnected => !self.id.is_empty(),
            _ => false,
        }
    }

    pub fn my_move(&self) -> bool {
        self.phase == GamePhase::Playing && self.to_move() == self.color
    }

    pub fn own_moves(&self) -> usize {
        own_moves(&self.setup, &self.moves, self.color)
    }

    pub fn rematch(&self) -> Option<Rematch> {
        self.last_game.as_ref().map(FinishedGame::rematch)
    }

    pub fn may_start(&self) -> bool {
        match self.phase {
            GamePhase::Seeking => false,
            GamePhase::Playing => self.correspondence,
            GamePhase::Disconnected => {
                self.id.is_empty()
                    && !self
                        .connection
                        .as_ref()
                        .is_some_and(OnlineConnection::checking)
            }
            GamePhase::Idle | GamePhase::Finished => true,
        }
    }

    pub fn until_read(self, known: &GameFacts) -> GameFacts {
        if self.reads > 0 || known.reads == 0 || self.id.is_empty() || self.id != known.id {
            return self;
        }
        GameFacts {
            phase: self.phase,
            checking: self.checking,
            status: self.status,
            connection: self.connection,
            failure: self.failure,
            lost: self.lost,
            account: self.account,
            result: self.result.or(known.result),
            ended_by: self.ended_by.or_else(|| known.ended_by.clone()),
            ..known.clone()
        }
    }

    pub fn changes_since(&self, before: &GameFacts) -> Vec<Effect> {
        let mut effects = Vec::new();
        let same = self.shown == before.shown;
        if !same && !self.shown.is_empty() {
            effects.push(Effect::ResetView);
            if self.phase == GamePhase::Playing && !self.correspondence {
                effects.push(Effect::Started);
                effects.push(Effect::Notify {
                    kind: NotificationKind::GameEvents,
                    title: said::GAME_STARTED,
                    body: said::you_are_playing_as(&self.opponent, color::name(self.color)),
                });
            }
        }
        if epoch(self) != epoch(before) {
            effects.push(Effect::ConnectionChanged);
        }
        let read = self.reads > 0 && (!same || self.reads != before.reads);
        let ended = same && before.in_progress() && self.phase == GamePhase::Finished;
        if read || ended {
            effects.push(Effect::LoadChat {
                id: self.id.clone(),
            });
        }
        let announced = ended && before.result.is_none() && self.shown == self.id;
        if announced {
            effects.push(Effect::Ended);
        }
        if same {
            self.played_since(before, &mut effects);
        }
        if !same || self.timing.sample != before.timing.sample {
            effects.push(match &self.timing.clock {
                Some(clock) => Effect::ClockSet {
                    white: clock.white,
                    black: clock.black,
                    ticking: clock.ticking.map(color::name),
                    initial_seconds: clock.initial_seconds,
                },
                None => Effect::ClockPause,
            });
        }
        if announced && let Some(reason) = &self.ended_by {
            let winner = self.result.and_then(GameResult::winner);
            let (title, body) = ending(winner, reason, self.color, &self.opponent);
            effects.push(Effect::Notify {
                kind: NotificationKind::GameEvents,
                title,
                body,
            });
        }
        effects
    }

    fn played_since(&self, before: &GameFacts, effects: &mut Vec<Effect>) {
        if !before.moves.is_empty() && self.moves.len() > before.moves.len() {
            let replayed = Replayed::of(&self.setup, &self.moves);
            let san = replayed.played.last().cloned();
            let opponent = crate::rules::fen_turn(&replayed.setup.fen) == self.color;
            effects.push(Effect::Moved {
                san: san.clone(),
                opponent,
            });
            if opponent {
                effects.push(Effect::Notify {
                    kind: NotificationKind::OpponentMove,
                    title: said::opponent_moved(&self.opponent),
                    body: match &san {
                        Some(san) => said::san_your_move(san),
                        None => said::YOUR_MOVE_NOTICE,
                    },
                });
            }
        }
        if before.reads > 0
            && before.draw_offer != Offer::Theirs
            && self.draw_offer == Offer::Theirs
        {
            effects.push(Effect::Notify {
                kind: NotificationKind::GameEvents,
                title: said::DRAW_OFFERED,
                body: said::opponent_offers_a_draw(&self.opponent),
            });
        }
    }

    fn to_move(&self) -> Color {
        crate::replay::replay_setup(self.setup.variant, &self.setup.fen, &self.moves)
            .and_then(|replay| crate::rules::setup_start(self.setup.variant, &replay.fen))
            .map_or(Color::White, |position| shakmaty::Position::turn(&position))
    }
}

fn epoch(facts: &GameFacts) -> Option<&serde_json::Number> {
    facts
        .connection
        .as_ref()
        .map(|connection| &connection.session)
}

impl Model {
    pub fn facts(&self, now: f64) -> GameFacts {
        let until = |at: Option<f64>| at.map(|at| (at - now).max(0.0));
        GameFacts {
            phase: self.online_phase,
            checking: self.checking,
            status: self.online_status.clone(),
            connection: self.online_connection.clone(),
            failure: self.told.failure,
            lost: !self.online_id.is_empty() && self.told.lost_game == self.online_id,
            id: self.online_id.clone(),
            shown: self.shown_game.clone(),
            reads: self.told.reads,
            account: self.online_account.clone(),
            setup: self.online_setup.clone(),
            moves: self.online_moves.clone(),
            color: self.online_color,
            opponent: self.online_opponent.clone(),
            opponent_id: self.opponent_id.clone(),
            opponent_rating: self.online_opponent_rating,
            rating: self.online_rating,
            result: self.online_result,
            ended_by: self.told.ended_by.clone(),
            rated: self.online_game_rated,
            opponent_gone: self.opponent_gone,
            draw_offer: self.draw_offer,
            takeback_offer: self.takeback_offer,
            correspondence: self.correspondence(),
            clock_config: self.online_clock_config.clone(),
            tournament: self.online_tournament.clone(),
            berserked: self.berserked,
            last_game: self.last_game.clone(),
            timing: Timing {
                sample: self.told.timings,
                clock: self.told.clock.as_ref().map(|clock| clock.read(now)),
                first_move_in: until(self.first_move_by),
                claim_in: until(self.claim_at),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Watched {
    facts: GameFacts,
    awaiting: bool,
    cut_off: bool,
    joined: bool,
}

impl Watched {
    pub fn starting() -> Watched {
        Watched {
            facts: GameFacts::starting(),
            awaiting: true,
            cut_off: false,
            joined: false,
        }
    }

    pub fn facts(&self) -> &GameFacts {
        &self.facts
    }

    pub fn checking(&self) -> bool {
        self.awaiting || self.facts.checking
    }

    pub fn asked(&mut self) {
        self.awaiting = true;
    }

    pub fn answered(&mut self) {
        self.awaiting = false;
    }

    pub fn cut_off(&mut self) {
        self.cut_off = true;
        self.awaiting = true;
        let facts = &mut self.facts;
        facts.timing.sample = u64::MAX;
        if facts.reads > 0 {
            facts.reads = u64::MAX;
        }
        if matches!(facts.phase, GamePhase::Playing | GamePhase::Seeking) {
            facts.phase = GamePhase::Disconnected;
            facts.status = Some(said::CHECKING_LICHESS_FOR_AN_ONGOING_GAME);
        }
    }

    pub fn dismissed(&mut self) {
        if self.facts.phase == GamePhase::Finished {
            self.facts.phase = GamePhase::Idle;
        }
    }

    pub fn told(&mut self, facts: GameFacts) -> Vec<Effect> {
        if self.cut_off && self.awaiting && facts.id.is_empty() && self.facts.in_progress() {
            return Vec::new();
        }
        self.cut_off = false;
        let joining = !std::mem::replace(&mut self.joined, true);
        let without_a_game = match facts.phase {
            GamePhase::Idle => true,
            GamePhase::Disconnected => facts.id.is_empty(),
            _ => false,
        };
        if self.facts.phase == GamePhase::Finished && without_a_game {
            self.facts.checking = facts.checking;
            self.facts.connection = facts.connection;
            self.facts.failure = facts.failure;
            return Vec::new();
        }
        let facts = facts.until_read(&self.facts);
        let mut effects = facts.changes_since(&self.facts);
        if joining {
            effects.retain(|effect| !matches!(effect, Effect::Started | Effect::Notify { .. }));
        }
        self.facts = facts;
        effects
    }
}

#[cfg(test)]
mod tests;
