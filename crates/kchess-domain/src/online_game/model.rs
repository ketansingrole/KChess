use serde::{Deserialize, Serialize};

use crate::named::Named;
use crate::perf::Speed;
use crate::records::challenge::OnlineOptions;
use crate::said::Said;
use crate::variant::Variant;

use serde_json::Number;

use super::connection::{ConnectionEpoch, OnlineConnection, Whole, whole, wire_count};
use crate::color::{self, Color};
use crate::misc::constants::NotificationKind;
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
    pub online_unsupported: String,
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
    pub chat: Vec<ChatEntry>,
    #[serde(skip)]
    pub chat_heard: ChatHeard,
    #[serde(skip)]
    pub chat_ahead: Vec<ChatEntry>,
    pub last_game: Option<FinishedGame>,
    #[schemars(with = "i64")]
    pub state_epoch: ConnectionEpoch,
    pub shown_game: String,
    #[schemars(with = "f64")]
    pub generation: RequestGeneration,
    #[serde(skip)]
    pub checking: bool,
    #[serde(skip)]
    pub opening: Option<Left>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameFacts {
    pub phase: GamePhase,
    pub id: String,
    pub account: String,
    pub setup: Setup,
    pub moves: Vec<String>,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub color: Color,
    #[serde(deserialize_with = "crate::said::or_text")]
    pub opponent: Said,
    #[serde(default, with = "crate::result::empty_as_none")]
    #[schemars(with = "String")]
    pub result: Option<GameResult>,
    pub rated: bool,
    pub opponent_gone: bool,
    pub draw_offer: Offer,
    pub takeback_offer: Offer,
    pub correspondence: bool,
}

impl GameFacts {
    pub fn live(&self) -> bool {
        let on = match self.phase {
            GamePhase::Playing => true,
            GamePhase::Disconnected => !self.id.is_empty(),
            _ => false,
        };
        on && !self.correspondence
    }

    pub fn my_move(&self) -> bool {
        self.phase == GamePhase::Playing && self.to_move() == self.color
    }

