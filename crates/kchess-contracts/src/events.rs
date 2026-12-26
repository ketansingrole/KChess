use serde_json::Value;

use kchess_domain::online_game::server::ServerEvent;

use crate::types::*;

macro_rules! core_events {
    ($(
        $variant:ident = $name:literal ($payload:ty),
    )*) => {
        #[derive(Clone, Debug, PartialEq)]
        pub enum CoreEvent {
            $(
                #[doc = concat!("`", $name, "`.")]
                $variant($payload),
            )*
        }

        impl CoreEvent {
            pub const NAMES: &'static [&'static str] = &[$($name),*];

            pub fn name(&self) -> &'static str {
                match self {
                    $(CoreEvent::$variant(_) => $name,)*
                }
            }

            pub fn into_payload(self) -> serde_json::Result<Value> {
                match self {
                    $(CoreEvent::$variant(payload) => serde_json::to_value(payload),)*
                }
            }

            #[doc(hidden)]
            pub fn payload_schemas(
                generator: &mut schemars::SchemaGenerator,
            ) -> Vec<(&'static str, schemars::Schema)> {
                vec![$(($name, generator.subschema_for::<$payload>()),)*]
            }

            pub fn from_wire(name: &str, payload: Value) -> Option<CoreEvent> {
                Some(match name {
                    $($name => CoreEvent::$variant(serde_json::from_value(payload).ok()?),)*
                    _ => return None,
                })
            }
        }
    };
}

core_events! {
    OnlineState = "online:state" (OnlineConnection),
    OnlineRevised = "online:revised" (Revised<Option<OnlineConnection>>),
    OnlineGameRevised = "online-game:revised" (Box<Revised<GameFacts>>),
    OnlineEvent = "online:event" (ServerEvent),
    OnlineError = "online:error" (crate::said::Said),
    Assistance = "online:assistance" (Assistance),
    OnlineRechecked = "online:rechecked" (Option<Resumed>),
    PuzzleDbProgress = "puzzledb:progress" (PuzzleDbProgress),
    GameDbProgress = "gamedb:progress" (GameDbProgress),
    VoiceModelProgress = "voicemodel:progress" (crate::voice::Progress),
    TablebaseProgress = "tablebase:progress" (TablebaseProgress),
    Analysis = "engine:analysis" (AnalysisUpdate),
    ReviewUpdate = "review:update" (Box<ReviewUpdate>),
    ReviewStatus = "review:status" (ReviewStatus),
    ChallengesUpdate = "challenges:update" (Vec<ChallengeInfo>),
    OnlineLobby = "online:lobby" (LobbyState),
    OngoingChanged = "online:ongoing-changed" (()),
    WatchState = "watch:state" (WatchState),
    WatchFrame = "watch:frame" (Box<WatchFrame>),
    WatchBroadcast = "watch:broadcast" (BroadcastUpdate),
    WatchGames = "watch:games" (GamesUpdate),
    BroadcastRoundStarted = "broadcast:round-started" (BroadcastRoundStarted),
    FollowedGameStarted = "following:game-started" (FollowedGameStarted),
    ChallengeReceived = "challenge:received" (Box<ChallengeInfo>),
    SettingsSaved = "settings:saved" (CoreSettings),
    ProfileChanged = "profile:changed" (ProfileChange),
    AlertsOwner = "alerts:owner" (AlertOwner),
    Network = "network:changed" (NetworkState),
    NetworkRevised = "network:revised" (Revised<NetworkState>),
    JobsRevised = "jobs:revised" (Revised<Vec<crate::types::Job>>),
    HostRequest = "host:request" (crate::host::HostAsk),
}

impl CoreEvent {
    pub fn coalesced(&self) -> bool {
        matches!(
            self,
            CoreEvent::Analysis(_)
                | CoreEvent::WatchFrame(_)
                | CoreEvent::PuzzleDbProgress(_)
                | CoreEvent::GameDbProgress(_)
                | CoreEvent::VoiceModelProgress(_)
                | CoreEvent::TablebaseProgress(_)
        ) && !self.is_terminal()
    }

    pub(crate) fn is_terminal(&self) -> bool {
        match self {
            CoreEvent::Analysis(update) => update.done,
            CoreEvent::WatchFrame(frame) => frame.finished,
            CoreEvent::PuzzleDbProgress(progress) => progress.phase.is_terminal(),
            CoreEvent::GameDbProgress(progress) => progress.phase.is_terminal(),
            CoreEvent::TablebaseProgress(progress) => progress.phase.is_terminal(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CoreEvent;
    use crate::types::*;

    fn analysis(done: bool) -> CoreEvent {
        CoreEvent::Analysis(AnalysisUpdate {
            id: 1,
            fen: "8/8/8/8/8/8/8/8 w - - 0 1".into(),
            depth: 10.,
            nps: None,
            lines: Vec::new(),
            done,
            context: String::new(),
            client_id: None,
            reason: None,
            engine: "stockfish".into(),
            error: None,
            beside: false,
        })
    }

    fn puzzle_db(phase: PuzzleDbPhase) -> CoreEvent {
        CoreEvent::PuzzleDbProgress(PuzzleDbProgress {
            phase,
            received: 0,
            kept: 0,
            total: None,
            message: None,
        })
    }

    #[test]
    fn only_a_progress_update_before_the_last_is_coalesced() {
        assert!(analysis(false).coalesced());
        let last = analysis(true);
        assert!(last.is_terminal() && !last.coalesced());
        assert!(puzzle_db(PuzzleDbPhase::Downloading).coalesced());
        assert!(puzzle_db(PuzzleDbPhase::Importing).coalesced());
        for phase in [
            PuzzleDbPhase::Done,
            PuzzleDbPhase::Cancelled,
            PuzzleDbPhase::Failed,
        ] {
            assert!(puzzle_db(phase).is_terminal());
            assert!(!puzzle_db(phase).coalesced());
        }
        let mut frame: WatchFrame = serde_json::from_str(
            r#"{"session":1,"source":"game","gameId":"g","white":{"name":"A"},"black":{"name":"B"},"orientation":"white","fen":"f","variant":"standard","finished":false}"#,
        )
        .unwrap();
        assert!(CoreEvent::WatchFrame(Box::new(frame.clone())).coalesced());
        frame.finished = true;
        assert!(!CoreEvent::WatchFrame(Box::new(frame)).coalesced());
        assert!(
            CoreEvent::VoiceModelProgress(crate::voice::Progress {
                phase: crate::voice::Phase::Checking,
                received: 0,
                total: None,
            })
            .coalesced()
        );
        assert!(!CoreEvent::OngoingChanged(()).coalesced());
    }
}
