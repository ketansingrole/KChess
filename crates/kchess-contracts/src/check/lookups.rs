use serde::Deserialize;
use serde_json::Value;

use kchess_domain::color::Color;
use kchess_domain::misc::patterns;
use kchess_domain::variant::{VARIANTS, Variant};

use super::*;
use crate::types::{
    LookupMode, LookupOptions, LookupOptionsFields, PositionLookupKind, SPEEDS, Speed,
};

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(expecting = "an object")]
struct SentFilters {
    speeds: Option<Vec<String>>,
    ratings: Option<Vec<u64>>,
    player: Option<String>,
    color: Option<SentSide>,
    modes: Option<Vec<LookupMode>>,
    since: Option<String>,
    until: Option<String>,
    database: Option<String>,
    #[serde(rename = "minElo")]
    min_elo: Option<u64>,
    variant: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
enum SentSide {
    White,
    Black,
}

pub const EXPLORER_RATINGS: [u32; 9] = [400, 1000, 1200, 1400, 1600, 1800, 2000, 2200, 2500];

pub fn explorer_rating(rating: i64) -> u32 {
    EXPLORER_RATINGS
        .into_iter()
        .rfind(|group| i64::from(*group) <= rating)
        .unwrap_or(EXPLORER_RATINGS[0])
}

impl TryFrom<Value> for LookupOptions {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        if matches!(value, Value::Null) {
            return Ok(LookupOptions::default());
        }
        let sent: SentFilters = decode(value, |keys| match keys {
            [] => Some(crate::said::CHECK_INVALID_EXPLORER_FILTERS),
            _ => None,
        })?;
        let speeds = match sent.speeds {
            Some(speeds) => {
                for speed in &speeds {
                    one_of(speed, SPEEDS, None, "speeds")?;
                }
                max_items(&speeds, 6, None, "speeds")?;
                let read = speeds.into_iter().map(|speed| {
                    serde_json::from_value::<Speed>(Value::String(speed))
                        .map_err(|error| crate::said::Said::data(error.to_string()))
                });
                Some(read.collect::<Result<_, _>>()?)
            }
            None => None,
        };
        let ratings = match sent.ratings {
            Some(ratings) => {
                let listed: Vec<String> = EXPLORER_RATINGS.iter().map(u32::to_string).collect();
                let mut kept = Vec::with_capacity(ratings.len());
                for rating in ratings {
                    let known = EXPLORER_RATINGS
                        .into_iter()
                        .find(|known| u64::from(*known) == rating);
                    ensure(known.is_some(), None, "ratings", || {
                        format!("one of {}", listed.join(", "))
                    })?;
                    kept.extend(known);
                }
                max_items(&kept, 9, None, "ratings")?;
                Some(kept)
            }
            None => None,
        };
        if let Some(player) = &sent.player {
            ensure(
                (1..=80).contains(&player.trim().chars().count()),
                None,
                "player",
                || "a name".to_string(),
            )?;
        }
        if let Some(database) = &sent.database {
            ensure(is_database_id(database), None, "database", || {
                "a database's id".to_string()
            })?;
        }
        if let Some(elo) = sent.min_elo {
            ensure(elo <= 4000, None, "minElo", || {
                "a rating up to 4000".to_string()
            })?;
        }
        if let Some(modes) = &sent.modes {
            max_items(modes, 2, None, "modes")?;
        }
        for (name, value) in [("since", &sent.since), ("until", &sent.until)] {
            if let Some(value) = value {
                matches(
                    value,
                    patterns::since,
                    None,
                    name,
                    "a year or a year and month",
                )?;
            }
        }
        let variant = match &sent.variant {
            Some(key) => {
                one_of(
                    key,
                    VARIANTS,
                    Some(crate::said::CHECK_INVALID_VARIANT),
                    "variant",
                )?;
                Variant::from_key(key)
            }
            None => None,
        };
        Ok(LookupOptions(LookupOptionsFields {
            speeds,
            ratings,
            player: sent.player,
            color: sent.color.map(|side| match side {
                SentSide::White => Color::White,
                SentSide::Black => Color::Black,
            }),
            modes: sent.modes,
            since: sent.since,
            until: sent.until,
            database: sent.database,
            min_elo: sent.min_elo.map(|elo| elo as u32),
            variant,
        }))
    }
}

pub(crate) fn position_lookup(
    (kind, fen, options): &(PositionLookupKind, Fen, Option<LookupOptions>),
) -> Result<(), Refusal> {
    let player = options
        .as_ref()
        .and_then(|options| options.player.as_deref());
    match kind {
        PositionLookupKind::Database => {
            let database = options
                .as_ref()
                .and_then(|options| options.database.as_ref());
            ensure(
                database.is_some(),
                Some(crate::said::CHECK_CHOOSE_A_GAME_DATABASE),
                "",
                String::new,
            )?;
        }
        _ => {
            if let Some(player) = player {
                matches(
                    player,
                    patterns::username,
                    None,
                    "player",
                    "a Lichess username",
                )?;
            }
        }
    }
    let variant = options
        .as_ref()
        .and_then(|options| options.variant)
        .filter(|variant| *variant != Variant::Standard);
    analysis_position(&fen.0, variant)
}

parsed!(LookupOptions);

value!(LookupOptions: LookupOptionsFields);

#[cfg(test)]
mod tests {
    use super::explorer_rating;

    #[test]
    fn a_rating_is_looked_up_in_the_group_it_falls_in() {
        let groups = [
            (300, 400),
            (999, 400),
            (1599, 1400),
            (1600, 1600),
            (3100, 2500),
        ];
        for (rating, group) in groups {
            assert_eq!(explorer_rating(rating), group, "{rating}");
        }
    }
}
