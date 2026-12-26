use serde::{Deserialize, Serialize};
use serde_json::Value;
use shakmaty::Color;

use super::archive::Identity;
use super::computer::Sparring;
use super::local::LocalClock;
use super::{Clock, Setup, Times};
use crate::decode::{Loose, Object, object};
use crate::js::{self, whole};
use crate::misc::constants::{EngineLevel, HistoryKind, MAX_MOVES, SessionKind};
use crate::misc::patterns;
use crate::records::games::GameEnd;
use crate::tree::TreeNode;
use crate::variant::Variant;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnalysisSession {
    pub pgn: String,
    pub path: String,
    #[serde(with = "crate::color::by_name")]
    #[schemars(with = "crate::color::ColorName")]
    pub orientation: Color,
    pub study: String,
    pub chapter: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocalSession {
    pub setup: Setup,
    pub moves: Vec<String>,
    #[serde(with = "whole")]
    #[schemars(with = "Option<LocalClock>")]
    pub clock: Option<LocalClock>,
    #[serde(with = "whole")]
    #[schemars(with = "Option<Times>")]
    pub times: Option<Times>,
    pub result: Option<GameEnd>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComputerSession {
    pub moves: Vec<String>,
    pub ply: usize,
    pub level: EngineLevel,
    #[serde(with = "crate::color::by_name")]
    #[schemars(with = "crate::color::ColorName")]
    pub color: Color,
    pub resigned: bool,
    pub setup: Setup,
    #[serde(with = "whole")]
    #[schemars(with = "Option<Clock>")]
    pub clock: Option<Clock>,
    #[serde(with = "whole")]
    #[schemars(with = "Option<Times>")]
    pub times: Option<Times>,
    #[serde(with = "crate::color::option_by_name")]
    #[schemars(with = "Option<crate::color::ColorName>")]
    pub flagged: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sparring: Option<Sparring>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub people: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(untagged, remote = "Self")]
#[schemars(rename = "SessionDocument")]
pub enum SessionDocument {
    Analysis(AnalysisSession),
    Local(LocalSession),
    Computer(ComputerSession),
    Archive(
        #[serde(with = "whole")]
        #[schemars(with = "Identity")]
        Identity,
    ),
}

impl SessionDocument {
    pub fn from_stored(kind: SessionKind, stored: &Value) -> Option<SessionDocument> {
        match kind {
            SessionKind::Analysis => AnalysisSession::from_stored(stored).map(Self::Analysis),
            SessionKind::Local => LocalSession::from_stored(stored).map(Self::Local),
            SessionKind::Computer => ComputerSession::from_stored(stored).map(Self::Computer),
            SessionKind::ArchiveComputer
            | SessionKind::ArchiveBoard
            | SessionKind::ArchiveClock => identity_from_stored(stored).map(Self::Archive),
        }
    }

    pub fn checked(self, kind: SessionKind) -> Result<SessionDocument, crate::refusal::Refusal> {
        let checked = match (kind, self) {
            (SessionKind::Analysis, Self::Analysis(session)) => {
                session.checked().map(Self::Analysis)
            }
            (SessionKind::Local, Self::Local(session)) => session.checked().map(Self::Local),
            (SessionKind::Computer, Self::Computer(session)) => {
                session.checked().map(Self::Computer)
            }
            (
                SessionKind::ArchiveComputer
                | SessionKind::ArchiveBoard
                | SessionKind::ArchiveClock,
                Self::Archive(identity),
            ) => kept_identity(identity).map(Self::Archive),
            _ => None,
        };
        checked.ok_or(crate::refusal::Refusal::SessionNotSavable)
    }

    pub fn stored(&self) -> serde_json::Result<Value> {
        match self {
            Self::Analysis(session) => serde_json::to_value(Versioned {
                version: ANALYSIS_VERSION,
                session,
            }),
            Self::Local(session) => serde_json::to_value(Versioned {
                version: LOCAL_VERSION,
                session,
            }),
            Self::Computer(session) => serde_json::to_value(Versioned {
                version: COMPUTER_VERSION,
                session,
            }),
            Self::Archive(_) => serde_json::to_value(self),
        }
    }
}

impl Serialize for SessionDocument {
    fn serialize<S: serde::Serializer>(&self, written: S) -> Result<S::Ok, S::Error> {
        SessionDocument::serialize(self, written)
    }
}

impl<'de> Deserialize<'de> for SessionDocument {
    fn deserialize<D: serde::Deserializer<'de>>(sent: D) -> Result<Self, D::Error> {
        let value = crate::decode::as_sent(sent)?;
        SessionDocument::deserialize(value)
            .map_err(|_| serde::de::Error::custom(crate::refusal::Refusal::SessionNotSavable))
    }
}

const ANALYSIS_VERSION: u8 = 1;
const LOCAL_VERSION: u8 = 1;
const COMPUTER_VERSION: u8 = 2;
const COMPUTER_VERSION_FROM_THE_STANDARD_START: u8 = 1;

const STANDARD_FEN_MAX: usize = 100;
const VARIANT_FEN_MAX: usize = 120;
const RESULT_REASON_MAX: usize = 80;
const IDENTITY_ID_MAX: usize = 80;
const SPARRING_DATABASE_MAX: usize = 40;
const SPARRING_PLAYER_MAX: usize = 200;

#[derive(Serialize)]
struct Versioned<'a, T> {
    version: u8,
    #[serde(flatten)]
    session: &'a T,
}

