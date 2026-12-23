use super::*;

union!(#[doc = "Where a database's games came from."] DatabaseSource {
    Imported = "imported",
    Own = "own",
    Master = "master",
    Player = "player",
    Lichess = "lichess",
    Tcec = "tcec",
});

union!(#[doc = "Where a player's games are downloaded from."] GameSite {
    Lichess = "lichess",
    Chesscom = "chesscom",
});

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PlayerGames")]
pub struct PlayerGamesFields {
    pub site: GameSite,
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub months: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speeds: Option<Vec<Speed>>,
    #[serde(default)]
    pub rated: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PlayerGames(pub(crate) PlayerGamesFields);

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LichessGames")]
pub struct LichessGamesFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    pub min_rating: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LichessGames(pub(crate) LichessGamesFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessArchive {
    pub months: Vec<String>,
    pub held: Vec<LichessHeld>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessHeld {
    pub min_rating: u32,
    pub months: Vec<String>,
}

union!(#[doc = "Progress stage of a game database import; `downloading` while a month of the \
    broadcast games arrives, before it is read."] GameDbPhase {
    Downloading = "downloading",
    Reading = "reading",
    Indexing = "indexing",
    Done = "done",
    Cancelled = "cancelled",
    Failed = "failed",
});

impl GameDbPhase {
    pub fn is_terminal(self) -> bool {
        match self {
            GameDbPhase::Done | GameDbPhase::Cancelled | GameDbPhase::Failed => true,
            GameDbPhase::Downloading | GameDbPhase::Reading | GameDbPhase::Indexing => false,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseInfo {
    pub id: String,
    pub name: String,
    pub source: DatabaseSource,
    pub games: u64,
    pub bytes: u64,
    pub updated_at: i64,
    pub index_depth: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerGames>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lichess_rating: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbStatus {
    pub databases: Vec<DatabaseInfo>,
    pub busy: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbProgress {
    pub phase: GameDbPhase,
    pub database: String,
    pub games: u64,
    pub skipped: u64,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbOpeningLine {
    pub moves: Vec<NoveltyMove>,
    pub white: u64,
    pub draws: u64,
    pub black: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbFoundGame {
    pub database: String,
    pub game: GameDbRow,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbOpeningReport {
    pub white: u64,
    pub draws: u64,
    pub black: u64,
    pub lines: Vec<GameDbOpeningLine>,
    pub best: Vec<GameDbFoundGame>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbTally {
    pub white: u64,
    pub draws: u64,
    pub black: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbYear {
    pub year: i32,
    pub tally: GameDbTally,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRatingBand {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u32>,
    pub tally: GameDbTally,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbPlan {
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub side: Color,
    pub san: String,
    pub games: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbThemeCount {
    pub theme: GameDbTheme,
    pub games: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbOpeningTrends {
    pub years: Vec<GameDbYear>,
    pub ratings: Vec<GameDbRatingBand>,
    pub first: Vec<GameDbFoundGame>,
    pub followed: u64,
    pub plans: Vec<GameDbPlan>,
    pub themes: Vec<GameDbThemeCount>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbSimilarGame {
    pub found: GameDbFoundGame,
    pub percent: u8,
    pub ply: u32,
    pub fen: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbTrait {
    pub theme: GameDbTheme,
    pub record: GameDbRecord,
    pub usual_share: f64,
    pub over_usual: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbStyle {
    pub games: u64,
    pub compared: u64,
    pub traits: Vec<GameDbTrait>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRecord {
    pub games: u64,
    pub wins: u64,
    pub draws: u64,
    pub losses: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbOpening {
    pub name: String,
    pub record: GameDbRecord,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbSideReport {
    pub record: GameDbRecord,
    pub openings: Vec<GameDbOpening>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRating {
    pub year: i32,
    pub month: u8,
    pub rating: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbPlayerReport {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_year: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_year: Option<i32>,
    pub white: GameDbSideReport,
    pub black: GameDbSideReport,
    pub ratings: Vec<GameDbRating>,
    pub best: Vec<GameDbRow>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbEventReport {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_date: Option<String>,
    pub games: u64,
    pub players: Vec<GameDbEventPlayer>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbEventPlayer {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<u32>,
    pub half_points: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub tiebreak_quarters: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<u32>,
    pub results: Vec<GameDbEventResult>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbEventResult {
    pub game: u64,
    pub opponent: u32,
    pub white: bool,
    pub half_points: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbName {
    pub name: String,
    pub games: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbNameGroup {
    pub names: Vec<GameDbName>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbNovelty {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ply: Option<u32>,
    pub games: u64,
    pub played: Vec<NoveltyMove>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NoveltyMove {
    pub san: String,
    pub uci: String,
    pub games: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RepertoireStep {
    pub fen: String,
    pub moves: Vec<String>,
}

union!(#[doc = "What the databases' games say of a repertoire's move."] GameDbVerdict {
    Played = "played",
    Unplayed = "unplayed",
    Rare = "rare",
    Weaker = "weaker",
});

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRepertoireCheck {
    pub fen: String,
    pub games: u64,
    pub moves: Vec<GameDbRepertoireMove>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRepertoireMove {
    pub uci: String,
    pub san: String,
    pub games: u64,
    pub white: u64,
    pub draws: u64,
    pub black: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<GameDbVerdict>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRepertoireGames {
    pub games: u64,
    pub reached: u64,
    pub gaps: Vec<GameDbRepertoireGap>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRepertoireBuilt {
    pub games: u64,
    pub moves: u64,
    pub pgn: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRepertoireGap {
    pub step: u32,
    pub uci: String,
    pub san: String,
    pub yours: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prepared: bool,
    pub games: u64,
    pub won: u64,
    pub drawn: u64,
    pub lost: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbSaved {
    pub database: DatabaseInfo,
    pub game: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbMerged {
    pub study: String,
    pub chapter: String,
    pub merged: u64,
    pub left_out: u64,
    pub no_room: u64,
    pub saved: StudyCommandResult,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbImported {
    pub database: DatabaseInfo,
    pub added: u64,
    pub skipped: u64,
}

union!(#[doc = "Which side a searched player had."] GameDbSide {
    White = "white",
    Black = "black",
    Either = "either",
});

union!(#[doc = "A game's result, as a search filters it."] GameDbResult {
    White = "white",
    Draw = "draw",
    Black = "black",
});

union!(#[doc = "The order a search lists games in."] GameDbSort {
    Newest = "newest",
    Oldest = "oldest",
    Rating = "rating",
    Interest = "interest",
});

union!(#[doc = "A pawn structure a deep search looks for, of either colour."] GameDbStructure {
    IsolatedQueenPawn = "isolatedQueenPawn",
    HangingPawns = "hangingPawns",
    Carlsbad = "carlsbad",
    MaroczyBind = "maroczyBind",
    Stonewall = "stonewall",
});

impl GameDbStructure {
    pub const fn label(self) -> &'static str {
        match self {
            GameDbStructure::IsolatedQueenPawn => "Isolated queen pawn",
            GameDbStructure::HangingPawns => "Hanging pawns",
            GameDbStructure::Carlsbad => "Carlsbad",
            GameDbStructure::MaroczyBind => "Maróczy bind",
            GameDbStructure::Stonewall => "Stonewall",
        }
    }
}

impl From<GameDbStructure> for kchess_domain::gamedb::patterns::Structure {
    fn from(structure: GameDbStructure) -> Self {
        use kchess_domain::gamedb::patterns::Structure;
        match structure {
            GameDbStructure::IsolatedQueenPawn => Structure::IsolatedQueenPawn,
            GameDbStructure::HangingPawns => Structure::HangingPawns,
            GameDbStructure::Carlsbad => Structure::Carlsbad,
            GameDbStructure::MaroczyBind => Structure::MaroczyBind,
            GameDbStructure::Stonewall => Structure::Stonewall,
        }
    }
}

impl From<kchess_domain::gamedb::patterns::Structure> for GameDbStructure {
    fn from(structure: kchess_domain::gamedb::patterns::Structure) -> Self {
        use kchess_domain::gamedb::patterns::Structure;
        match structure {
            Structure::IsolatedQueenPawn => GameDbStructure::IsolatedQueenPawn,
            Structure::HangingPawns => GameDbStructure::HangingPawns,
            Structure::Carlsbad => GameDbStructure::Carlsbad,
            Structure::MaroczyBind => GameDbStructure::MaroczyBind,
            Structure::Stonewall => GameDbStructure::Stonewall,
        }
    }
}

union!(#[doc = "What a deep search looks for in a game's play, for either colour."] GameDbTheme {
    SpaceAdvantage = "spaceAdvantage",
    StrongSquare = "strongSquare",
    PassedPawn = "passedPawn",
    BishopPair = "bishopPair",
    OpenFile = "openFile",
    RookOnSeventh = "rookOnSeventh",
    KingAttack = "kingAttack",
    ExchangeDown = "exchangeDown",
    OppositeCastling = "oppositeCastling",
    OppositeBishops = "oppositeBishops",
    QueenlessMiddlegame = "queenlessMiddlegame",
});

impl From<GameDbTheme> for kchess_domain::gamedb::themes::Theme {
    fn from(theme: GameDbTheme) -> Self {
        use kchess_domain::gamedb::themes::Theme;
        match theme {
            GameDbTheme::SpaceAdvantage => Theme::SpaceAdvantage,
            GameDbTheme::StrongSquare => Theme::StrongSquare,
            GameDbTheme::PassedPawn => Theme::PassedPawn,
            GameDbTheme::BishopPair => Theme::BishopPair,
            GameDbTheme::OpenFile => Theme::OpenFile,
            GameDbTheme::RookOnSeventh => Theme::RookOnSeventh,
            GameDbTheme::KingAttack => Theme::KingAttack,
            GameDbTheme::ExchangeDown => Theme::ExchangeDown,
            GameDbTheme::OppositeCastling => Theme::OppositeCastling,
            GameDbTheme::OppositeBishops => Theme::OppositeBishops,
            GameDbTheme::QueenlessMiddlegame => Theme::QueenlessMiddlegame,
        }
    }
}

impl From<kchess_domain::gamedb::themes::Theme> for GameDbTheme {
    fn from(theme: kchess_domain::gamedb::themes::Theme) -> Self {
        use kchess_domain::gamedb::themes::Theme;
        match theme {
            Theme::SpaceAdvantage => GameDbTheme::SpaceAdvantage,
            Theme::StrongSquare => GameDbTheme::StrongSquare,
            Theme::PassedPawn => GameDbTheme::PassedPawn,
            Theme::BishopPair => GameDbTheme::BishopPair,
            Theme::OpenFile => GameDbTheme::OpenFile,
            Theme::RookOnSeventh => GameDbTheme::RookOnSeventh,
            Theme::KingAttack => GameDbTheme::KingAttack,
            Theme::ExchangeDown => GameDbTheme::ExchangeDown,
            Theme::OppositeCastling => GameDbTheme::OppositeCastling,
            Theme::OppositeBishops => GameDbTheme::OppositeBishops,
            Theme::QueenlessMiddlegame => GameDbTheme::QueenlessMiddlegame,
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "GameDbQuery")]
pub struct GameDbQueryFields {
    pub database: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<GameDbSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opponent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_from: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_to: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_elo: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<GameDbResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eco: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_moves: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_moves: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<Speed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<GameDbStructure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pieces: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<GameDbTheme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manoeuvre: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<GameDbSort>,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct GameDbQuery(pub(crate) GameDbQueryFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbRow {
    pub id: u64,
    pub white: String,
    pub black: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub white_elo: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black_elo: Option<u32>,
    pub result: GameResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eco: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<String>,
    pub plies: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameDbPage {
    pub games: Vec<GameDbRow>,
    pub total: u64,
    pub offset: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct YourEndgames {
    pub tables: bool,
    pub games: u64,
    pub endgames: Vec<YourEndgame>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct YourEndgame {
    pub game: String,
    pub fen: String,
    #[serde(with = "kchess_domain::color::by_name")]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub side: Color,
    pub goal: EndgameGoal,
    pub san: String,
    pub became: SlippedTo,
    pub material: String,
    pub number: u32,
    pub opponent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}
