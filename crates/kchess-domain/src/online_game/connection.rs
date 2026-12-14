use serde::{Deserialize, Serialize};
use serde_json::Number;

use crate::misc::constants::ErrorKind;

crate::union!(
    Lane {
        Events = "events",
        Game = "game",
        Seek = "seek",
    }
);

crate::union!(
    OnlinePhase {
        Checking = "checking",
        Connecting = "connecting",
        Connected = "connected",
        Reconnecting = "reconnecting",
        Disconnected = "disconnected",
        AuthRequired = "auth-required",
        Idle = "idle",
    }
);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OnlineConnection {
    pub session: Number,
    pub account: String,
    pub game_id: String,
    pub lane: Lane,
    pub phase: OnlinePhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ErrorKind>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Number", into = "Number")]
pub enum ConnectionEpoch {
    #[default]
    Unknown,
    At(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct NotAnEpoch(pub Number);

impl std::fmt::Display for NotAnEpoch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not a connection epoch", self.0)
    }
}

impl std::error::Error for NotAnEpoch {}

impl TryFrom<Number> for ConnectionEpoch {
    type Error = NotAnEpoch;

    fn try_from(number: Number) -> Result<Self, NotAnEpoch> {
        match whole(&number) {
            Some(Whole::MinusOne) => Ok(ConnectionEpoch::Unknown),
            Some(Whole::Count(epoch)) => Ok(ConnectionEpoch::At(epoch)),
            None => Err(NotAnEpoch(number)),
        }
    }
}

pub(crate) enum Whole {
    MinusOne,
    Count(u64),
}

pub(crate) fn whole(number: &Number) -> Option<Whole> {
    if let Some(count) = number.as_u64() {
        return Some(Whole::Count(count));
    }
    match number.as_f64().filter(|whole| whole.fract() == 0.0) {
        Some(-1.0) => Some(Whole::MinusOne),
        Some(count) if (0.0..u64::MAX as f64).contains(&count) => Some(Whole::Count(count as u64)),
        _ => None,
    }
}

pub(crate) fn wire_count(count: u64) -> Number {
    Number::from_f64(count as f64).unwrap_or_else(|| Number::from(count))
}

impl From<ConnectionEpoch> for Number {
    fn from(epoch: ConnectionEpoch) -> Number {
        match epoch {
            ConnectionEpoch::Unknown => Number::from_f64(-1.0).unwrap_or_else(|| Number::from(-1)),
            ConnectionEpoch::At(epoch) => wire_count(epoch),
        }
    }
}

impl OnlineConnection {
    pub fn epoch(&self) -> Result<ConnectionEpoch, NotAnEpoch> {
        ConnectionEpoch::try_from(self.session.clone())
    }

    pub fn checking(&self) -> bool {
        self.lane == Lane::Game && self.phase == OnlinePhase::Checking
    }

    pub(crate) fn unreachable(&self) -> bool {
        matches!(
            self.phase,
            OnlinePhase::Checking
                | OnlinePhase::Reconnecting
                | OnlinePhase::Disconnected
                | OnlinePhase::AuthRequired
        )
    }
}
