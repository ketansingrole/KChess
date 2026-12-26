use kchess_domain::games::Outcome;
use kchess_domain::variant::Setup;
use shakmaty::Color;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameOrigin {
    pub white: Option<String>,
    pub black: Option<String>,
    pub player: Option<Color>,
    pub game_id: Option<String>,
    pub account: Option<String>,
    pub database: Option<DatabaseGame>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DatabaseGame {
    pub database: String,
    pub game: u64,
}

impl GameOrigin {
    pub fn lichess(id: impl Into<String>) -> GameOrigin {
        GameOrigin {
            game_id: Some(id.into()),
            ..GameOrigin::default()
        }
    }

    pub fn synced(game: &kchess_contracts::types::LichessGame) -> GameOrigin {
        let (white, black) = match game.color {
            Color::White => (game.account.clone(), game.opponent.clone()),
            Color::Black => (game.opponent.clone(), game.account.clone()),
        };
        GameOrigin {
            player: Some(game.color),
            game_id: Some(game.id.clone()),
            account: Some(game.account.clone()),
            white: Some(white),
            black: Some(black),
            database: None,
        }
    }

    pub fn name(&self, color: Color) -> Option<&str> {
        match color {
            Color::White => self.white.as_deref(),
            Color::Black => self.black.as_deref(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayedGame {
    pub setup: Setup,
    pub moves: Vec<String>,
    pub orientation: Color,
    pub white: String,
    pub black: String,
    pub ply: Option<usize>,
    pub result: Option<Outcome>,
    pub player: Option<Color>,
    pub lichess_id: Option<String>,
    pub account: Option<String>,
    pub pgn: Option<String>,
    pub shown: Option<Vec<String>>,
}

impl PlayedGame {
    pub fn new(
        setup: Setup,
        moves: Vec<String>,
        orientation: Color,
        white: impl Into<String>,
        black: impl Into<String>,
    ) -> PlayedGame {
        PlayedGame {
            setup,
            moves,
            orientation,
            white: white.into(),
            black: black.into(),
            ply: None,
            result: None,
            player: None,
            lichess_id: None,
            account: None,
            pgn: None,
            shown: None,
        }
    }

    pub fn origin(&self) -> GameOrigin {
        GameOrigin {
            white: Some(self.white.clone()),
            black: Some(self.black.clone()),
            player: self.player,
            game_id: self.lichess_id.clone(),
            account: self.account.clone(),
            database: None,
        }
    }

    pub fn analysis_pgn(&self) -> Option<String> {
        match &self.pgn {
            Some(pgn) => Some(pgn.clone()),
            None => {
                kchess_domain::pgn::setup_pgn(self.setup.variant, &self.setup.fen, &self.moves, &[])
                    .ok()
            }
        }
    }
}