impl AnalysisSession {
    fn checked(self) -> Option<AnalysisSession> {
        let root = crate::tree::tree_from_pgn(&self.pgn)?;
        let path = path_within(&root, &self.path);
        Some(AnalysisSession { path, ..self })
    }

    fn from_stored(stored: &Value) -> Option<AnalysisSession> {
        let stored: StoredAnalysis = object(stored)?;
        if stored.version.0 != Some(f64::from(ANALYSIS_VERSION)) {
            return None;
        }
        AnalysisSession {
            pgn: stored.pgn.0?,
            path: stored.path.0.unwrap_or_default(),
            orientation: match stored.orientation.0.as_deref() {
                Some("black") => Color::Black,
                _ => Color::White,
            },
            study: stored.study.0.unwrap_or_default(),
            chapter: stored.chapter.0.unwrap_or_default(),
        }
        .checked()
    }
}

fn path_within(root: &TreeNode, path: &str) -> String {
    let mut moves: Vec<&str> = Vec::new();
    let mut node = root;
    if !path.is_empty() {
        for uci in path.split(' ') {
            let Some(next) = node.children.iter().find(|child| child.uci == uci) else {
                break;
            };
            moves.push(uci);
            node = next;
        }
    }
    moves.join(" ")
}

impl Default for LocalSession {
    fn default() -> LocalSession {
        LocalSession {
            setup: Setup::standard(),
            moves: Vec::new(),
            clock: None,
            times: None,
            result: None,
        }
    }
}

impl LocalSession {
    fn checked(self) -> Option<LocalSession> {
        if js::utf16_len(&self.setup.fen) > VARIANT_FEN_MAX {
            return None;
        }
        let moves = playable(&self.setup, self.moves)?;
        Some(LocalSession {
            moves,
            clock: self
                .clock
                .filter(|clock| keepable(clock.white) && keepable(clock.black)),
            times: self.times.map(kept_times),
            result: self.result.map(|end| GameEnd {
                reason: kept_reason(end.reason),
                winner: end.winner,
            }),
            setup: self.setup,
        })
    }

    fn from_stored(stored: &Value) -> Option<LocalSession> {
        let stored: StoredLocal = object(stored)?;
        if stored.version.0 != Some(f64::from(LOCAL_VERSION)) {
            return None;
        }
        LocalSession {
            setup: stored.setup.0?.setup()?,
            moves: stored.moves.0?,
            clock: stored.clock.0.and_then(|clock| {
                Some(LocalClock {
                    white: clock.white.0?.clock()?,
                    black: clock.black.0?.clock()?,
                })
            }),
            times: js::truthy(Some(&stored.times)).then(|| times_in(&stored.times)),
            result: stored.result.0.and_then(StoredResult::end),
        }
        .checked()
    }
}

impl Default for ComputerSession {
    fn default() -> ComputerSession {
        ComputerSession {
            moves: Vec::new(),
            ply: 0,
            level: EngineLevel::Club,
            color: Color::White,
            resigned: false,
            setup: Setup::standard(),
            clock: None,
            times: None,
            flagged: None,
            sparring: None,
            people: None,
        }
    }
}

