use serde::{Deserialize, Serialize};

use kchess_domain::misc::patterns;

use super::*;
use crate::types::{NewSwiss, NewSwissFields};

pub const SWISS_CLOCK_SECONDS: [u32; 31] = [
    0, 15, 30, 45, 60, 90, 120, 180, 240, 300, 360, 420, 480, 600, 900, 1200, 1500, 1800, 2400,
    3000, 3600, 4200, 4800, 5400, 6000, 6600, 7200, 7800, 8400, 9000, 9600,
];

pub(crate) const SWISS_ROUND_INTERVALS: [i64; 20] = [
    -1, 5, 10, 20, 30, 45, 60, 120, 180, 300, 600, 900, 1200, 1800, 2700, 3600, 86400, 172800,
    604800, 99999999,
];

pub type ResultCount = Bounded<1, 1000>;

pub type LeaderCount = Bounded<1, 100>;

pub type RoundDate = Bounded<1, MAX_EXACT_JSON_INTEGER>;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamId(String);

fn team_id(text: &str) -> Result<(), Refusal> {
    let ok = (1..=60).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ensure(ok, Some(crate::said::CHECK_INVALID_TEAM), "", String::new)
}

impl TryFrom<Value> for TeamId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_TEAM))?;
        team_id(&text)?;
        Ok(TeamId(text))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct TeamIds(Vec<String>);

impl TryFrom<Value> for TeamIds {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let ids: Vec<String> = decode(value, |_| Some(crate::said::CHECK_INVALID_TEAM))?;
        let mut seen: Vec<String> = Vec::new();
        for id in ids {
            let id = js::trim(&id).to_owned();
            team_id(&id)?;
            if !seen.iter().any(|kept| kept.eq_ignore_ascii_case(&id)) {
                seen.push(id);
            }
        }
        ensure(
            seen.len() >= 2,
            Some(crate::said::CHECK_A_TEAM_BATTLE_NEEDS_TWO_TEAMS_OR_MORE),
            "",
            String::new,
        )?;
        max_items(
            &seen,
            200,
            Some(crate::said::CHECK_A_TEAM_BATTLE_HAS_AT_MOST_200_TEAMS),
            "",
        )?;
        Ok(TeamIds(seen))
    }
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SentSwiss {
    name: Option<String>,
    clock_limit: u32,
    clock_increment: u32,
    nb_rounds: u32,
    starts_at: Option<f64>,
    round_interval: Option<i64>,
    #[serde(deserialize_with = "Variant::deserialize")]
    variant: Variant,
    rated: bool,
    password: Option<String>,
    description: Option<String>,
}

impl TryFrom<Value> for NewSwiss {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let sent: SentSwiss = decode(value, |keys| match keys {
            ["clockLimit"] => Some(crate::said::CHECK_INVALID_CLOCK),
            ["clockIncrement"] => Some(crate::said::CHECK_INVALID_INCREMENT),
            ["nbRounds"] => Some(crate::said::CHECK_INVALID_NUMBER_OF_ROUNDS),
            ["roundInterval"] => Some(crate::said::CHECK_INVALID_WAIT_BETWEEN_ROUNDS),
            ["variant"] => Some(crate::said::CHECK_INVALID_VARIANT),
            _ => None,
        })?;
        let name = match &sent.name {
            Some(name) => {
                let name = js::trim(name);
                let too_long = Some(crate::said::CHECK_SWISS_NAMES_ARE_LIMITED_TO_30_CHARACTERS);
                max_chars(name, 30, too_long, "name")?;
                let punctuation =
                    Some(crate::said::CHECK_USE_LETTERS_NUMBERS_AND_SIMPLE_PUNCTUATION);
                matches(name, patterns::arena_name, punctuation, "name", "")?;
                (!name.is_empty()).then(|| name.to_owned())
            }
            None => None,
        };
        let clock = Some(crate::said::CHECK_INVALID_CLOCK);
        ensure(
            SWISS_CLOCK_SECONDS.contains(&sent.clock_limit),
            clock.clone(),
            "clockLimit",
            String::new,
        )?;
        within(
            sent.clock_increment,
            0,
            120,
            Some(crate::said::CHECK_INVALID_INCREMENT),
            "",
        )?;
        ensure(
            sent.clock_limit + sent.clock_increment > 0,
            clock,
            "",
            String::new,
        )?;
        within(
            sent.nb_rounds,
            3,
            100,
            Some(crate::said::CHECK_INVALID_NUMBER_OF_ROUNDS),
            "",
        )?;
        if let Some(interval) = sent.round_interval {
            let msg = Some(crate::said::CHECK_INVALID_WAIT_BETWEEN_ROUNDS);
            ensure(
                SWISS_ROUND_INTERVALS.contains(&interval),
                msg,
                "roundInterval",
                String::new,
            )?;
        }
        if let Some(start) = sent.starts_at {
            let ok = start.is_finite() && start.fract() == 0.0 && start >= 0.0;
            ensure(ok, None, "startsAt", || "a time in milliseconds".into())?;
        }
        if let Some(password) = &sent.password {
            max_chars(password, 60, None, "password")?;
        }
        if let Some(description) = &sent.description {
            max_chars(description, 2000, None, "description")?;
        }
        Ok(NewSwiss(NewSwissFields {
            name,
            clock_limit: sent.clock_limit,
            clock_increment: sent.clock_increment,
            nb_rounds: sent.nb_rounds,
            starts_at: sent.starts_at.map(|start| start as i64),
            round_interval: sent.round_interval,
            variant: sent.variant,
            rated: sent.rated,
            password: sent.password.filter(|password| !password.is_empty()),
            description: sent.description.filter(|text| !text.is_empty()),
        }))
    }
}

parsed!(TeamId, TeamIds, NewSwiss);

text!(TeamId);

list!(TeamIds);

value!(NewSwiss: NewSwissFields);
