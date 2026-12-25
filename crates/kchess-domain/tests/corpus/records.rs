use serde_json::{Value, json};
use shakmaty::variant::VariantPosition;

use super::side;
use kchess_domain::records::accounts::{ListedAccount, connected_account_index};
use kchess_domain::records::review::Score;
use kchess_domain::records::{context, games, ratings, review, studies, time_control};
use kchess_domain::rules;
use kchess_domain::{color, js};

use super::{Out, arg};

fn list<'a>(args: &'a [Value], i: usize, name: &str) -> Result<&'a [Value], String> {
    arg(args, i)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{name} must be a list"))
}

fn setup_position(value: Option<&Value>) -> Result<VariantPosition, String> {
    let setup = value
        .and_then(Value::as_object)
        .ok_or("setup must be an object")?;
    let variant = setup
        .get("variant")
        .and_then(Value::as_str)
        .ok_or("setup.variant")?;
    let fen = setup
        .get("fen")
        .and_then(Value::as_str)
        .ok_or("setup.fen")?;
    rules::setup_start(super::variant(variant)?, fen)
        .ok_or_else(|| "setup is not a legal position".into())
}

fn text_of(args: &[Value], i: usize) -> String {
    js::to_string(arg(args, i))
}

fn texts_of(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| {
            if item.is_null() {
                String::new()
            } else {
                js::to_string(Some(item))
            }
        })
        .collect()
}

fn played(value: Option<&Value>) -> kchess_domain::library::PlayedGame {
    let value = value.unwrap_or(&Value::Null);
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    kchess_domain::library::PlayedGame {
        id: text("id"),
        source: kchess_domain::misc::constants::HistoryKind::from_key(&text("source"))
            .unwrap_or(kchess_domain::misc::constants::HistoryKind::Board),
        started_at: 0.0,
        updated_at: 0.0,
        white: text("white"),
        black: text("black"),
        result: kchess_domain::result::GameResult::from_key(&text("result"))
            .unwrap_or(kchess_domain::result::GameResult::Unknown),
        reason: text("reason"),
        finished: !js::falsy(value.get("finished")),
        setup: kchess_domain::variant::Setup::standard(),
        moves: Vec::new(),
        time_control: text("timeControl"),
        clock_summary: None,
    }
}

fn str_or_empty(args: &[Value], i: usize) -> &str {
    arg(args, i).and_then(Value::as_str).unwrap_or_default()
}

fn whole(n: f64) -> Value {
    json!(n as i64)
}

pub fn call(method: &str, args: &[Value]) -> Option<Out> {
    let minutes = || js::to_number(arg(args, 0));
    let increment = || js::to_number(arg(args, 1));
    Some(match method {
        "reviewKey" => list(args, 1, "moves").and_then(|moves| {
            let variant = arg(args, 2)
                .and_then(Value::as_str)
                .map(super::variant)
                .transpose()?;
            Ok(json!(review::review_key(
                &text_of(args, 0),
                &texts_of(moves),
                variant
            )))
        }),
        "endEval" => Ok(
            match review::end_eval(str_or_empty(args, 0), str_or_empty(args, 1)) {
                Score::Mate(n) => json!({ "mate": whole(n) }),
                Score::Cp(n) => json!({ "cp": whole(n) }),
            },
        ),
        "normalizeRatingKey" => Ok(json!(ratings::normalize_rating_key(str_or_empty(args, 0)))),
        "ratingDisplayName" => Ok(json!(ratings::rating_display_name(str_or_empty(args, 0)))),
        "isPuzzleHistory" => Ok(json!(ratings::is_puzzle_history(str_or_empty(args, 0)))),
        "ratingDisplayNames" => Ok(Value::Object(
            kchess_domain::records::RATING_DISPLAY_NAMES
                .iter()
                .map(|(key, label)| ((*key).to_string(), json!(label)))
                .collect(),
        )),
        "summarizeStudy" => arg(args, 0)
            .and_then(Value::as_str)
            .map(|pgn| Ok(json!(studies::summarize_study(pgn))))
            .unwrap_or_else(|| Err("pgn must be a string".into())),
        "opponent" => Ok(json!(color::name(!side(str_or_empty(args, 0))))),
        "boardResult" => setup_position(arg(args, 0)).and_then(|pos| {
            let variant = super::variant(arg(args, 1).and_then(Value::as_str).unwrap_or(""))?;
            let draw = arg(args, 2)
                .filter(|draw| !js::falsy(Some(draw)))
                .map(|draw| js::to_string(Some(draw)));
            let draw = draw.map(|draw| games::recorded(&draw));
            let end = games::board_result(&pos, variant, draw.as_ref());
            let mut value = serde_json::to_value(&end).map_err(|e| e.to_string())?;
            if let Some(end) = &end {
                value["reason"] = serde_json::json!(end.reason.english());
            }
            Ok(value)
        }),
        "timeoutWinner" => setup_position(arg(args, 0)).map(|pos| {
            json!(games::timeout_winner(&pos, side(str_or_empty(args, 1))).map(color::name))
        }),
        "pgnResult" => Ok(json!(kchess_domain::result::GameResult::from(
            games::Outcome::of(
                !js::falsy(arg(args, 0)),
                arg(args, 1)
                    .and_then(Value::as_str)
                    .and_then(color::from_name)
            )
        ))),
        "isGameInProgress" => Ok(json!(games::is_game_in_progress(arg(args, 0)))),
        "archivedPlayerSide" => Ok(json!(played(arg(args, 0)).player_side().map(color::name))),
        "archivedOutcome" => Ok(json!(played(arg(args, 0)).outcome())),
        "totalSeconds" => Ok(json!(time_control::total_seconds(minutes(), increment()))),
        "perfFor" => Ok(json!(time_control::perf_for(minutes(), increment()))),
        "canBoardSeek" => Ok(json!(time_control::can_board_seek(minutes(), increment()))),
        "canDirectChallenge" => Ok(json!(time_control::can_direct_challenge(
            minutes(),
            increment()
        ))),
        "canPlayOnline" => Ok(json!(time_control::can_play_online(
            minutes(),
            increment(),
            !js::falsy(arg(args, 2))
        ))),
        "connectedAccountIndex" => list(args, 0, "accounts").map(|accounts| {
            let listed: Vec<ListedAccount> = accounts
                .iter()
                .map(|account| ListedAccount {
                    username: account.get("username").and_then(Value::as_str),
                    connected: !js::falsy(account.get("connected")),
                })
                .collect();
            json!(connected_account_index(
                &listed,
                arg(args, 1).and_then(Value::as_str)
            ))
        }),
        "analysisContext" => match arg(args, 1) {
            None => Ok(Value::String(format!("{}|", text_of(args, 0)))),
            Some(Value::Array(moves)) => Ok(Value::String(context::analysis_context(
                &text_of(args, 0),
                &texts_of(moves),
            ))),
            Some(_) => Err("moves must be a list".into()),
        },
        _ => return None,
    })
}
