#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Downloads {
    pub puzzles: String,
    pub broadcast_games: String,
    pub lichess_games: String,
    pub tcec_latest: String,
    pub tcec_files: String,
    pub tablebases: String,
    pub human_model: String,
}

impl Downloads {
    pub(crate) fn new(origin: Option<&str>) -> Downloads {
        match origin {
            None => Downloads {
                puzzles: crate::sources::LICHESS_PUZZLES.url.into(),
                broadcast_games: crate::sources::LICHESS_BROADCAST.url.into(),
                lichess_games: crate::sources::LICHESS_STANDARD.url.into(),
                tcec_latest: crate::sources::TCEC.url.into(),
                tcec_files: crate::sources::TCEC_DOWNLOADS.into(),
                tablebases: crate::sources::SYZYGY.url.into(),
                human_model: crate::sources::HUMAN_MODEL.url.into(),
            },
            Some(origin) => Downloads {
                puzzles: format!("{origin}/database/lichess_db_puzzle.csv.zst"),
                broadcast_games: format!("{origin}/database/broadcast/"),
                lichess_games: format!("{origin}/database/standard/"),
                tcec_latest: format!("{origin}/tcec/latest"),
                tcec_files: format!("{origin}/tcec/download/"),
                tablebases: format!("{origin}/tablebase/tables/standard"),
                human_model: format!("{origin}/human-model"),
            },
        }
    }
}