impl ComputerSession {
    fn checked(self) -> Option<ComputerSession> {
        let setup = if fen_fits(&self.setup) {
            self.setup
        } else {
            Setup::standard()
        };
        let moves = playable(&setup, self.moves)?;
        let clock = self.clock.filter(|clock| keepable(*clock));
        Some(ComputerSession {
            ply: self.ply.min(moves.len()),
            times: clock.map(|_| {
                kept_times(self.times.unwrap_or(Times {
                    white: 0.0,
                    black: 0.0,
                }))
            }),
            sparring: self.sparring.filter(imitable),
            people: self
                .people
                .filter(|band| super::human::BANDS.contains(band)),
            clock,
            setup,
            moves,
            level: self.level,
            color: self.color,
            resigned: self.resigned,
            flagged: self.flagged,
        })
    }

    fn from_stored(stored: &Value) -> Option<ComputerSession> {
        let stored: StoredComputer = object(stored)?;
        let version = stored.version.0?;
        let from_its_setup = version == f64::from(COMPUTER_VERSION);
        if !from_its_setup && version != f64::from(COMPUTER_VERSION_FROM_THE_STANDARD_START) {
            return None;
        }
        let setup = stored
            .setup
            .0
            .and_then(StoredSetup::setup)
            .filter(|setup| from_its_setup && fen_fits(setup))
            .unwrap_or_else(Setup::standard);
        ComputerSession {
            moves: stored.moves.0?,
            ply: stored
                .ply
                .0
                .map_or(usize::MAX, |ply| ply.floor().max(0.0) as usize),
            level: EngineLevel::from_key(&stored.level.0?)?,
            color: color_named(stored.color.0.as_deref())?,
            resigned: stored.resigned.0 == Some(true),
            setup,
            clock: stored.clock.0.and_then(StoredClock::clock),
            times: Some(times_in(&stored.times)),
            flagged: color_named(stored.flagged.0.as_deref()),
            sparring: stored.sparring.0.and_then(StoredSparring::sparring),
            people: stored
                .people
                .0
                .filter(|people| people.fract() == 0.0)
                .map(|people| people as u32),
        }
        .checked()
    }
}

fn identity_from_stored(stored: &Value) -> Option<Identity> {
    let stored: StoredIdentity = object(stored)?;
    kept_identity(Identity {
        id: stored.id.0?,
        started_at: stored.started_at.0?,
    })
}

fn kept_identity(identity: Identity) -> Option<Identity> {
    let id_fits = !identity.id.is_empty() && js::utf16_len(&identity.id) <= IDENTITY_ID_MAX;
    (id_fits && identity.started_at.is_finite()).then_some(identity)
}

fn fen_fits(setup: &Setup) -> bool {
    let max = if setup.variant.standard_rules() {
        STANDARD_FEN_MAX
    } else {
        VARIANT_FEN_MAX
    };
    js::utf16_len(&setup.fen) <= max
}

fn playable(setup: &Setup, moves: Vec<String>) -> Option<Vec<String>> {
    let well_formed = moves.len() <= MAX_MOVES && moves.iter().all(|uci| patterns::uci_move(uci));
    let replayed = well_formed
        && crate::replay::replay_setup_count(setup.variant, &setup.fen, &moves)
            == Some(moves.len());
    replayed.then_some(moves)
}

fn keepable(clock: Clock) -> bool {
    clock.minutes.fract() == 0.0 && clock.increment.fract() == 0.0 && clock.fits()
}

fn kept_ms(ms: f64) -> f64 {
    if ms.is_finite() { ms.max(0.0) } else { 0.0 }
}

fn kept_times(times: Times) -> Times {
    Times {
        white: kept_ms(times.white),
        black: kept_ms(times.black),
    }
}

fn times_in(stored: &Value) -> Times {
    let side = |name: &str| {
        stored
            .get(name)
            .and_then(Value::as_f64)
            .map_or(0.0, kept_ms)
    };
    Times {
        white: side("white"),
        black: side("black"),
    }
}

fn color_named(name: Option<&str>) -> Option<Color> {
    match name {
        Some("white") => Some(Color::White),
        Some("black") => Some(Color::Black),
        _ => None,
    }
}

fn imitable(sparring: &Sparring) -> bool {
    let database = &sparring.database;
    let database_fits = !database.is_empty()
        && js::utf16_len(database) <= SPARRING_DATABASE_MAX
        && database
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let player_fits = js::utf16_len(&sparring.player) <= SPARRING_PLAYER_MAX
        && !sparring.player.trim().is_empty();
    database_fits && player_fits
}

