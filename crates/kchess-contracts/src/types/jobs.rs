use serde::{Deserialize, Serialize};

#[derive(
    Serialize,
    Deserialize,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct JobId(pub u64);

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    TablebaseDownload,
    PuzzleDbDownload,
    GameImport,
    Review,
    AccountSync,
    VoiceModel,
    Reader,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum JobOwner {
    Profile,
    Connection { id: u64 },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum JobPhase {
    Queued,
    Running,
    Cancelling,
    Finished,
    Failed { message: crate::said::Said },
    Cancelled,
}

impl JobPhase {
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobPhase::Finished | JobPhase::Failed { .. } | JobPhase::Cancelled
        )
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: JobId,
    pub kind: JobKind,
    pub owner: JobOwner,
    pub phase: JobPhase,
    pub cancellable: bool,
    pub done: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}
