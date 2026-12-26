use serde::{Deserialize, Serialize};

use crate::named::Named;
use crate::perf::Speed;
use crate::records::challenge::OnlineOptions;
use crate::said::Said;
use crate::variant::Variant;

use super::connection::{ConnectionEpoch, OnlineConnection};
pub use super::facts::{ClockReading, GameFacts, Timing};
use crate::color::{self, Color};
use crate::misc::constants::{ErrorKind, NotificationKind};
use crate::records::games::GameStatus;
use crate::replay::replay_setup;
use crate::result::GameResult;
use crate::rules::INITIAL_FEN;
pub(crate) use crate::variant::Setup;

crate::union!(
    GamePhase {
        Idle = "idle",
        Seeking = "seeking",
        Playing = "playing",
        Finished = "finished",
        Disconnected = "disconnected",
    }
);

crate::union!(
    Offer {
        None = "none",
        Mine = "mine",
        Theirs = "theirs",
    }
);

crate::wire_enum!(
    ChatRoom, CHAT_ROOMS refused crate::said::CHECK_INVALID_CHAT_ROOM {
        Player = "player",
        Spectator = "spectator",
    }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ClockConfig {
    pub initial: f64,
    pub increment: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FinishedGame {
    pub id: String,
    pub account: String,
    pub opponent: String,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub color: Color,
    pub rated: bool,
    pub setup: Setup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub increment: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<f64>,
}

impl FinishedGame {
    pub fn rematch(&self) -> Rematch {
        let variant = (!self.setup.variant.is_standard()).then_some(self.setup.variant);
        Rematch {
            target: self.opponent.clone(),
            account: self.account.clone(),
            color: !self.color,
            rated: self.rated,
            minutes: self.minutes,
            increment: self.increment,
            days: self.days,
            variant,
            fen: (variant.is_none() && self.setup.fen != INITIAL_FEN)
                .then(|| self.setup.fen.clone()),
        }
    }
}

pub(crate) fn own_moves(setup: &Setup, moves: &[String], color: Color) -> usize {
    let white_first = crate::rules::fen_turn(&setup.fen).is_white();
    let mine = usize::from(color == Color::Black);
    moves
        .iter()
        .enumerate()
        .filter(|(i, _)| (if white_first { i % 2 } else { (i + 1) % 2 }) == mine)
        .count()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub online_phase: GamePhase,
    pub online_id: String,
    pub online_account: String,
    pub online_connection: Option<OnlineConnection>,
    pub online_moves: Vec<String>,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub online_color: Color,
    #[serde(deserialize_with = "crate::said::or_text")]
    pub online_opponent: Said,
    pub online_opponent_rating: Option<f64>,
    #[serde(default)]
    pub online_rating: Option<f64>,
    pub online_status: Option<crate::said::Said>,
    #[serde(default, with = "crate::result::empty_as_none")]
    #[schemars(with = "String")]
    pub online_result: Option<GameResult>,
    pub online_initial: f64,
    pub online_game_rated: bool,
    pub online_setup: Setup,
    #[serde(with = "crate::named::empty_as_none")]
    #[schemars(with = "String")]
    pub online_speed: Option<Named<Speed>>,
    pub online_clock_config: Option<ClockConfig>,
    pub online_days_per_turn: Option<f64>,
    pub online_tournament: String,
    pub opponent_id: String,
    pub opponent_gone: bool,
    pub claim_at: Option<f64>,
    pub draw_offer: Offer,
    pub takeback_offer: Offer,
    pub first_move_by: Option<f64>,
    pub berserked: bool,
    pub last_game: Option<FinishedGame>,
    #[schemars(with = "i64")]
    pub state_epoch: ConnectionEpoch,
    pub shown_game: String,
    #[serde(skip)]
    pub checking: bool,
    #[serde(skip)]
    pub(crate) told: Told,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Told {
    pub clock: Option<ClockSample>,
    pub timings: u64,
    pub reads: u64,
    pub ended_by: Option<Named<GameStatus>>,
    pub failed: Option<OnlineConnection>,
    pub failure: Option<ErrorKind>,
    pub lost_game: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClockSample {
    pub white: f64,
    pub black: f64,
    pub ticking: Option<Color>,
    pub initial_seconds: Option<f64>,
    pub at: f64,
}

impl ClockSample {
    pub(crate) fn read(&self, now: f64) -> ClockReading {
        let left = |color: Color, left: f64| {
            let elapsed = if self.ticking == Some(color) {
                (now - self.at).max(0.0)
            } else {
                0.0
            };
            (left - elapsed).max(0.0)
        };
        ClockReading {
            white: left(Color::White, self.white),
            black: left(Color::Black, self.black),
            ticking: self.ticking,
            initial_seconds: self.initial_seconds,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ctx {
    pub now: f64,
    pub active_account: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Notify {
        kind: NotificationKind,
        title: Said,
        body: Said,
    },
    Moved {
        san: Option<String>,
        opponent: bool,
    },
    ResetView,
    Started,
    Ended,
    ConnectionChanged,
    ClockPause,
    ClockSet {
        white: f64,
        black: f64,
        ticking: Option<&'static str>,
        initial_seconds: Option<f64>,
    },
    LoadChat {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    StartOnline(OnlineOptions),
    CancelOnline,
    ResumeOnline,
    OpenGame { account: String, id: String },
    PlayOnline { id: String, uci: String, after: u32 },
    OnlineAction { id: String, action: OnlineAction },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    pub id: String,
    pub account: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Start(OnlineOptions),
    Stop,
    Reconnect,
    Open { account: String, id: String },
    Move(String),
    Action(OnlineAction),
}

crate::wire_enum!(#[doc = "An action the player can take in an online game, such as resigning, aborting, offering or declining a takeback or draw, claiming a result, going berserk, or giving the opponent 15 seconds."] OnlineAction, ONLINE_ACTIONS refused crate::said::CHECK_INVALID_GAME_ACTION {
    Resign = "resign",
    Abort = "abort",
    Takeback = "takeback",
    DeclineTakeback = "declineTakeback",
    OfferDraw = "offerDraw",
    AcceptDraw = "acceptDraw",
    DeclineDraw = "declineDraw",
    ClaimVictory = "claimVictory",
    ClaimDraw = "claimDraw",
    Berserk = "berserk",
    AddTime = "addTime",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct Resumed {
    pub id: String,
    pub account: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Rematch {
    pub target: String,
    pub account: String,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub color: Color,
    pub rated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub increment: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
}

pub(crate) struct Replayed {
    pub setup: Setup,
    pub played: Vec<String>,
}

impl Replayed {
    pub(crate) fn of(setup: &Setup, moves: &[String]) -> Replayed {
        match replay_setup(setup.variant, &setup.fen, moves) {
            None => Replayed {
                setup: Setup::standard(),
                played: Vec::new(),
            },
            Some(replay) => {
                let fen = if replay.played.is_empty() {
                    setup.fen.clone()
                } else {
                    replay.fen
                };
                Replayed {
                    setup: Setup {
                        variant: setup.variant,
                        fen,
                    },
                    played: replay.played.into_iter().map(|m| m.san).collect(),
                }
            }
        }
    }
}

pub struct Run<'a> {
    pub m: &'a mut Model,
    pub ctx: &'a Ctx,
}

impl<'a> Run<'a> {
    pub fn new(m: &'a mut Model, ctx: &'a Ctx) -> Run<'a> {
        Run { m, ctx }
    }

    pub(crate) fn clock_pause(&mut self) {
        let now = self.ctx.now;
        let told = &mut self.m.told;
        if let Some(clock) = &mut told.clock {
            let read = clock.read(now);
            *clock = ClockSample {
                white: read.white,
                black: read.black,
                ticking: None,
                initial_seconds: read.initial_seconds,
                at: now,
            };
        }
        told.timings += 1;
    }

    pub(crate) fn clock_set(
        &mut self,
        white: f64,
        black: f64,
        ticking: Option<Color>,
        initial_seconds: Option<f64>,
    ) {
        self.m.told.clock = Some(ClockSample {
            white,
            black,
            ticking,
            initial_seconds,
            at: self.ctx.now,
        });
        self.m.told.timings += 1;
    }
}

impl Model {
    pub(crate) fn turn(&self) -> Color {
        let setup = &self.online_setup;
        match crate::replay::replay_setup_turn(setup.variant, &setup.fen, &self.online_moves) {
            None => crate::rules::fen_turn(&Setup::standard().fen),
            Some((0, _)) => crate::rules::fen_turn(&setup.fen),
            Some((_, turn)) => turn,
        }
    }

    pub fn own_moves(&self) -> usize {
        own_moves(&self.online_setup, &self.online_moves, self.online_color)
    }

    pub fn correspondence(&self) -> bool {
        self.online_speed
            .as_ref()
            .is_some_and(|speed| *speed == Speed::Correspondence)
            || self.online_days_per_turn.is_some()
    }

    pub fn starting() -> Model {
        Model {
            checking: true,
            ..Model::idle()
        }
    }

    pub fn idle() -> Model {
        Model {
            online_phase: GamePhase::Idle,
            online_id: String::new(),
            online_account: String::new(),
            online_connection: None,
            online_moves: Vec::new(),
            online_color: Color::White,
            online_opponent: crate::said::OPPONENT,
            online_opponent_rating: None,
            online_rating: None,
            online_status: None,
            online_result: None,
            online_initial: 0.0,
            online_game_rated: false,
            online_setup: Setup::standard(),
            online_speed: None,
            online_clock_config: None,
            online_days_per_turn: None,
            online_tournament: String::new(),
            opponent_id: String::new(),
            opponent_gone: false,
            claim_at: None,
            draw_offer: Offer::None,
            takeback_offer: Offer::None,
            first_move_by: None,
            berserked: false,
            last_game: None,
            state_epoch: ConnectionEpoch::Unknown,
            shown_game: String::new(),
            checking: false,
            told: Told::default(),
        }
    }
}
