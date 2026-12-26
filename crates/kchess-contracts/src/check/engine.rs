use kchess_domain::replay;
use kchess_domain::variant::Variant;

use super::*;
use crate::types::{
    AnalysisRequest, AnalysisRequestFields, BestMoveOptions, BestMoveOptionsFields,
};

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LichessEngineId(String);

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct LichessEngineName(String);

impl TryFrom<Value> for LichessEngineId {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        const INVALID: crate::said::Said = crate::said::CHECK_INVALID_ENGINE;
        let text: String = decode(value, |_| Some(INVALID))?;
        let valid = text.strip_prefix("eei_").is_some_and(|rest| {
            (1..=32).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric())
        });
        if !valid {
            return Err(INVALID);
        }
        Ok(LichessEngineId(text))
    }
}

impl TryFrom<Value> for LichessEngineName {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let text: String = decode(value, |_| Some(crate::said::CHECK_INVALID_NAME))?;
        let text = js::trim(&text);
        min_chars(
            text,
            3,
            Some(crate::said::CHECK_NAMES_ARE_3_CHARACTERS_OR_MORE),
            "",
        )?;
        max_chars(
            text,
            200,
            Some(crate::said::CHECK_NAMES_ARE_200_CHARACTERS_AT_MOST),
            "",
        )?;
        Ok(LichessEngineName(text.to_owned()))
    }
}

const LINES: Msg = Some(crate::said::CHECK_INVALID_NUMBER_OF_ENGINE_LINES);
const THINK_TIME: Msg = Some(crate::said::CHECK_INVALID_THINK_TIME);

impl TryFrom<Value> for BestMoveOptions {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        if value.is_null() {
            return Ok(BestMoveOptions::default());
        }
        let mut options: BestMoveOptionsFields = decode(value, |keys| match keys {
            ["fen"] => Some(crate::said::CHECK_INVALID_POSITION),
            ["movetime"] => THINK_TIME,
            ["variant"] => Some(crate::said::CHECK_INVALID_VARIANT),
            _ => Some(crate::said::CHECK_INVALID_ENGINE_OPTIONS),
        })?;
        if let Some(variant) = other_variant(options.variant) {
            let position = options
                .fen
                .as_deref()
                .ok_or(crate::said::CHECK_INVALID_POSITION)?;
            max_chars(
                position,
                120,
                Some(crate::said::CHECK_INVALID_POSITION),
                "fen",
            )?;
            if kchess_domain::rules::setup_start(variant, position).is_none() {
                return Err(crate::said::CHECK_INVALID_POSITION);
            }
        } else {
            options.variant = None;
            if let Some(position) = &options.fen {
                fen(
                    position,
                    None,
                    Some(crate::said::CHECK_INVALID_POSITION),
                    "fen",
                )?;
                engine_position(position)?;
            }
        }
        if let Some(movetime) = options.movetime {
            within(movetime, 50, 5000, THINK_TIME, "")?;
        }
        Ok(BestMoveOptions(options))
    }
}

fn variant_analysis_position(
    request: &AnalysisRequestFields,
    variant: Variant,
) -> Result<(), Refusal> {
    for text in std::iter::once(&request.fen).chain(request.root_fen.as_ref()) {
        max_chars(text, 120, None, "fen")?;
    }
    let root = request.root_fen.as_deref().unwrap_or(&request.fen);
    let moves = request.moves.as_deref().unwrap_or_default();
    if moves.len() > 600 {
        return Err(crate::said::CHECK_INVALID_MOVE_LIST);
    }
    let replay =
        replay::replay_setup(variant, root, moves).ok_or(crate::said::CHECK_INVALID_POSITION)?;
    let asked = replay::replay_setup(variant, &request.fen, &Vec::<&str>::new())
        .ok_or(crate::said::CHECK_INVALID_POSITION)?;
    if replay.played.len() != moves.len() || replay.fen != asked.fen {
        return Err(crate::said::CHECK_INVALID_ANALYSIS_POSITION_OR_MOVE_HISTORY);
    }
    Ok(())
}