    fn to_move(&self) -> Color {
        crate::replay::replay_setup(self.setup.variant, &self.setup.fen, &self.moves)
            .and_then(|replay| crate::rules::setup_start(self.setup.variant, &replay.fen))
            .map_or(Color::White, |position| shakmaty::Position::turn(&position))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChatEntry {
    pub user: Option<String>,
    pub text: Option<String>,
    pub room: ChatRoom,
}

impl ChatEntry {
    pub fn players(&self) -> bool {
        self.room == ChatRoom::Player
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatHeard {
    pub players: u64,
    pub spectators: u64,
    pub last: [Option<ChatEntry>; 2],
}

impl ChatHeard {
    pub(crate) fn of(&self, room: ChatRoom) -> u64 {
        match room {
            ChatRoom::Player => self.players,
            ChatRoom::Spectator => self.spectators,
        }
    }

    pub(crate) fn last(&self, room: ChatRoom) -> Option<&ChatEntry> {
        self.last[usize::from(room == ChatRoom::Spectator)].as_ref()
    }

    pub(crate) fn heard(&mut self, line: &ChatEntry, added: bool) {
        if added {
            match line.room {
                ChatRoom::Player => self.players += 1,
                ChatRoom::Spectator => self.spectators += 1,
            }
        }
        self.last[usize::from(line.room == ChatRoom::Spectator)] = Some(line.clone());
    }
}

#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ctx {
    pub now: f64,
    pub active_account: String,
    pub chat_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "effect", rename_all = "camelCase")]
pub enum Effect {
    Warn {
        message: &'static str,
    },
    Notify {
        kind: NotificationKind,
        title: Said,
        body: Said,
    },
    Moved {
        san: Option<String>,
    },
    ResetView,
    ConnectionChanged,
    MoveAcknowledged {
        ms: f64,
    },
    Failed,
    ClockPause,
    ClockSet {
        white: f64,
        black: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        ticking: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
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
    OnlineChat { id: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Left {
    pub id: String,
    pub account: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Number", into = "Number")]
pub struct RequestGeneration(u64);

impl RequestGeneration {
    pub fn next(self) -> RequestGeneration {
        RequestGeneration(self.0.saturating_add(1))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NotAGeneration(pub Number);

impl std::fmt::Display for NotAGeneration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not a request generation", self.0)
    }
}

impl std::error::Error for NotAGeneration {}

impl TryFrom<Number> for RequestGeneration {
    type Error = NotAGeneration;

    fn try_from(number: Number) -> Result<Self, NotAGeneration> {
        match whole(&number) {
            Some(Whole::Count(count)) => Ok(RequestGeneration(count)),
            _ => Err(NotAGeneration(number)),
        }
    }
}

impl From<RequestGeneration> for Number {
    fn from(generation: RequestGeneration) -> Number {
        wire_count(generation.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Pending {
    Start {
        #[schemars(with = "f64")]
        generation: RequestGeneration,
        correspondence: bool,
        previous: GamePhase,
        #[serde(skip_serializing_if = "Option::is_none")]
        left: Option<Left>,
    },
    Stop,
    Reconnect {
        #[schemars(with = "f64")]
        generation: RequestGeneration,
    },
    Open {
        #[schemars(with = "f64")]
        generation: RequestGeneration,
        account: String,
        id: String,
    },
    Move {
        #[schemars(with = "f64")]
        generation: RequestGeneration,
        id: String,
        #[schemars(with = "i64")]
        epoch: ConnectionEpoch,
        sent: f64,
    },
    Action {
        #[schemars(with = "f64")]
        generation: RequestGeneration,
        id: String,
        #[schemars(with = "i64")]
        epoch: ConnectionEpoch,
        action: OnlineAction,
    },
    Chat {
        id: String,
        #[serde(skip)]
        heard: ChatHeard,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    Start(OnlineOptions),
    Stop,
    Reconnect,
    Open { account: String, id: String },
    Move(String),
    Action(OnlineAction),
    Chat(String),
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

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Failed,
    Done,
    Started { challenge: bool },
    Resumed(Option<Resumed>),
    Chat(Vec<ChatEntry>),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct Resumed {
    pub id: String,
    pub account: String,
}

#[derive(Debug, Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub effects: Vec<Effect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ret: Option<bool>,
    #[serde(skip)]
    pub call: Option<Call>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    pub rethrow: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub position: Setup,
    pub history: Vec<String>,
    pub own_moves: usize,
    pub correspondence: bool,
    pub rematch: Option<Rematch>,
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

pub struct Run<'a> {
    pub m: &'a mut Model,
    pub fx: Vec<Effect>,
    pub ctx: &'a Ctx,
}

impl<'a> Run<'a> {
    pub fn new(m: &'a mut Model, ctx: &'a Ctx) -> Run<'a> {
        Run {
            m,
            fx: Vec::new(),
            ctx,
        }
    }

    pub(crate) fn effect(&mut self, effect: Effect) {
        self.fx.push(effect);
    }

    pub(crate) fn warn(&mut self, message: &'static str) {
        self.fx.push(Effect::Warn { message });
    }

    pub(crate) fn notify(&mut self, kind: NotificationKind, title: Said, body: Said) {
        self.fx.push(Effect::Notify { kind, title, body });
    }

    pub(crate) fn clock_pause(&mut self) {
        self.fx.push(Effect::ClockPause);
    }

    pub(crate) fn next_generation(&mut self) -> RequestGeneration {
        self.m.generation = self.m.generation.next();
        self.m.generation
    }

    pub fn done(self) -> Outcome {
        Outcome {
            effects: self.fx,
            ..Outcome::default()
        }
    }

    pub(crate) fn answer(self, ret: bool) -> Outcome {
        Outcome {
            ret: Some(ret),
            ..self.done()
        }
    }

    pub(crate) fn call(self, call: Call, pending: Pending) -> Outcome {
        Outcome {
            call: Some(call),
            pending: Some(pending),
            ..self.done()
        }
    }

    pub(crate) fn rethrow(self) -> Outcome {
        Outcome {
            rethrow: true,
            ..self.done()
        }
    }
}

impl Model {
    pub(crate) fn replayed(&self) -> Replayed {
        let setup = &self.online_setup;
        match replay_setup(setup.variant, &setup.fen, &self.online_moves) {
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

    pub(crate) fn turn(&self) -> Color {
        let setup = &self.online_setup;
        match crate::replay::replay_setup_turn(setup.variant, &setup.fen, &self.online_moves) {
            None => crate::rules::fen_turn(&Setup::standard().fen),
            Some((0, _)) => crate::rules::fen_turn(&setup.fen),
            Some((_, turn)) => turn,
        }
    }

    pub fn own_moves(&self) -> usize {
        let white_first = crate::rules::fen_turn(&self.online_setup.fen).is_white();
        let mine = usize::from(self.online_color == Color::Black);
        self.online_moves
            .iter()
            .enumerate()
            .filter(|(i, _)| (if white_first { i % 2 } else { (i + 1) % 2 }) == mine)
            .count()
    }

    pub fn correspondence(&self) -> bool {
        self.online_speed
            .as_ref()
            .is_some_and(|speed| *speed == Speed::Correspondence)
            || self.online_days_per_turn.is_some()
    }

    pub(crate) fn rematch(&self) -> Option<Rematch> {
        let game = self.last_game.as_ref()?;
        let variant = (!game.setup.variant.is_standard()).then_some(game.setup.variant);
        Some(Rematch {
            target: game.opponent.clone(),
            account: game.account.clone(),
            color: !game.color,
            rated: game.rated,
            minutes: game.minutes,
            increment: game.increment,
            days: game.days,
            variant,
            fen: (variant.is_none() && game.setup.fen != INITIAL_FEN)
                .then(|| game.setup.fen.clone()),
        })
    }

    pub fn facts(&self) -> GameFacts {
        GameFacts {
            phase: self.online_phase,
            id: self.online_id.clone(),
            account: self.online_account.clone(),
            setup: self.online_setup.clone(),
            moves: self.online_moves.clone(),
            color: self.online_color,
            opponent: self.online_opponent.clone(),
            result: self.online_result,
            rated: self.online_game_rated,
            opponent_gone: self.opponent_gone,
            draw_offer: self.draw_offer,
            takeback_offer: self.takeback_offer,
            correspondence: self.correspondence(),
        }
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
            online_unsupported: String::new(),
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
            chat: Vec::new(),
            chat_heard: ChatHeard::default(),
            chat_ahead: Vec::new(),
            last_game: None,
            state_epoch: ConnectionEpoch::Unknown,
            shown_game: String::new(),
            generation: RequestGeneration::default(),
            checking: false,
            opening: None,
        }
    }
}