#[derive(Deserialize)]
struct StoredAnalysis {
    #[serde(default)]
    version: Loose<f64>,
    #[serde(default)]
    pgn: Loose<String>,
    #[serde(default)]
    path: Loose<String>,
    #[serde(default)]
    orientation: Loose<String>,
    #[serde(default)]
    study: Loose<String>,
    #[serde(default)]
    chapter: Loose<String>,
}

#[derive(Deserialize)]
struct StoredSetup {
    #[serde(default)]
    variant: Loose<String>,
    #[serde(default)]
    fen: Loose<String>,
}

impl StoredSetup {
    fn setup(self) -> Option<Setup> {
        Some(Setup {
            variant: Variant::from_key(&self.variant.0?)?,
            fen: self.fen.0?,
        })
    }
}

#[derive(Deserialize)]
struct StoredClock {
    #[serde(default)]
    minutes: Loose<f64>,
    #[serde(default)]
    increment: Loose<f64>,
}

impl StoredClock {
    fn clock(self) -> Option<Clock> {
        Some(Clock {
            minutes: self.minutes.0?,
            increment: self.increment.0?,
        })
    }
}

#[derive(Deserialize)]
struct StoredLocalClock {
    #[serde(default)]
    white: Object<StoredClock>,
    #[serde(default)]
    black: Object<StoredClock>,
}

#[derive(Deserialize)]
struct StoredResult {
    #[serde(default)]
    winner: Loose<String>,
    #[serde(default)]
    reason: Loose<Value>,
}

fn kept_reason(reason: crate::said::Said) -> crate::said::Said {
    match reason.data_text() {
        Some(text) => crate::said::Said::data(js::slice_utf16(text, RESULT_REASON_MAX)),
        None => reason,
    }
}

impl StoredResult {
    fn end(self) -> Option<GameEnd> {
        let reason = match self.reason.0? {
            Value::String(text) => crate::records::games::recorded(&text),
            written => serde_json::from_value(written).ok()?,
        };
        Some(GameEnd {
            reason,
            winner: color_named(self.winner.0.as_deref()),
        })
    }
}

#[derive(Deserialize)]
struct StoredLocal {
    #[serde(default)]
    version: Loose<f64>,
    #[serde(default)]
    setup: Object<StoredSetup>,
    #[serde(default)]
    moves: Loose<Vec<String>>,
    #[serde(default)]
    clock: Object<StoredLocalClock>,
    #[serde(default)]
    times: Value,
    #[serde(default)]
    result: Object<StoredResult>,
}

#[derive(Deserialize)]
struct StoredSparring {
    #[serde(default)]
    database: Loose<String>,
    #[serde(default)]
    player: Loose<String>,
}

impl StoredSparring {
    fn sparring(self) -> Option<Sparring> {
        Some(Sparring {
            database: self.database.0?,
            player: self.player.0?,
        })
    }
}

#[derive(Deserialize)]
struct StoredComputer {
    #[serde(default)]
    version: Loose<f64>,
    #[serde(default)]
    setup: Object<StoredSetup>,
    #[serde(default)]
    moves: Loose<Vec<String>>,
    #[serde(default)]
    ply: Loose<f64>,
    #[serde(default)]
    level: Loose<String>,
    #[serde(default)]
    color: Loose<String>,
    #[serde(default)]
    resigned: Loose<bool>,
    #[serde(default)]
    clock: Object<StoredClock>,
    #[serde(default)]
    times: Value,
    #[serde(default)]
    flagged: Loose<String>,
    #[serde(default)]
    sparring: Object<StoredSparring>,
    #[serde(default)]
    people: Loose<f64>,
}

#[derive(Deserialize)]
struct StoredIdentity {
    #[serde(default)]
    id: Loose<String>,
    #[serde(default, rename = "startedAt")]
    started_at: Loose<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct Sessions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis: Option<AnalysisSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<LocalSession>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<ComputerSession>,
    #[serde(
        rename = "archive:computer",
        default,
        skip_serializing_if = "Option::is_none",
        with = "whole"
    )]
    #[schemars(with = "Option<Identity>")]
    pub archive_computer: Option<Identity>,
    #[serde(
        rename = "archive:board",
        default,
        skip_serializing_if = "Option::is_none",
        with = "whole"
    )]
    #[schemars(with = "Option<Identity>")]
    pub archive_board: Option<Identity>,
    #[serde(
        rename = "archive:clock",
        default,
        skip_serializing_if = "Option::is_none",
        with = "whole"
    )]
    #[schemars(with = "Option<Identity>")]
    pub archive_clock: Option<Identity>,
}