impl TryFrom<Value> for AnalysisRequest {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let request: AnalysisRequestFields = decode(value, |keys| match keys {
            [] | ["infinite"] => Some(crate::said::CHECK_INVALID_ENGINE_OPTIONS),
            ["fen"] => Some(crate::said::CHECK_INVALID_POSITION),
            ["lines"] => LINES,
            ["moves", rest @ ..] => move_list_messages(rest),
            ["clientId"] => Some(crate::said::CHECK_INVALID_ANALYSIS_REQUEST),
            ["variant"] => Some(crate::said::CHECK_INVALID_VARIANT),
            ["lichessEngine", ..] => Some(crate::said::CHECK_INVALID_ENGINE),
            _ => None,
        })?;
        if let Some(choice) = &request.lichess_engine {
            Username::try_from(Value::String(choice.account.clone()))?;
            LichessEngineId::try_from(Value::String(choice.id.clone()))?;
        }
        let client = |request: &AnalysisRequestFields| match request.client_id {
            Some(client) => within(
                client,
                1,
                MAX_EXACT_JSON_INTEGER,
                Some(crate::said::CHECK_INVALID_ANALYSIS_REQUEST),
                "",
            ),
            None => Ok(()),
        };
        if let Some(variant) = other_variant(request.variant) {
            within(request.lines, 1, 5, LINES, "")?;
            client(&request)?;
            variant_analysis_position(&request, variant)?;
            return Ok(AnalysisRequest(request));
        }
        fen(
            &request.fen,
            None,
            Some(crate::said::CHECK_INVALID_POSITION),
            "fen",
        )?;
        engine_position(&request.fen)?;
        within(request.lines, 1, 5, LINES, "")?;
        if let Some(root) = &request.root_fen {
            fen(root, None, None, "rootFen")?;
        }
        if let Some(moves) = &request.moves {
            move_list(moves)?;
        }
        client(&request)?;
        let root = request.root_fen.as_deref().unwrap_or(&request.fen);
        let moves = request.moves.as_deref().unwrap_or_default();
        let last = replay::fen_after(root, moves, moves.len());
        let normalized = replay::fen_after(&request.fen, &[] as &[&str], 0);
        if normalized.is_none() || last != normalized {
            return Err(crate::said::CHECK_INVALID_ANALYSIS_POSITION_OR_MOVE_HISTORY);
        }
        Ok(AnalysisRequest(request))
    }
}

parsed!(
    LichessEngineId,
    LichessEngineName,
    BestMoveOptions,
    AnalysisRequest
);

text!(LichessEngineId, LichessEngineName);

value!(
    BestMoveOptions: BestMoveOptionsFields,
    AnalysisRequest: AnalysisRequestFields
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_variant_analysis_replays_its_moves() {
        let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1";
        let after = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR[] b KQkq - 0 1";
        let request = |fen: &str| {
            json!({
                "fen": fen, "rootFen": start, "moves": ["e2e4"], "lines": 1,
                "variant": "crazyhouse",
            })
        };
        assert_eq!(
            check::<AnalysisRequest>(request(after)).map(|r| r.variant),
            Ok(Some(Variant::Crazyhouse))
        );
        let mut unknown = request(after);
        unknown["variant"] = json!("bughouse");
        assert_eq!(
            checked::<AnalysisRequest>(unknown),
            Err(crate::said::CHECK_INVALID_VARIANT)
        );
        assert_eq!(
            checked::<AnalysisRequest>(request(start)),
            Err(crate::said::CHECK_INVALID_ANALYSIS_POSITION_OR_MOVE_HISTORY)
        );
    }

    #[test]
    fn the_engine_is_not_given_positions_stockfish_refuses() {
        let crowded = "rnbqkbnr/pppppppp/8/8/3q3N/4K3/1PPPPPPP/RNBQ1BNR w kq - 0 1";
        let refused = crate::said::CHECK_EACH_SIDE_CAN_HAVE_AT_MOST_16_PIECES;
        let analysis = json!({"fen": crowded, "lines": 3.0});
        assert_eq!(check::<AnalysisRequest>(analysis), Err(refused.clone()));
        let search = json!({"fen": crowded});
        assert_eq!(check::<BestMoveOptions>(search), Err(refused));
        let horde = "rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/PPPPPPPP/PPPPPPPP/PPPPPPPP w kq - 0 1";
        let search = json!({"fen": horde, "variant": "horde"});
        assert_eq!(
            check::<BestMoveOptions>(search),
            BestMoveOptions::new(BestMoveOptionsFields {
                fen: Some(horde.into()),
                variant: Some(Variant::Horde),
                ..BestMoveOptionsFields::default()
            })
            .map_err(|error| error.said)
        );
        let search = json!({"fen": horde, "variant": "crazyhouse"});
        assert_eq!(
            check::<BestMoveOptions>(search),
            Err(crate::said::CHECK_INVALID_POSITION)
        );
        let search = json!({"variant": "bughouse"});
        assert_eq!(
            check::<BestMoveOptions>(search),
            Err(crate::said::CHECK_INVALID_VARIANT)
        );
    }
}
