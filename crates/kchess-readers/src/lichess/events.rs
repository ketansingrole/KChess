use serde_json::{Map, Value};

use kchess_domain::said::{self, Said};
use kchess_domain::{js, rules};

const UNREADABLE: Said = said::LICHESS_SENT_AN_UNREADABLE_GAME_EVENT;
const INVALID_MOVES: Said = said::LICHESS_SENT_AN_INVALID_MOVE_LIST;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    GameState,
    GameFull,
    GameStart,
    GameFinish,
    OpponentGone,
    ChatLine,
    Challenge,
    ChallengeCanceled,
    ChallengeDeclined,
}

impl EventKind {
    pub const ALL: [(EventKind, &'static str); 9] = [
        (EventKind::GameState, "gameState"),
        (EventKind::GameFull, "gameFull"),
        (EventKind::GameStart, "gameStart"),
        (EventKind::GameFinish, "gameFinish"),
        (EventKind::OpponentGone, "opponentGone"),
        (EventKind::ChatLine, "chatLine"),
        (EventKind::Challenge, "challenge"),
        (EventKind::ChallengeCanceled, "challengeCanceled"),
        (EventKind::ChallengeDeclined, "challengeDeclined"),
    ];

    pub fn from_key(key: &str) -> Option<EventKind> {
        EventKind::ALL
            .iter()
            .find(|(_, name)| *name == key)
            .map(|(kind, _)| *kind)
    }

    pub fn of(event: &Value) -> Option<EventKind> {
        event["type"].as_str().and_then(EventKind::from_key)
    }

    pub fn is_challenge(self) -> bool {
        matches!(
            self,
            EventKind::Challenge | EventKind::ChallengeCanceled | EventKind::ChallengeDeclined
        )
    }
}

enum Check {
    Str(usize),
    Id,
    Num,
    Clock,
    Bool,
    Pick(&'static [&'static str]),
    Nullable(&'static Check),
    Object(&'static [Field]),
}

struct Field {
    key: &'static str,
    required: bool,
    check: Check,
}

const fn req(key: &'static str, check: Check) -> Field {
    Field {
        key,
        required: true,
        check,
    }
}

const fn opt(key: &'static str, check: Check) -> Field {
    Field {
        key,
        required: false,
        check,
    }
}

const PLAYER: &[Field] = &[
    opt("id", Check::Str(usize::MAX)),
    opt("name", Check::Str(usize::MAX)),
    opt("rating", Check::Num),
    opt("title", Check::Nullable(&Check::Str(8))),
    opt("aiLevel", Check::Num),
];

const GAME_OPPONENT: &[Field] = &[
    opt("username", Check::Str(usize::MAX)),
    opt("id", Check::Nullable(&Check::Str(usize::MAX))),
];

const GAME: &[Field] = &[
    req("gameId", Check::Id),
    opt("color", Check::Pick(&["white", "black"])),
    opt("opponent", Check::Object(GAME_OPPONENT)),
];

const EXPIRATION: &[Field] = &[
    req("idleMillis", Check::Clock),
    req("millisToMove", Check::Clock),
];

const STATE: &[Field] = &[
    req("moves", Check::Str(10_000)),
    req("status", Check::Str(usize::MAX)),
    opt("wtime", Check::Clock),
    opt("btime", Check::Clock),
    opt("winc", Check::Clock),
    opt("binc", Check::Clock),
    opt("winner", Check::Pick(&["white", "black"])),
    opt("wdraw", Check::Bool),
    opt("bdraw", Check::Bool),
    opt("wtakeback", Check::Bool),
    opt("btakeback", Check::Bool),
    opt("expiration", Check::Object(EXPIRATION)),
];

const CLOCK_OBJECT: &[Field] = &[opt("initial", Check::Clock), opt("increment", Check::Clock)];

const FULL: &[Field] = &[
    req("id", Check::Id),
    req("white", Check::Object(PLAYER)),
    req("black", Check::Object(PLAYER)),
    opt("variant", Check::Object(&[req("key", Check::Str(30))])),
    opt("speed", Check::Str(20)),
    opt("initialFen", Check::Str(120)),
    opt("clock", Check::Nullable(&Check::Object(CLOCK_OBJECT))),
    opt("daysPerTurn", Check::Clock),
    opt("tournamentId", Check::Str(20)),
    req("state", Check::Object(STATE)),
];

const CHALLENGE: &[Field] = &[req("challenge", Check::Object(&[req("id", Check::Id)]))];

const GAME_EVENT: &[Field] = &[req("game", Check::Object(GAME))];

const OPPONENT_GONE: &[Field] = &[
    req("gone", Check::Bool),
    opt("claimWinInSeconds", Check::Clock),
];

const CHAT_LINE: &[Field] = &[
    req("username", Check::Str(40)),
    req("text", Check::Str(400)),
    req("room", Check::Str(usize::MAX)),
];

fn entries_of_type(kind: EventKind) -> &'static [Field] {
    match kind {
        EventKind::GameState => STATE,
        EventKind::GameFull => FULL,
        EventKind::GameStart | EventKind::GameFinish => GAME_EVENT,
        EventKind::OpponentGone => OPPONENT_GONE,
        EventKind::ChatLine => CHAT_LINE,
        EventKind::Challenge | EventKind::ChallengeCanceled | EventKind::ChallengeDeclined => {
            CHALLENGE
        }
    }
}

fn entries(input: &Value) -> Option<Map<String, Value>> {
    match input {
        Value::Object(map) => Some(map.clone()),
        Value::Array(items) => Some(
            items
                .iter()
                .enumerate()
                .map(|(i, item)| (i.to_string(), item.clone()))
                .collect(),
        ),
        _ => None,
    }
}

fn object(input: &Value, fields: &[Field]) -> Option<Map<String, Value>> {
    let entries = entries(input)?;
    let mut out = Map::new();
    for field in fields {
        match entries.get(field.key) {
            Some(value) => {
                out.insert(field.key.to_string(), check(value, &field.check)?);
            }
            None if field.required => return None,
            None => {}
        }
    }
    for (key, value) in &entries {
        if !fields.iter().any(|field| field.key == key.as_str()) {
            out.insert(key.clone(), value.clone());
        }
    }
    Some(out)
}

fn check(value: &Value, schema: &Check) -> Option<Value> {
    let accepted = |ok: bool| ok.then(|| value.clone());
    match schema {
        Check::Str(max) => accepted(
            value
                .as_str()
                .is_some_and(|text| js::utf16_len(text) <= *max),
        ),
        Check::Id => accepted(value.as_str().is_some_and(is_game_id)),
        Check::Num => accepted(value.is_number()),
        Check::Clock => accepted(value.as_f64().is_some_and(|n| n >= 0.0)),
        Check::Bool => accepted(value.is_boolean()),
        Check::Pick(options) => {
            accepted(value.as_str().is_some_and(|text| options.contains(&text)))
        }
        Check::Nullable(inner) => {
            if value.is_null() {
                Some(Value::Null)
            } else {
                check(value, inner)
            }
        }
        Check::Object(fields) => object(value, fields).map(Value::Object),
    }
}

pub fn validate(raw: &Value) -> Result<Option<Value>, Said> {
    let Value::Object(map) = raw else {
        return Ok(None);
    };
    let Some(kind) = map.get("type") else {
        return Ok(None);
    };
    if EventKind::from_key(&js::to_string(Some(kind))).is_none() {
        return Ok(None);
    }
    let fields = kind
        .as_str()
        .and_then(EventKind::from_key)
        .map(entries_of_type)
        .ok_or(UNREADABLE)?;
    let event = object(raw, fields).ok_or(UNREADABLE)?;
    let moves = match kind.as_str() {
        Some("gameState") => event.get("moves"),
        Some("gameFull") => event.get("state").and_then(|state| state.get("moves")),
        _ => None,
    };
    if let Some(moves) = moves
        .and_then(Value::as_str)
        .filter(|moves| !moves.is_empty())
        && !moves_are_valid(moves)
    {
        return Err(INVALID_MOVES);
    }
    Ok(Some(Value::Object(event)))
}

fn moves_are_valid(moves: &str) -> bool {
    let trimmed = js::trim(moves);
    !trimmed.is_empty()
        && trimmed
            .split(js::is_space)
            .filter(|token| !token.is_empty())
            .all(|token| rules::is_uci_text(token) || rules::is_drop_text(token))
}

fn is_game_id(text: &str) -> bool {
    (8..=12).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn game_state_moves_are_checked_as_uci_or_drops() {
        let state =
            |moves: &str| json!({ "type": "gameState", "moves": moves, "status": "started" });
        assert!(
            validate(&state("e2e4 e7e5 e7e8q a7a8k P@e4"))
                .unwrap()
                .is_some()
        );
        assert!(validate(&state("")).unwrap().is_some());
        assert_eq!(validate(&state("e2e4 garbage")).unwrap_err(), INVALID_MOVES);
        assert_eq!(validate(&state("   ")).unwrap_err(), INVALID_MOVES);
    }

    #[test]
    fn unknown_or_untyped_events_are_ignored() {
        assert_eq!(validate(&json!({ "type": "futureEvent" })).unwrap(), None);
        assert_eq!(validate(&json!(["gameState"])).unwrap(), None);
        assert_eq!(validate(&json!({ "moves": "e2e4" })).unwrap(), None);
    }

    #[test]
    fn a_game_against_the_lichess_ai_starts_with_a_null_opponent_id() {
        let start = json!({
            "type": "gameStart",
            "game": {
                "gameId": "Abcdefgh",
                "color": "white",
                "opponent": { "id": null, "username": "A.I. level 3", "ai": 3 },
            },
        });
        assert!(validate(&start).unwrap().is_some());
    }

    #[test]
    fn arrays_read_as_objects_and_optional_keys_reject_null() {
        let full = json!({
            "type": "gameFull",
            "id": "Abcdefgh1",
            "white": [],
            "black": {},
            "state": { "moves": "", "status": "started" },
        });
        let event = validate(&full).unwrap().unwrap();
        assert_eq!(event["white"], json!({}));
        let bad_speed = json!({
            "type": "gameFull",
            "id": "Abcdefgh1",
            "white": {},
            "black": {},
            "speed": null,
            "state": { "moves": "", "status": "started" },
        });
        assert_eq!(validate(&bad_speed).unwrap_err(), UNREADABLE);
    }
}
