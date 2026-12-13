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
        if let Some(epoch) = number.as_u64() {
            return Ok(ConnectionEpoch::At(epoch));
        }
        let whole = number.as_f64().filter(|whole| whole.fract() == 0.0);
        match whole {
            Some(-1.0) => Ok(ConnectionEpoch::Unknown),
            Some(whole) if (0.0..u64::MAX as f64).contains(&whole) => {
                Ok(ConnectionEpoch::At(whole as u64))
            }
            _ => Err(NotAnEpoch(number)),
        }
    }
}

impl From<ConnectionEpoch> for Number {
    fn from(epoch: ConnectionEpoch) -> Number {
        let wire = match epoch {
            ConnectionEpoch::Unknown => -1.0,
            ConnectionEpoch::At(epoch) => epoch as f64,
        };
        Number::from_f64(wire).unwrap_or_else(|| Number::from(-1))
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
