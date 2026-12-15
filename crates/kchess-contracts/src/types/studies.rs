use super::*;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessStudy {
    pub id: String,
    pub name: String,
    pub updated_at: i64,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudySyncRequest")]
pub struct StudySyncRequestFields {
    pub account: String,
    pub study_id: String,
    pub baseline: String,
    pub pgn: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StudySyncRequest(pub(crate) StudySyncRequestFields);

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct StudyExport {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unfinished: Option<crate::said::Said>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(expecting = "an object")]
pub struct ChapterInput {
    pub name: String,
    pub pgn: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessStudyDownload {
    pub chapters: Vec<ChapterInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LichessStudyCopy {
    pub id: String,
    pub name: String,
    pub chapters: Vec<ChapterInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(expecting = "an object")]
pub struct RemoteStudy {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[schemars(rename = "StudyCommand")]
pub enum StudyCommandFields {
    Save {
        name: String,
        pgn: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chapter_id: Option<String>,
    },
    SaveChapters {
        name: String,
        chapters: Vec<ChapterInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    AddChapter {
        id: String,
        name: String,
    },
    RenameChapter {
        id: String,
        chapter_id: String,
        name: String,
    },
    DuplicateChapter {
        id: String,
        chapter_id: String,
    },
    RemoveChapter {
        id: String,
        chapter_id: String,
    },
    MoveChapter {
        id: String,
        chapter_id: String,
        index: u32,
    },
    RestoreChapter {
        id: String,
        chapter: StudyChapter,
        index: u32,
    },
    MarkCloud {
        id: String,
        account: String,
        remote_id: String,
        baseline: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        chapters: Vec<String>,
    },
    Offline {
        account: String,
        remote: RemoteStudy,
        chapters: Vec<ChapterInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modified: Option<f64>,
    },
    Remove {
        id: String,
    },
    Restore {
        study: Study,
    },
    Rename {
        id: String,
        name: String,
    },
    Duplicate {
        id: String,
    },
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(transparent)]
pub struct StudyCommand(pub(crate) StudyCommandFields);

impl StudyCommandFields {
    pub fn op(&self) -> &'static str {
        match self {
            StudyCommandFields::Save { .. } => "save",
            StudyCommandFields::SaveChapters { .. } => "saveChapters",
            StudyCommandFields::AddChapter { .. } => "addChapter",
            StudyCommandFields::RenameChapter { .. } => "renameChapter",
            StudyCommandFields::DuplicateChapter { .. } => "duplicateChapter",
            StudyCommandFields::RemoveChapter { .. } => "removeChapter",
            StudyCommandFields::MoveChapter { .. } => "moveChapter",
            StudyCommandFields::RestoreChapter { .. } => "restoreChapter",
            StudyCommandFields::MarkCloud { .. } => "markCloud",
            StudyCommandFields::Offline { .. } => "offline",
            StudyCommandFields::Remove { .. } => "remove",
            StudyCommandFields::Restore { .. } => "restore",
            StudyCommandFields::Rename { .. } => "rename",
            StudyCommandFields::Duplicate { .. } => "duplicate",
        }
    }

    pub fn study_id(&self) -> Option<&str> {
        match self {
            StudyCommandFields::Save { id, .. } | StudyCommandFields::SaveChapters { id, .. } => {
                id.as_deref()
            }
            StudyCommandFields::AddChapter { id, .. }
            | StudyCommandFields::RenameChapter { id, .. }
            | StudyCommandFields::DuplicateChapter { id, .. }
            | StudyCommandFields::RemoveChapter { id, .. }
            | StudyCommandFields::MoveChapter { id, .. }
            | StudyCommandFields::RestoreChapter { id, .. }
            | StudyCommandFields::MarkCloud { id, .. }
            | StudyCommandFields::Remove { id }
            | StudyCommandFields::Rename { id, .. }
            | StudyCommandFields::Duplicate { id } => Some(id),
            StudyCommandFields::Restore { study } => Some(&study.id),
            StudyCommandFields::Offline { .. } => None,
        }
    }

    pub fn chapter_id(&self) -> Option<&str> {
        match self {
            StudyCommandFields::Save { chapter_id, .. } => chapter_id.as_deref(),
            StudyCommandFields::RenameChapter { chapter_id, .. }
            | StudyCommandFields::DuplicateChapter { chapter_id, .. }
            | StudyCommandFields::RemoveChapter { chapter_id, .. }
            | StudyCommandFields::MoveChapter { chapter_id, .. } => Some(chapter_id),
            StudyCommandFields::RestoreChapter { chapter, .. } => Some(&chapter.id),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StudyCommandResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<Study>,
    pub studies: Vec<Study>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}
