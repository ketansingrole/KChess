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
    GameDownload,
    Review,
    AccountSync,
    VoiceModel,
    HumanModelDownload,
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
#[serde(rename_all = "camelCase", tag = "of", content = "progress")]
pub enum JobDetail {
    Tablebases(super::TablebaseProgress),
    PuzzleDb(super::PuzzleDbProgress),
    GameDb(super::GameDbProgress),
    VoiceModel(crate::voice::Progress),
}

impl JobDetail {
    pub fn of(event: &crate::CoreEvent) -> Option<JobDetail> {
        match event {
            crate::CoreEvent::TablebaseProgress(progress) => {
                Some(JobDetail::Tablebases(progress.clone()))
            }
            crate::CoreEvent::PuzzleDbProgress(progress) => {
                Some(JobDetail::PuzzleDb(progress.clone()))
            }
            crate::CoreEvent::GameDbProgress(progress) => Some(JobDetail::GameDb(progress.clone())),
            crate::CoreEvent::VoiceModelProgress(progress) => {
                Some(JobDetail::VoiceModel(progress.clone()))
            }
            _ => None,
        }
    }

    pub fn describes(&self, kind: JobKind) -> bool {
        matches!(
            (self, kind),
            (JobDetail::Tablebases(_), JobKind::TablebaseDownload)
                | (JobDetail::PuzzleDb(_), JobKind::PuzzleDbDownload)
                | (
                    JobDetail::GameDb(_),
                    JobKind::GameImport | JobKind::GameDownload
                )
                | (JobDetail::VoiceModel(_), JobKind::VoiceModel)
        )
    }

    pub fn amount(&self) -> (u64, Option<u64>) {
        match self {
            JobDetail::Tablebases(progress) => (progress.received, Some(progress.total)),
            JobDetail::PuzzleDb(progress) => (progress.received, progress.total),
            JobDetail::GameDb(progress) => (progress.bytes, progress.total_bytes),
            JobDetail::VoiceModel(progress) => (progress.received, progress.total),
        }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<JobDetail>,
}
