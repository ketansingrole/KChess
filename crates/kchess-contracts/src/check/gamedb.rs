use kchess_domain::gamedb::manoeuvre::Manoeuvre;
use kchess_domain::gamedb::patterns::{Material, Placement};
use serde::Serialize;

use super::*;
use crate::types::{
    GameDbQuery, GameDbQueryFields, GameSite, LichessGames, LichessGamesFields, PlayerGames,
    PlayerGamesFields,
};

const DATABASE: crate::said::Said = crate::said::CHECK_INVALID_DATABASE;
const QUERY: crate::said::Said = crate::said::CHECK_INVALID_GAME_SEARCH;
const POSITION: crate::said::Said = crate::said::CHECK_INVALID_POSITION;
const MATERIAL: crate::said::Said = crate::said::CHECK_WRITE_THE_MATERIAL_AS_EACH_SIDES_PIECES_LIKE;
const PIECES: crate::said::Said = crate::said::CHECK_WRITE_THE_PIECES_AS_EACH_SIDES_LIKE_ND5;
const MANOEUVRE: crate::said::Said = crate::said::CHECK_WRITE_THE_MANOEUVRE_LIKE_NF3_D2_F1;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct DatabaseId(String);

pub fn is_database_id(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl TryFrom<Value> for DatabaseId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let id: String = decode(value, |_| Some(DATABASE))?;
        ensure(is_database_id(&id), Some(DATABASE), "", String::new)?;
        Ok(DatabaseId(id))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct DatabaseName(String);

impl TryFrom<Value> for DatabaseName {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const NAME: crate::said::Said = crate::said::CHECK_A_DATABASE_NAME_IS_1_TO_80_CHARACTERS;
        let name: String = decode(value, |_| Some(NAME))?;
        let name = name.trim();
        ensure(
            !name.is_empty() && name.chars().count() <= 80 && !name.chars().any(char::is_control),
            Some(NAME),
            "",
            String::new,
        )?;
        Ok(DatabaseName(name.to_string()))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct RepertoireSteps(Vec<crate::types::RepertoireStep>);

pub const MOST_STEPS: usize = 2_000;
pub(crate) const MOST_STEP_MOVES: usize = 32;

impl TryFrom<Value> for RepertoireSteps {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const STEPS: crate::said::Said = crate::said::CHECK_INVALID_REPERTOIRE;
        let steps: Vec<crate::types::RepertoireStep> = decode(value, |_| Some(STEPS))?;
        max_items(&steps, MOST_STEPS, Some(STEPS), "")?;
        for step in &steps {
            ensure(
                (1..=MOST_STEP_MOVES).contains(&step.moves.len()),
                Some(STEPS),
                "",
                String::new,
            )?;
            for played in &step.moves {
                uci(played)?;
            }
        }
        Ok(RepertoireSteps(steps))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PlayerName(String);

impl TryFrom<Value> for PlayerName {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const NAME: crate::said::Said = crate::said::CHECK_A_PLAYERS_NAME_IS_1_TO_200_CHARACTERS;
        let name: String = decode(value, |_| Some(NAME))?;
        let name = name.trim();
        ensure(
            !name.is_empty() && name.chars().count() <= 200 && !name.chars().any(char::is_control),
            Some(NAME),
            "",
            String::new,
        )?;
        Ok(PlayerName(name.to_string()))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PlayerNames(Vec<String>);

impl TryFrom<Value> for PlayerNames {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const NAMES: crate::said::Said = crate::said::CHECK_CHOOSE_1_TO_100_NAMES_EACH_1_TO;
        let values: Vec<String> = decode(value, |_| Some(NAMES))?;
        let mut names: Vec<String> = Vec::with_capacity(values.len());
        for name in values {
            let name = name.trim().to_string();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        ensure(
            (1..=100).contains(&names.len())
                && names.iter().all(|name| {
                    !name.is_empty()
                        && name.chars().count() <= 200
                        && !name.chars().any(char::is_control)
                }),
            Some(NAMES),
            "",
            String::new,
        )?;
        Ok(PlayerNames(names))
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GameDbGameId(u64);

impl TryFrom<Value> for GameDbGameId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const GAME: crate::said::Said = crate::said::CHECK_INVALID_GAME;
        let id: u64 = decode(value, |_| Some(GAME))?;
        within(id, 1, i64::MAX as u64, Some(GAME), "")?;
        Ok(GameDbGameId(id))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GameDbGameIds(Vec<u64>);

impl TryFrom<Value> for GameDbGameIds {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const GAMES: crate::said::Said = crate::said::CHECK_CHOOSE_1_TO_10_000_GAMES;
        let mut ids: Vec<u64> = decode(value, |_| Some(GAMES))?;
        ensure(
            (1..=10_000).contains(&ids.len())
                && ids.iter().all(|id| (1..=i64::MAX as u64).contains(id)),
            Some(GAMES),
            "",
            String::new,
        )?;
        ids.sort_unstable();
        ids.dedup();
        Ok(GameDbGameIds(ids))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PgnSavePath(String);

impl TryFrom<Value> for PgnSavePath {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const PATH: crate::said::Said = crate::said::CHECK_SAVE_THE_GAMES_AS_A_PGN_FILE;
        file_path(value, &[".pgn"], PATH).map(PgnSavePath)
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PgnFilePath(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgnPacking {
    Plain,
    Zstd,
    Zip,
    SevenZip,
    Bzip2,
}

impl PgnFilePath {
    pub fn packing(&self) -> PgnPacking {
        let lower = self.0.to_ascii_lowercase();
        if lower.ends_with(".zst") {
            PgnPacking::Zstd
        } else if lower.ends_with(".zip") {
            PgnPacking::Zip
        } else if lower.ends_with(".7z") {
            PgnPacking::SevenZip
        } else if lower.ends_with(".bz2") {
            PgnPacking::Bzip2
        } else {
            PgnPacking::Plain
        }
    }
}

impl TryFrom<Value> for PgnFilePath {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const PATH: crate::said::Said = crate::said::CHECK_CHOOSE_A_PGN_PGN_ZST_PGN_BZ2_ZIP;
        let extensions = [".pgn", ".pgn.zst", ".pgn.bz2", ".zip", ".7z"];
        file_path(value, &extensions, PATH).map(PgnFilePath)
    }
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct MasterMonths(u32);

impl TryFrom<Value> for MasterMonths {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const MONTHS: crate::said::Said = crate::said::CHECK_INVALID_NUMBER_OF_MONTHS;
        let months: u64 = decode(value, |_| Some(MONTHS))?;
        within(months, 1, 600, Some(MONTHS), "")?;
        Ok(MasterMonths(u32::try_from(months).unwrap_or(600)))
    }
}

impl TryFrom<Value> for PlayerGames {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const PLAYER: crate::said::Said = crate::said::CHECK_INVALID_PLAYER_DOWNLOAD;
        const MONTHS: crate::said::Said = crate::said::CHECK_INVALID_NUMBER_OF_MONTHS;
        let mut games: PlayerGamesFields = decode(value, |keys| match keys {
            ["months"] => Some(MONTHS),
            _ => Some(PLAYER),
        })?;
        games.username = match games.site {
            GameSite::Lichess => username(&games.username)?,
            GameSite::Chesscom => {
                ChesscomUsername::try_from(Value::String(games.username))?.into_string()
            }
        };
        if let Some(months) = games.months {
            within(months, 1, 600, Some(MONTHS), "")?;
        }
        if let Some(speeds) = &mut games.speeds {
            ensure(!speeds.is_empty(), Some(PLAYER), "", String::new)?;
            speeds.sort();
            speeds.dedup();
        }
        Ok(PlayerGames(games))
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LichessMonth(String);

const MONTH: crate::said::Said = crate::said::CHECK_INVALID_MONTH;
const LICHESS_ARCHIVE_FIRST_YEAR: u32 = 2013;

fn lichess_month(month: &str) -> Result<String, Refusal> {
    let month = month.trim();
    let (year, number) = month.split_once('-').unwrap_or_default();
    let digits =
        |text: &str, len: usize| text.len() == len && text.bytes().all(|b| b.is_ascii_digit());
    let year_ok = digits(year, 4)
        && year
            .parse::<u32>()
            .is_ok_and(|y| (LICHESS_ARCHIVE_FIRST_YEAR..=2200).contains(&y));
    let number_ok = digits(number, 2) && number.parse::<u32>().is_ok_and(|m| (1..=12).contains(&m));
    ensure(year_ok && number_ok, Some(MONTH), "", String::new)?;
    Ok(month.to_string())
}

impl TryFrom<Value> for LichessMonth {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let month: String = decode(value, |_| Some(MONTH))?;
        Ok(LichessMonth(lichess_month(&month)?))
    }
}

impl TryFrom<Value> for LichessGames {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const RATING: crate::said::Said = crate::said::CHECK_INVALID_RATING;
        let mut games: LichessGamesFields = decode(value, |keys| match keys {
            ["month"] => Some(MONTH),
            ["minRating"] => Some(RATING),
            _ => Some(crate::said::CHECK_INVALID_LICHESS_DOWNLOAD),
        })?;
        within(games.min_rating, 1000, 3000, Some(RATING), "")?;
        ensure(
            games.min_rating.is_multiple_of(100),
            Some(RATING),
            "",
            String::new,
        )?;
        games.month = games.month.as_deref().map(lichess_month).transpose()?;
        Ok(LichessGames(games))
    }
}

fn search_text(text: Option<String>) -> Result<Option<String>, Refusal> {
    let Some(text) = text else {
        return Ok(None);
    };
    let text = text.trim();
    max_chars(text, 80, Some(QUERY), "")?;
    Ok((!text.is_empty()).then(|| text.to_string()))
}

fn pattern_text(
    text: Option<String>,
    reads: impl Fn(&str) -> bool,
    unreadable: crate::said::Said,
) -> Result<Option<String>, Refusal> {
    let text = search_text(text)?;
    if let Some(text) = &text {
        ensure(reads(text), Some(unreadable), "", String::new)?;
    }
    Ok(text)
}

impl TryFrom<Value> for GameDbQuery {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let mut query: GameDbQueryFields = decode(value, |keys| match keys {
            ["database"] => Some(DATABASE),
            ["yearFrom" | "yearTo"] => Some(crate::said::CHECK_INVALID_YEAR),
            ["minElo"] => Some(crate::said::CHECK_INVALID_RATING),
            ["position"] => Some(POSITION),
            ["minMoves" | "maxMoves"] => Some(crate::said::CHECK_INVALID_NUMBER_OF_MOVES),
            ["material"] => Some(MATERIAL),
            ["pieces"] => Some(PIECES),
            ["manoeuvre"] => Some(MANOEUVRE),
            _ => Some(QUERY),
        })?;
        ensure(
            is_database_id(&query.database),
            Some(DATABASE),
            "",
            String::new,
        )?;
        for year in query.year_from.iter().chain(&query.year_to) {
            within(*year, 1000, 9999, Some(crate::said::CHECK_INVALID_YEAR), "")?;
        }
        if let Some(elo) = query.min_elo {
            within(elo, 0, 4000, Some(crate::said::CHECK_INVALID_RATING), "")?;
        }
        query.eco = search_text(query.eco)?.map(|eco| eco.to_ascii_uppercase());
        if let Some(eco) = &query.eco {
            let mut chars = eco.chars();
            let valid = chars.next().is_some_and(|c| ('A'..='E').contains(&c))
                && eco.len() <= 3
                && chars.all(|c| c.is_ascii_digit());
            ensure(
                valid,
                Some(crate::said::CHECK_INVALID_ECO_CODE),
                "",
                String::new,
            )?;
        }
        if let Some(position) = &query.position {
            analysis_position(position, None).map_err(|_| Refusal::from(POSITION))?;
        }
        for moves in query.min_moves.iter().chain(&query.max_moves) {
            within(
                *moves,
                0,
                600,
                Some(crate::said::CHECK_INVALID_NUMBER_OF_MOVES),
                "",
            )?;
        }
        query.material = pattern_text(
            query.material,
            |text| Material::parse(text).is_some(),
            MATERIAL,
        )?;
        query.pieces = pattern_text(
            query.pieces,
            |text| Placement::parse(text).is_some(),
            PIECES,
        )?;
        query.manoeuvre = pattern_text(
            query.manoeuvre,
            |text| Manoeuvre::parse(text).is_some(),
            MANOEUVRE,
        )?;
        within(query.offset, 0, 10_000_000, Some(QUERY), "")?;
        within(query.limit, 1, 200, Some(QUERY), "")?;
        for text in [&mut query.player, &mut query.opponent, &mut query.event] {
            *text = search_text(text.take())?;
        }
        for text in [&mut query.annotator, &mut query.comment] {
            *text = search_text(text.take())?
                .filter(|text| kchess_domain::gamedb::remarks::Remark::parse(text).is_some());
        }
        Ok(GameDbQuery(query))
    }
}

parsed!(
    DatabaseId,
    DatabaseName,
    RepertoireSteps,
    PlayerName,
    PlayerNames,
    GameDbGameId,
    GameDbGameIds,
    PgnSavePath,
    PgnFilePath,
    MasterMonths,
    PlayerGames,
    LichessMonth,
    LichessGames,
    GameDbQuery
);

text!(
    DatabaseId,
    DatabaseName,
    PlayerName,
    PgnSavePath,
    PgnFilePath,
    LichessMonth
);

list!(PlayerNames);

number!(GameDbGameId: u64, MasterMonths: u32);

value!(
    GameDbGameIds: Vec<u64>,
    RepertoireSteps: Vec<crate::types::RepertoireStep>,
    PlayerGames: PlayerGamesFields,
    LichessGames: LichessGamesFields,
    GameDbQuery: GameDbQueryFields
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn database_ids_are_the_cores_own() {
        assert!(check::<DatabaseId>(json!("twic-2024")).is_ok());
        for bad in [json!(""), json!("../x"), json!("A"), json!(3)] {
            assert_eq!(check::<DatabaseId>(bad).unwrap_err(), DATABASE);
        }
    }

    #[test]
    fn a_manoeuvre_is_checked_and_an_empty_remark_asks_nothing() {
        let sent = |key: &str, value: &str| {
            check::<GameDbQuery>(json!({"database": "a", "offset": 0, "limit": 1, key: value}))
        };
        assert_eq!(sent("manoeuvre", "Nf3").unwrap_err(), MANOEUVRE);
        let kept = sent("manoeuvre", " Nf3-d2 ").unwrap().into_inner();
        assert_eq!(kept.manoeuvre.as_deref(), Some("Nf3-d2"));
        assert_eq!(sent("comment", "?!").unwrap().into_inner().comment, None);
    }
}