impl Sessions {
    pub fn insert(&mut self, kind: SessionKind, document: SessionDocument) {
        match (kind, document) {
            (SessionKind::Analysis, SessionDocument::Analysis(session)) => {
                self.analysis = Some(session);
            }
            (SessionKind::Local, SessionDocument::Local(session)) => self.local = Some(session),
            (SessionKind::Computer, SessionDocument::Computer(session)) => {
                self.computer = Some(session);
            }
            (SessionKind::ArchiveComputer, SessionDocument::Archive(identity)) => {
                self.archive_computer = Some(identity);
            }
            (SessionKind::ArchiveBoard, SessionDocument::Archive(identity)) => {
                self.archive_board = Some(identity);
            }
            (SessionKind::ArchiveClock, SessionDocument::Archive(identity)) => {
                self.archive_clock = Some(identity);
            }
            _ => {}
        }
    }

    pub fn take_identity(&mut self, kind: HistoryKind) -> Option<Identity> {
        match kind {
            HistoryKind::Computer => self.archive_computer.take(),
            HistoryKind::Board => self.archive_board.take(),
            HistoryKind::Clock => self.archive_clock.take(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    fn sent(kind: SessionKind, sent: Value) -> Result<SessionDocument, String> {
        let typed: SessionDocument = serde_json::from_value(sent).map_err(|e| e.to_string())?;
        typed.checked(kind).map_err(String::from)
    }

    fn kept(kind: SessionKind, session: SessionDocument) -> SessionDocument {
        let checked = session.checked(kind).expect("a session of its kind");
        let stored = checked.stored().expect("stored");
        let written = serde_json::to_value(&checked).expect("JSON");
        let mut unversioned = stored.clone();
        if let Value::Object(fields) = &mut unversioned {
            fields.shift_remove("version");
        }
        assert_eq!(unversioned, written, "{kind:?}");
        let read = SessionDocument::from_stored(kind, &stored).expect("reads back");
        assert_eq!(read, checked, "{kind:?}");
        let again: SessionDocument = serde_json::from_value(written).expect("reads back");
        assert_eq!(again, checked, "{kind:?}");
        checked
    }

    fn analysis(pgn: &str, path: &str) -> SessionDocument {
        SessionDocument::Analysis(AnalysisSession {
            pgn: pgn.into(),
            path: path.into(),
            orientation: Color::Black,
            study: "s".into(),
            chapter: "c".into(),
        })
    }

    fn computer(moves: &[&str]) -> ComputerSession {
        ComputerSession {
            moves: moves.iter().map(|m| (*m).to_string()).collect(),
            ply: moves.len(),
            ..ComputerSession::default()
        }
    }

    #[test]
    fn every_kind_is_stored_with_its_version_and_read_back_as_kept() {
        let kept_analysis = kept(SessionKind::Analysis, analysis("1. e4 e5 *", "e2e4 c7c5"));
        let SessionDocument::Analysis(session) = kept_analysis else {
            panic!("an analysis");
        };
        assert_eq!(session.path, "e2e4");
        let local = sent(
            SessionKind::Local,
            json!({
                "setup": { "variant": "standard", "fen": START }, "moves": ["e2e4"],
                "clock": { "white": { "minutes": 5, "increment": 3 },
                           "black": { "minutes": 5, "increment": 3 } },
                "times": { "white": 300000, "black": 299876.5 },
                "result": { "winner": "black", "reason": "x".repeat(90) },
            }),
        )
        .expect("a local game");
        let SessionDocument::Local(local) = kept(SessionKind::Local, local) else {
            panic!("a local game");
        };
        assert!(local.clock.is_some());
        assert_eq!(
            local
                .result
                .and_then(|end| end.reason.data_text().map(str::len)),
            Some(80)
        );
        let mut timed = computer(&["e2e4", "e7e5"]);
        timed.ply = 9;
        timed.clock = Some(Clock {
            minutes: 3.0,
            increment: 2.0,
        });
        let SessionDocument::Computer(timed) =
            kept(SessionKind::Computer, SessionDocument::Computer(timed))
        else {
            panic!("a computer game");
        };
        assert_eq!(timed.ply, 2);
        assert_eq!(
            timed.times,
            Some(Times {
                white: 0.0,
                black: 0.0
            })
        );
        for kind in [
            SessionKind::ArchiveComputer,
            SessionKind::ArchiveBoard,
            SessionKind::ArchiveClock,
        ] {
            let identity = SessionDocument::Archive(Identity {
                id: "game-1".into(),
                started_at: 5.0,
            });
            assert_eq!(
                identity.stored().expect("stored"),
                json!({ "id": "game-1", "startedAt": 5 })
            );
            kept(kind, identity);
        }
    }

    #[test]
    fn a_session_of_another_kind_cannot_be_saved() {
        let refused = Err(crate::refusal::Refusal::SessionNotSavable);
        let game = SessionDocument::Computer(computer(&[]));
        assert_eq!(game.clone().checked(SessionKind::Local), refused);
        assert_eq!(game.checked(SessionKind::ArchiveBoard), refused);
        assert_eq!(
            analysis("1. e5 *", "").checked(SessionKind::Analysis),
            refused
        );
        let nameless = SessionDocument::Archive(Identity {
            id: String::new(),
            started_at: 1.0,
        });
        assert_eq!(nameless.checked(SessionKind::ArchiveClock), refused);
    }

    #[test]
    fn a_stored_computer_session_resumes_its_game() {
        let stored = json!({
            "version": 2,
            "moves": ["e2e4", "e7e5"], "ply": 1, "level": "club", "color": "black",
            "resigned": true, "setup": { "variant": "standard", "fen": START },
            "clock": { "minutes": 3, "increment": 2 }, "times": { "white": 1, "black": 2.5 },
            "flagged": "white",
        });
        let session = SessionDocument::from_stored(SessionKind::Computer, &stored)
            .expect("a computer session");
        assert_eq!(session.stored().unwrap(), stored);
        assert_eq!(
            SessionDocument::from_stored(SessionKind::Computer, &json!("no")),
            None
        );
    }

    #[test]
    fn sessions_stored_by_earlier_releases_read_by_their_rules() {
        let read = |kind: SessionKind, stored: Value| {
            SessionDocument::from_stored(kind, &stored)
                .map(|session| serde_json::to_value(session).expect("JSON"))
        };
        assert_eq!(
            read(
                SessionKind::Computer,
                json!({ "version": 1, "moves": ["e2e4"], "level": "max", "color": "white",
                        "setup": { "variant": "atomic", "fen": "8/8/8/8/8/8/8/8 w - - 0 1" },
                        "ply": -3.5, "clock": { "minutes": 1, "increment": 0 }, "times": "x" }),
            ),
            Some(json!({
                "moves": ["e2e4"], "ply": 0, "level": "max", "color": "white", "resigned": false,
                "setup": { "variant": "standard", "fen": START },
                "clock": { "minutes": 1, "increment": 0 }, "times": { "white": 0, "black": 0 },
                "flagged": null,
            }))
        );
        assert_eq!(
            read(
                SessionKind::Local,
                json!({ "version": 1, "setup": { "variant": "standard", "fen": START },
                        "moves": [], "times": [], "clock": { "white": { "minutes": 1.5,
                        "increment": 0 }, "black": { "minutes": 1, "increment": 0 } },
                        "result": { "winner": "nobody", "reason": "Agreed" } }),
            ),
            Some(json!({
                "setup": { "variant": "standard", "fen": START }, "moves": [], "clock": null,
                "times": { "white": 0, "black": 0 },
                "result": { "reason": "Agreed" },
            }))
        );
        assert_eq!(
            read(
                SessionKind::Analysis,
                json!({ "version": 1, "pgn": "1. d4 *", "path": 7, "orientation": "north" }),
            ),
            Some(
                json!({ "pgn": "1. d4 *", "path": "", "orientation": "white", "study": "",
                         "chapter": "" })
            )
        );
        for (kind, stored) in [
            (
                SessionKind::Local,
                json!({ "version": 2, "setup": {}, "moves": [] }),
            ),
            (
                SessionKind::Analysis,
                json!({ "version": "1", "pgn": "1. d4 *" }),
            ),
            (
                SessionKind::Computer,
                json!({ "version": 1.5, "moves": [], "level": "max",
                                            "color": "white" }),
            ),
            (
                SessionKind::Computer,
                json!({ "version": 2, "moves": [], "level": "max",
                                            "color": ["white"] }),
            ),
            (
                SessionKind::ArchiveBoard,
                json!([{ "id": "g", "startedAt": 1 }]),
            ),
        ] {
            assert_eq!(read(kind, stored.clone()), None, "{stored}");
        }
    }

    #[test]
    fn a_computer_game_in_a_variant_is_kept_by_its_rules() {
        let session = |variant: &str, fen: &str| {
            json!({
                "setup": { "variant": variant, "fen": fen },
                "moves": ["e2e4", "d7d5", "e4d5", "d8d5", "P@e3"],
                "ply": 5, "level": "club", "color": "white", "resigned": false,
                "clock": null, "times": null, "flagged": null,
            })
        };
        let zh = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
        let Ok(SessionDocument::Computer(kept)) =
            sent(SessionKind::Computer, session("crazyhouse", zh))
        else {
            panic!("a Crazyhouse game is kept");
        };
        assert_eq!(kept.setup.variant, Variant::Crazyhouse);
        assert_eq!(kept.moves.len(), 5);
        assert_eq!(
            sent(SessionKind::Computer, session("standard", START)),
            Err(crate::refusal::Refusal::SessionNotSavable.into())
        );
    }

    #[test]
    fn a_computer_game_keeps_its_opponent() {
        let opponent = |sparring: Option<Sparring>, people: Option<u32>| {
            let game = ComputerSession {
                sparring,
                people,
                ..computer(&["d2d4"])
            };
            let Ok(SessionDocument::Computer(kept)) =
                SessionDocument::Computer(game).checked(SessionKind::Computer)
            else {
                panic!("a computer game");
            };
            (kept.sparring, kept.people)
        };
        let sparring = |database: &str, player: &str| Sparring {
            database: database.into(),
            player: player.into(),
        };
        let carlsen = sparring("player-lichess-carlsen", "Carlsen");
        assert_eq!(opponent(Some(carlsen.clone()), None), (Some(carlsen), None));
        assert_eq!(opponent(None, Some(1600)), (None, Some(1600)));
        assert_eq!(opponent(None, Some(1500)), (None, None));
        assert_eq!(
            opponent(Some(sparring("Not An Id", "Carlsen")), None),
            (None, None)
        );
        assert_eq!(
            opponent(Some(sparring("player-x", " ")), None),
            (None, None)
        );
        let stored = |people: Value| {
            let stored = json!({ "version": 2, "moves": [], "level": "club", "color": "white",
                                 "people": people });
            match SessionDocument::from_stored(SessionKind::Computer, &stored) {
                Some(SessionDocument::Computer(game)) => game.people,
                _ => panic!("a computer game"),
            }
        };
        assert_eq!(stored(json!(1600)), Some(1600));
        assert_eq!(stored(json!(1600.0)), Some(1600));
        assert_eq!(stored(json!("1600")), None);
        assert_eq!(stored(json!(1600.5)), None);
    }

    #[test]
    fn a_variant_fen_may_run_longer_than_a_standard_one() {
        let stored = |variant: &str, fen: &str| {
            let stored = json!({
                "version": 2, "setup": { "variant": variant, "fen": fen },
                "moves": [], "level": "club", "color": "white",
            });
            match SessionDocument::from_stored(SessionKind::Computer, &stored) {
                Some(SessionDocument::Computer(game)) => game.setup,
                _ => panic!("a computer game"),
            }
        };
        let zh = "r1b1k1n1/p1p1p1p1/1p1p1p1p/n1b1q1r1/N1B1Q1R1/1P1P1P1P/P1P1P1P1/R1B1K1N1\
                  [PPPPPPPPNNBBRRQQppppppppnnbbrrqq] w - - 0 1";
        assert!((101..=120).contains(&zh.len()), "{}", zh.len());
        assert_eq!(stored("crazyhouse", zh).fen, zh);
        assert_eq!(stored("standard", &"x".repeat(110)), Setup::standard());
    }

    #[test]
    fn a_game_holds_1024_moves_at_most() {
        let shuffle = |count: usize| {
            ["g1f3", "g8f6", "f3g1", "f6g8"]
                .iter()
                .cycle()
                .take(count)
                .map(|m| (*m).to_string())
                .collect::<Vec<_>>()
        };
        let setup = Setup::standard();
        assert_eq!(
            playable(&setup, shuffle(1024)).map(|moves| moves.len()),
            Some(1024)
        );
        assert_eq!(playable(&setup, shuffle(1025)), None);
    }
}
