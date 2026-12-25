use serde_json::Value;

use kchess_domain::games::session::SessionDocument;
use kchess_domain::misc::constants::{SESSION_KINDS, SessionKind};
use kchess_domain::misc::documents;
use kchess_domain::refusal::Refusal;

use kchess_contracts::{check, types};

use super::Out;

const DOCUMENTS: &[&str] = &[
    "validateCoreArguments",
    "decodeAnalysisSession",
    "decodeLocalSession",
    "decodeComputerSession",
    "decodeArchiveIdentity",
    "decodeStoredSession",
    "isSessionKind",
    "decodeJoinedTournaments",
    "decodeRepertoireMisses",
    "assertSession",
    "assertWatchTarget",
];

fn typed<T: serde::de::DeserializeOwned + serde::Serialize>(value: Option<Value>) -> Out {
    let checked =
        check::check::<T>(value.unwrap_or(Value::Null)).map_err(|cause| cause.english())?;
    serde_json::to_value(checked)
        .map(kchess_domain::js::integral)
        .map_err(|error| error.to_string())
}

fn optional<T: serde::de::DeserializeOwned + serde::Serialize>(value: Option<Value>) -> Out {
    match value {
        None => Ok(Value::Null),
        value => typed::<T>(value),
    }
}

fn broadcast_query(value: Option<Value>) -> Out {
    optional::<check::BroadcastQuery>(value)
}

fn tournament_password(value: Option<Value>) -> Out {
    optional::<check::TournamentPassword>(value)
        .map(|code| if code == "" { Value::Null } else { code })
}

fn validator(method: &str) -> Option<fn(Option<Value>) -> Out> {
    Some(match method {
        "assertAction" => typed::<types::OnlineAction>,
        "assertActivityMax" => typed::<check::ActivityMax>,
        "assertAnalysisRequest" => typed::<types::AnalysisRequest>,
        "assertArchivedGameShape" => typed::<check::ArchivedGame>,
        "assertBestMoveOptions" => typed::<types::BestMoveOptions>,
        "assertBroadcastQuery" => broadcast_query,
        "assertChatRoom" => typed::<types::ChatRoom>,
        "assertChatText" => typed::<check::ChatText>,
        "assertCoreSettings" => typed::<types::CoreSettings>,
        "assertDays" => typed::<check::Days>,
        "assertDeclineReason" => typed::<types::DeclineReason>,
        "assertFriendList" => typed::<check::FriendList>,
        "assertGameId" => typed::<check::GameId>,
        "assertGameIds" => typed::<check::GameIds>,
        "assertGamePageQuery" => typed::<types::GamePageQuery>,
        "assertInsightsQuery" => typed::<types::InsightsQuery>,
        "assertLadderQuery" => typed::<types::LocalLadderQuery>,
        "assertLevel" => typed::<types::EngineLevel>,
        "assertLibraryId" => typed::<check::LibraryId>,
        "assertLichessId" => typed::<check::LichessId>,
        "assertLocalQuery" => typed::<types::LocalPuzzleQuery>,
        "assertLookupOptions" => typed::<types::LookupOptions>,
        "assertMessageText" => typed::<check::MessageText>,
        "assertMoves" => typed::<check::Moves>,
        "assertNewArena" => typed::<types::NewArena>,
        "assertOnlineOptions" => typed::<check::OnlineGameOptions>,
        "assertOptionalAccount" => typed::<check::OptionalAccount>,
        "assertPerfType" => typed::<kchess_contracts::Perf>,
        "assertPuzzleAttempt" => typed::<types::PuzzleAttemptInput>,
        "assertPuzzleProgressQuery" => typed::<types::PuzzleProgressQuery>,
        "assertPuzzleRequest" => typed::<types::PuzzleRequest>,
        "assertPuzzleSolve" => typed::<types::PuzzleSolveRequest>,
        "assertRepertoireKey" => typed::<check::RepertoireKey>,
        "assertReviewKey" => typed::<check::ReviewKey>,
        "assertReviewRequest" => typed::<types::ReviewRequest>,
        "assertRunInput" => typed::<types::RunInput>,
        "assertRunKind" => typed::<types::RunKind>,
        "assertSessionKind" => typed::<types::SessionKind>,
        "assertSettings" => typed::<types::Settings>,
        "assertSide" => typed::<check::Side>,
        "assertStudyCommandShape" => typed::<types::StudyCommand>,
        "assertStudySyncRequest" => typed::<types::StudySyncRequest>,
        "assertTheme" => typed::<check::ThemeFile>,
        "assertTournamentId" => typed::<check::TournamentId>,
        "assertTournamentPassword" => tournament_password,
        "assertTournamentSystem" => typed::<types::TournamentSystem>,
        "assertUci" => typed::<check::Uci>,
        "assertUsername" => typed::<check::Username>,
        "assertUsernames" => typed::<check::PresenceUsers>,
        "assertVoiceAttempt" => typed::<types::VoiceAttemptInput>,
        "assertVoiceId" => typed::<check::VoiceId>,
        "assertVoiceLimit" => typed::<check::VoiceLimit>,
        "assertVoiceUpdate" => typed::<types::VoiceUpdate>,
        _ => return None,
    })
}

