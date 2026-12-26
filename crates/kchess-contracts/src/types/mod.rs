use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use crate::{Perf, Variant};
use kchess_domain::color::Color;

use kchess_domain::{union, wire_enum};

pub use kchess_domain::color::ColorName;
pub use kchess_domain::games::session::{
    AnalysisSession, ComputerSession, LocalSession, SessionDocument, Sessions,
};
pub use kchess_domain::js::number as js_number;
pub use kchess_domain::keyed::Keyed;
pub use kchess_domain::library::{Drill, PlayedGame, Study, StudyChapter, StudyCloud};
pub use kchess_domain::misc::constants::{
    APPEARANCES, Appearance, ENGINE_LEVELS, EngineLevel, HistoryKind, NotificationKind,
    SESSION_KINDS, SessionKind, TournamentSystem,
};
pub use kchess_domain::misc::documents::JoinedTournament;
pub use kchess_domain::named::Named;
pub use kchess_domain::online_game::connection::{Lane, OnlineConnection, OnlinePhase};
pub use kchess_domain::online_game::model::{
    CHAT_ROOMS, ChatRoom, GameFacts, ONLINE_ACTIONS, OnlineAction, Resumed,
};
pub use kchess_domain::records::challenge::{
    CHALLENGE_COLORS, ChallengeColor, ChallengeDirection, ChallengeInfo, OnlineOptions, PlayerRef,
    TimeControl as ChallengeTimeControl,
};
pub use kchess_domain::records::games::GameStatus;
pub use kchess_domain::records::ratings::RatingSeries;
pub use kchess_domain::records::review::{
    Judgment, ReviewAccuracy, ReviewEval, ReviewSide, ReviewSource, ReviewSummary, StoredReview,
};
pub use kchess_domain::result::GameResult;
pub use kchess_domain::tactics::MissedTactic;
pub use kchess_domain::trainer::puzzle_progress::PuzzleAttemptOutcome;
pub use kchess_domain::training::endgames::{EndgameGoal, SlippedTo};
pub use kchess_domain::training::puzzle::{
    PUZZLE_DIFFICULTIES, PUZZLE_TRAIN_MODES, Puzzle, PuzzleColor, PuzzleDifficulty, PuzzleTrainMode,
};
pub use kchess_domain::training::repetition::{RepertoireMisses, RepertoireSchedule};

mod accounts;
mod ai;
mod broadcasts;
mod engine;
mod gamedb;
mod games;
mod human_model;
mod insights;
mod jobs;
mod library;
mod lookups;
mod notifications;
mod online;
mod players;
mod puzzles;
mod review;
mod runs;
mod settings;
mod studies;
mod tablebase;
mod teams;
mod tournaments;
#[expect(
    clippy::disallowed_types,
    reason = "serde plumbing: reads stored preferences by their stored names, old ones too"
)]
mod view_preferences;
mod voice;
mod watch;

pub use accounts::*;
pub use ai::*;
pub use broadcasts::*;
pub use engine::*;
pub use gamedb::*;
pub use games::*;
pub use human_model::*;
pub use insights::*;
pub use jobs::*;
pub use library::*;
pub use lookups::*;
pub use notifications::*;
pub use online::*;
pub use players::*;
pub use puzzles::*;
pub use review::*;
pub use runs::*;
pub use settings::*;
pub use studies::*;
pub use tablebase::*;
pub use teams::*;
pub use tournaments::*;
pub use view_preferences::*;
pub use voice::*;
pub use watch::*;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NeedsReconnect {
    pub needs_reconnect: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply<T> {
    Done(T),
    NeedsReconnect,
}

impl<T> Reply<T> {
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Reply<U> {
        match self {
            Reply::Done(value) => Reply::Done(f(value)),
            Reply::NeedsReconnect => Reply::NeedsReconnect,
        }
    }

    pub fn try_map<U, E>(self, f: impl FnOnce(T) -> Result<U, E>) -> Result<Reply<U>, E> {
        match self {
            Reply::Done(value) => f(value).map(Reply::Done),
            Reply::NeedsReconnect => Ok(Reply::NeedsReconnect),
        }
    }

    pub fn done(self) -> Option<T> {
        match self {
            Reply::Done(value) => Some(value),
            Reply::NeedsReconnect => None,
        }
    }
}

#[macro_export]
macro_rules! done_or_reconnect {
    ($reply:expr $(,)?) => {
        match $reply {
            $crate::types::Reply::Done(value) => value,
            $crate::types::Reply::NeedsReconnect => {
                return ::core::result::Result::Ok($crate::types::Reply::NeedsReconnect);
            }
        }
    };
}

impl<T: schemars::JsonSchema> schemars::JsonSchema for Reply<T> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Reply_{}", T::schema_name()).into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "anyOf": [
                generator.subschema_for::<NeedsReconnect>(),
                generator.subschema_for::<T>(),
            ],
        })
    }

    fn inline_schema() -> bool {
        true
    }
}

impl<T: Serialize> Serialize for Reply<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Reply::Done(value) => value.serialize(serializer),
            Reply::NeedsReconnect => NeedsReconnect {
                needs_reconnect: true,
            }
            .serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Reply<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire<T> {
            Reconnect(NeedsReconnect),
            Done(T),
        }
        match Wire::deserialize(deserializer)? {
            Wire::Reconnect(NeedsReconnect {
                needs_reconnect: true,
            }) => Ok(Reply::NeedsReconnect),
            Wire::Reconnect(_) => Err(serde::de::Error::custom("needsReconnect is only ever true")),
            Wire::Done(value) => Ok(Reply::Done(value)),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ProfileArea {
    Studies,
    PlayedGames,
    Drills,
    Sessions,
    Tournaments,
    Repertoire,
    LichessGames,
    Accounts,
    DesktopSettings,
    Puzzles,
    GameDb,
    VoiceHistory,
    VoiceModel,
    Usage,
    Engine,
    ViewPreferences,
    Broadcasts,
    Notifications,
    Tablebases,
    HumanModel,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AlertOwner {
    pub connection: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NetworkState {
    pub online: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "Revised{T}")]
pub struct Revised<T> {
    pub revision: u64,
    pub value: T,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProfileChange {
    pub areas: Vec<ProfileArea>,
    pub origin: u64,
}

fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests;