pub fn call(method: &str, args: &[Value]) -> Option<Out> {
    if !DOCUMENTS.contains(&method) && validator(method).is_none() {
        return None;
    }
    let Some((sidecar, user)) = args.split_first() else {
        return Some(Err(format!(
            "{method} was called without its lossless arguments"
        )));
    };
    Some(super::sidecar::json_inputs(user, sidecar).and_then(|values| answer(method, values)))
}

fn stored_session(kind: SessionKind, stored: &Value) -> Value {
    SessionDocument::from_stored(kind, stored)
        .map_or(Ok(Value::Null), serde_json::to_value)
        .unwrap_or(Value::Null)
}

fn sent_session(kind: SessionKind, sent: Value) -> Out {
    let Value::Object(mut fields) = sent else {
        return Err(Refusal::SessionNotSavable.into());
    };
    let version = match kind {
        SessionKind::Analysis | SessionKind::Local => Some(1),
        SessionKind::Computer => Some(2),
        SessionKind::ArchiveComputer | SessionKind::ArchiveBoard | SessionKind::ArchiveClock => {
            None
        }
    };
    if let Some(version) = version
        && !fields.contains_key("version")
    {
        fields.insert("version".into(), version.into());
    }
    match stored_session(kind, &Value::Object(fields)) {
        Value::Null => Err(Refusal::SessionNotSavable.into()),
        session => Ok(session),
    }
}

fn answer(method: &str, values: Vec<Option<Value>>) -> Out {
    let arg = |i: usize| values.get(i).cloned().flatten().unwrap_or(Value::Null);
    let kind = || check::check::<SessionKind>(arg(0)).map_err(|cause| cause.english());
    match method {
        "validateCoreArguments" => match (arg(0), arg(1)) {
            (Value::String(name), Value::Array(list)) => {
                kchess_contracts::core_api::check_arguments(&name, list)
                    .unwrap_or_else(|| Err(format!("Invalid argument count for {name}.")))
                    .map(|_| Value::Null)
            }
            _ => Err("The arguments of an argument check are a method name and a list.".into()),
        },
        "decodeAnalysisSession" => Ok(stored_session(SessionKind::Analysis, &arg(0))),
        "decodeLocalSession" => Ok(stored_session(SessionKind::Local, &arg(0))),
        "decodeComputerSession" => Ok(stored_session(SessionKind::Computer, &arg(0))),
        "decodeArchiveIdentity" => Ok(stored_session(SessionKind::ArchiveBoard, &arg(0))),
        "decodeStoredSession" => Ok(stored_session(kind()?, &arg(1))),
        "isSessionKind" => Ok(Value::Bool(
            arg(0).as_str().is_some_and(|k| SESSION_KINDS.contains(&k)),
        )),
        "decodeJoinedTournaments" => {
            serde_json::to_value(documents::decode_joined_tournaments(&arg(0)))
                .map_err(|e| e.to_string())
        }
        "decodeRepertoireMisses" => {
            serde_json::to_value(documents::decode_repertoire_misses(&arg(0)))
                .map_err(|e| e.to_string())
        }
        "assertSession" => sent_session(kind()?, arg(1)),
        "assertWatchTarget" => {
            let channels: Vec<String> = serde_json::from_value(arg(1)).unwrap_or_default();
            let channels: Vec<&str> = channels.iter().map(String::as_str).collect();
            let target = check::watch_target(arg(0), &channels).map_err(|cause| cause.english())?;
            serde_json::to_value(target).map_err(|error| error.to_string())
        }
        _ => match validator(method) {
            Some(check) => check(values.into_iter().next().flatten()),
            None => Err(format!("unknown rules method {method}")),
        },
    }
}
