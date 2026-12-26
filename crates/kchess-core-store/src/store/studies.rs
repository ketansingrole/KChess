use std::collections::{HashMap, HashSet};

use kchess_contracts::types::{
    ChapterInput, RemoteStudy, Study, StudyChapter, StudyCloud, StudyCommandFields,
    StudyCommandResult,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use super::documents::{DAMAGED_STUDIES, read_document_text, write_document};
use super::json_codec::{clean_name, js_json};
use super::library::{STUDIES, STUDY_LIBRARY_MAX_TEXT};
use super::library_import::{StudyBodies, migrate_studies, read_studies, read_study_rows};
use super::sql::{Sql as _, transaction};
use crate::ids::random_uuid;
use kchess_contracts::error::{CoreError, ErrorKind, Result};
use kchess_domain::js;
use kchess_domain::js::utf16_len;
use kchess_domain::library::{MAX_CHAPTERS, MAX_STUDIES, decode_study};
use kchess_domain::misc::MAX_DOCUMENT;

#[derive(Clone, Debug, PartialEq)]
pub enum Stored {
    Read(Study),
    Unread(String),
}

impl Stored {
    fn id(&self) -> &str {
        match self {
            Stored::Read(study) => &study.id,
            Stored::Unread(id) => id,
        }
    }

    fn study(&self) -> Option<&Study> {
        match self {
            Stored::Read(study) => Some(study),
            Stored::Unread(_) => None,
        }
    }

    pub fn into_study(self) -> Option<Study> {
        match self {
            Stored::Read(study) => Some(study),
            Stored::Unread(_) => None,
        }
    }
}

pub(crate) fn study_text(study: &Study) -> String {
    js_json(&serde_json::to_value(study).unwrap_or_default())
}

pub(crate) fn store_study(db: &Connection, study: &Study, position: i64, units: i64) -> Result<()> {
    let mut body = serde_json::to_value(study).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_STUDY, cause)
    })?;
    if let Some(fields) = body.as_object_mut() {
        fields.remove("chapters");
    }
    db.execute(
        "INSERT INTO studies (id, body, position, textUnits) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET body = excluded.body, position = excluded.position,
         textUnits = excluded.textUnits",
        params![study.id, js_json(&body), position, units],
    )
    .sql()?;
    db.execute(
        "DELETE FROM study_chapters WHERE study = ?1",
        params![study.id],
    )
    .sql()?;
    for (place, chapter) in study.chapters.iter().enumerate() {
        let body = serde_json::to_value(chapter).map_err(|cause| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_CHAPTER, cause)
        })?;
        db.execute(
            "INSERT INTO study_chapters (study, id, position, body) VALUES (?1, ?2, ?3, ?4)",
            params![study.id, chapter.id, place as i64, js_json(&body)],
        )
        .sql()?;
    }
    Ok(())
}

fn stamp(now: f64) -> serde_json::Number {
    match js::number_to_json(now) {
        serde_json::Value::Number(n) => n,
        _ => 0.into(),
    }
}

fn inputs(chapters: &[StudyChapter]) -> Vec<ChapterInput> {
    chapters
        .iter()
        .map(|chapter| ChapterInput {
            name: chapter.name.clone(),
            pgn: chapter.pgn.clone(),
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Place {
    First,
    Kept,
}

struct Studies {
    items: Vec<Stored>,
    now: f64,
    sizes: HashMap<String, usize>,
}

impl Studies {
    fn text_size(&self, items: &[Stored]) -> usize {
        2 + items.len().saturating_sub(1)
            + items
                .iter()
                .map(|item| match item {
                    Stored::Read(study) => utf16_len(&study_text(study)),
                    Stored::Unread(id) => self.sizes.get(id).copied().unwrap_or(0),
                })
                .sum::<usize>()
    }

    fn find(&self, id: &str) -> Option<&Study> {
        self.items
            .iter()
            .filter_map(Stored::study)
            .find(|study| study.id == id)
    }

    fn commit(&mut self, candidate: Study) -> Result<String> {
        self.place(candidate, Place::First)
    }

    fn place(&mut self, candidate: Study, place: Place) -> Result<String> {
        let id = candidate.id.clone();
        let next: Vec<Stored> = match place {
            Place::First => std::iter::once(Stored::Read(candidate))
                .chain(self.items.iter().filter(|item| item.id() != id).cloned())
                .collect(),
            Place::Kept => {
                let mut next = self.items.clone();
                match next.iter_mut().find(|item| item.id() == id) {
                    Some(item) => *item = Stored::Read(candidate),
                    None => next.insert(0, Stored::Read(candidate)),
                }
                next
            }
        };
        if next.len() > MAX_STUDIES || self.text_size(&next) > STUDY_LIBRARY_MAX_TEXT {
            return Err(CoreError::new(
                kchess_contracts::said::THE_STUDY_LIBRARY_IS_FULL_EXPORT_AND,
            ));
        }
        self.items = next;
        Ok(id)
    }

    fn save_chapters(
        &mut self,
        raw_name: &str,
        chapters: &[ChapterInput],
        id: Option<&str>,
    ) -> Result<String> {
        let name = clean_name(raw_name);
        let valid = !chapters.is_empty()
            && chapters.len() <= MAX_CHAPTERS
            && chapters
                .iter()
                .all(|c| kchess_domain::tree::valid_pgn(&c.pgn));
        if name.is_empty() || !valid {
            return Err(CoreError::new(
                kchess_contracts::said::NAME_THE_STUDY_AND_USE_UP_TO,
            ));
        }
        let old = id
            .filter(|id| !id.is_empty())
            .and_then(|id| self.find(id).cloned());
        let mut saved = Vec::with_capacity(chapters.len());
        for (index, chapter) in chapters.iter().enumerate() {
            let reused = old
                .as_ref()
                .and_then(|study| study.chapters.get(index))
                .map(|c| c.id.clone());
            saved.push(StudyChapter {
                id: match reused {
                    Some(id) => id,
                    None => random_uuid()?,
                },
                name: js::slice_utf16(&chapter.name, 120).to_string(),
                pgn: chapter.pgn.clone(),
            });
        }
        let study_id = match id {
            Some(id) => id.to_string(),
            None => random_uuid()?,
        };
        self.commit(Study {
            id: study_id,
            name,
            pgn: saved[0].pgn.clone(),
            chapters: saved,
            updated_at: stamp(self.now),
            cloud: old.and_then(|study| study.cloud),
        })
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|s| !s.is_empty())
}

fn read_command_studies(db: &Connection, command: &StudyCommandFields) -> Result<Vec<Stored>> {
    let offline_id: Option<String> = match command {
        StudyCommandFields::Offline {
            account, remote, ..
        } => db
            .query_row("SELECT id FROM studies WHERE lower(json_extract(body, '$.cloud.account')) = lower(?1) AND json_extract(body, '$.cloud.id') = ?2 ORDER BY position LIMIT 1",
                params![account, remote.id], |row| row.get(0)).optional().sql()?,
        _ => None,
    };
    let target = offline_id.as_deref().or(command.study_id());
    read_study_rows(db, StudyBodies::Only(target))
}

pub(crate) const STALE_STUDY: kchess_contracts::said::Said =
    kchess_contracts::said::THIS_STUDY_WAS_CHANGED_IN_ANOTHER_KCHESS;

pub(crate) fn check_based_on(
    db: &Connection,
    command: &StudyCommandFields,
    based_on: &str,
) -> Result<Option<String>> {
    let (id, chapter_id) = match command {
        StudyCommandFields::Restore { .. } => (None, None),
        StudyCommandFields::RestoreChapter { id, .. } => (Some(id.as_str()), None),
        _ => (command.study_id(), command.chapter_id()),
    };
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return Ok(None);
    };
    migrate_studies(db)?;
    let study = read_command_studies(db, command)?
        .into_iter()
        .filter_map(Stored::into_study)
        .find(|study| study.id == id);
    let chapter = study
        .as_ref()
        .and_then(|study| match non_empty(chapter_id) {
            Some(chapter_id) => study.chapter(chapter_id),
            None => study.chapters.first(),
        });
    let repeated = |chapter: &StudyChapter| matches!(command, StudyCommandFields::Save { pgn, .. } if *pgn == chapter.pgn);
    match (&study, chapter) {
        (Some(study), Some(chapter)) if chapter.pgn == based_on || repeated(chapter) => {
            Ok(Some(study.name.clone()))
        }
        _ => Err(CoreError::new(STALE_STUDY).with_kind(ErrorKind::Conflict)),
    }
}

fn restructured(study: Study, chapters: Vec<StudyChapter>, now: f64) -> Study {
    Study {
        pgn: chapters.first().map(|c| c.pgn.clone()).unwrap_or_default(),
        chapters,
        updated_at: stamp(now),
        cloud: study.cloud.map(|cloud| StudyCloud {
            structure_changed: true,
            ..cloud
        }),
        ..study
    }
}

pub(crate) fn study_command(
    db: &Connection,
    command: &StudyCommandFields,
    now: f64,
    incremental: bool,
) -> Result<StudyCommandResult> {
    let restored = restored_study(command)?;
    migrate_studies(db)?;
    let original: Vec<Stored> = if incremental {
        read_command_studies(db, command)?
    } else {
        read_studies(db)?.into_iter().map(Stored::Read).collect()
    };
    change_studies(db, original, now, incremental, |studies| {
        apply(studies, command, restored)
    })
}

fn change_studies(
    db: &Connection,
    original: Vec<Stored>,
    now: f64,
    incremental: bool,
    change: impl FnOnce(&mut Studies) -> Result<StudyCommandResult>,
) -> Result<StudyCommandResult> {
    let mut studies = Studies {
        items: original.clone(),
        now,
        sizes: stored_sizes(db)?,
    };
    let result = change(&mut studies)?;
    finish_studies(db, studies, result, &original, incremental)
}

fn apply(
    studies: &mut Studies,
    command: &StudyCommandFields,
    restored: Option<Study>,
) -> Result<StudyCommandResult> {
    let now = studies.now;
    let mut result = StudyCommandResult::default();
    match command {
        StudyCommandFields::SaveChapters { name, chapters, id } => {
            result.id = Some(studies.save_chapters(name, chapters, id.as_deref())?);
        }
        StudyCommandFields::Save {
            name,
            pgn,
            id,
            chapter_id,
        } => {
            result.id = Some(studies.save(name, pgn, id.as_deref(), chapter_id.as_deref())?);
        }
        StudyCommandFields::AddChapter { id, name } => {
            result.id = Some(studies.add_chapter(id, name, "*")?);
        }
        StudyCommandFields::RenameChapter {
            id,
            chapter_id,
            name,
        } => studies.rename_chapter(id, chapter_id, name)?,
        StudyCommandFields::DuplicateChapter { id, chapter_id } => {
            result.id = Some(studies.duplicate_chapter(id, chapter_id)?);
        }
        StudyCommandFields::RemoveChapter { id, chapter_id } => {
            result.id = Some(studies.remove_chapter(id, chapter_id)?);
        }
        StudyCommandFields::MoveChapter {
            id,
            chapter_id,
            index,
        } => {
            studies.move_chapter(id, chapter_id, *index)?;
            result.id = Some(chapter_id.clone());
        }
        StudyCommandFields::RestoreChapter { id, chapter, index } => {
            studies.restore_chapter(id, chapter, *index)?;
            result.id = Some(chapter.id.clone());
        }
        StudyCommandFields::MarkCloud {
            id,
            account,
            remote_id,
            baseline,
            chapters,
        } => {
            let cloud = StudyCloud {
                account: account.clone(),
                id: remote_id.clone(),
                downloaded_pgn: baseline.clone(),
                structure_changed: studies.restructured_since(id, chapters),
                downloaded_at: Some(now),
                lichess_modified: None,
            };
            studies.mark_cloud(id, cloud)?;
        }
        StudyCommandFields::Offline {
            account,
            remote,
            chapters,
            modified,
        } => offline(
            studies,
            now,
            account,
            remote,
            chapters,
            *modified,
            &mut result,
        )?,
        StudyCommandFields::Remove { id } => {
            result.removed = studies.find(id).cloned();
            studies.items.retain(|item| item.id() != id);
        }
        StudyCommandFields::Restore { .. } => {
            if let Some(study) = restored
                && !studies.items.iter().any(|item| item.id() == study.id)
            {
                studies.commit(study)?;
            }
        }
        StudyCommandFields::Rename { id, name } => studies.rename(id, name)?,
        StudyCommandFields::Duplicate { id } => {
            if let Some(study) = studies.find(id) {
                let name = format!("{} (copy)", js::slice_utf16(&study.name, 113));
                let chapters = inputs(&study.chapters);
                result.id = Some(studies.save_chapters(&name, &chapters, None)?);
            }
        }
    }
    Ok(result)
}

fn restored_study(command: &StudyCommandFields) -> Result<Option<Study>> {
    let StudyCommandFields::Restore { study } = command else {
        return Ok(None);
    };
    serde_json::to_value(study)
        .ok()
        .and_then(|study| decode_study(&study))
        .filter(|study| {
            let mut ids = HashSet::new();
            study.chapters.iter().all(|chapter| ids.insert(&chapter.id))
        })
        .map(Some)
        .ok_or_else(|| CoreError::new(kchess_contracts::said::CHECK_THAT_STUDY_CANNOT_BE_RESTORED))
}

fn stored_sizes(db: &Connection) -> Result<HashMap<String, usize>> {
    let stored_sizes: Vec<(String, i64)> = db
        .prepare("SELECT id, textUnits FROM studies")
        .sql()?
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?)))
        .sql()?
        .collect::<std::result::Result<_, _>>()
        .sql()?;
    stored_sizes
        .into_iter()
        .map(|(id, units)| {
            usize::try_from(units)
                .ok()
                .filter(|units| *units <= MAX_DOCUMENT)
                .map(|units| (id, units))
                .ok_or_else(|| CoreError::new(DAMAGED_STUDIES))
        })
        .collect()
}

impl Studies {
    fn save(
        &mut self,
        name: &str,
        pgn: &str,
        id: Option<&str>,
        chapter_id: Option<&str>,
    ) -> Result<String> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(CoreError::new(kchess_contracts::said::NAME_THE_STUDY));
        }
        let Some(old) = non_empty(id).and_then(|id| self.find(id).cloned()) else {
            let chapter = ChapterInput {
                name: name.clone(),
                pgn: pgn.to_string(),
            };
            return self.save_chapters(&name, &[chapter], id);
        };
        let index = match non_empty(chapter_id) {
            Some(chapter_id) => old.chapters.iter().position(|c| c.id == chapter_id),
            None => Some(0),
        };
        let Some(index) = index.filter(|_| kchess_domain::tree::valid_pgn(pgn)) else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_CHAPTER_CANNOT_BE_SAVED,
            ));
        };
        let mut chapters = old.chapters.clone();
        chapters[index].pgn = pgn.to_string();
        let candidate = Study {
            name,
            pgn: chapters[0].pgn.clone(),
            chapters,
            updated_at: stamp(self.now),
            ..old
        };
        self.commit(candidate)
    }

    fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        if let Some(study) = self.find(id).cloned()
            && !js::trim(name).is_empty()
        {
            self.commit(Study {
                name: clean_name(name),
                updated_at: stamp(self.now),
                ..study
            })?;
        }
        Ok(())
    }

    fn rename_chapter(&mut self, id: &str, chapter_id: &str, name: &str) -> Result<()> {
        if let Some(study) = self.find(id).cloned()
            && !js::trim(name).is_empty()
        {
            let new_name = clean_name(name);
            let mut chapters = study.chapters.clone();
            for chapter in chapters.iter_mut().filter(|c| c.id == *chapter_id) {
                chapter.name = new_name.clone();
            }
            self.commit(Study {
                chapters,
                updated_at: stamp(self.now),
                ..study
            })?;
        }
        Ok(())
    }

    fn restructured_since(&self, id: &str, uploaded: &[String]) -> bool {
        !uploaded.is_empty()
            && self.find(id).is_some_and(|study| {
                !study
                    .chapters
                    .iter()
                    .map(|chapter| &chapter.id)
                    .eq(uploaded.iter())
            })
    }

    fn add_chapter(&mut self, id: &str, name: &str, pgn: &str) -> Result<String> {
        let chapter_name = js::trim(name).to_string();
        if chapter_name.is_empty() {
            return Err(CoreError::new(kchess_contracts::said::NAME_THE_NEW_CHAPTER));
        }
        let Some(study) = self.find(id) else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_STUDY_NO_LONGER_EXISTS,
            ));
        };
        if study.chapters.len() >= MAX_CHAPTERS {
            return Err(CoreError::new(
                kchess_contracts::said::A_STUDY_CAN_CONTAIN_UP_TO_64,
            ));
        }
        let (study_id, study_name) = (study.id.clone(), study.name.clone());
        let mut chapters = inputs(&study.chapters);
        chapters.push(ChapterInput {
            name: chapter_name,
            pgn: pgn.to_string(),
        });
        self.save_chapters(&study_name, &chapters, Some(&study_id))?;
        self.find(&study_id)
            .and_then(|saved| saved.chapters.last())
            .map(|chapter| chapter.id.clone())
            .ok_or_else(|| CoreError::new(kchess_contracts::said::THE_STUDY_COULD_NOT_BE_SAVED))
    }

    fn mark_cloud(&mut self, id: &str, cloud: StudyCloud) -> Result<()> {
        let Some(study) = self.find(id).cloned() else {
            return Ok(());
        };
        self.place(
            Study {
                cloud: Some(cloud),
                ..study
            },
            Place::Kept,
        )?;
        Ok(())
    }

    fn duplicate_chapter(&mut self, id: &str, chapter_id: &str) -> Result<String> {
        let Some((study, original)) = self
            .find(id)
            .and_then(|study| Some((study.clone(), study.chapter(chapter_id)?.clone())))
        else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_CHAPTER_NO_LONGER_EXISTS,
            ));
        };
        if study.chapters.len() >= MAX_CHAPTERS {
            return Err(CoreError::new(
                kchess_contracts::said::A_STUDY_CAN_CONTAIN_UP_TO_64,
            ));
        }
        let copy_id = random_uuid()?;
        let mut chapters = study.chapters.clone();
        chapters.push(StudyChapter {
            id: copy_id.clone(),
            name: format!("{} (copy)", js::slice_utf16(&original.name, 113)),
            pgn: original.pgn,
        });
        self.commit(Study {
            chapters,
            updated_at: stamp(self.now),
            ..study
        })?;
        Ok(copy_id)
    }

    fn remove_chapter(&mut self, id: &str, chapter_id: &str) -> Result<String> {
        let Some((study, index)) = self.find(id).and_then(|study| {
            let index = study.chapters.iter().position(|c| c.id == *chapter_id)?;
            Some((study.clone(), index))
        }) else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_CHAPTER_NO_LONGER_EXISTS,
            ));
        };
        if study.chapters.len() == 1 {
            return Err(CoreError::new(
                kchess_contracts::said::A_STUDY_MUST_KEEP_AT_LEAST_ONE,
            ));
        }
        let mut chapters = study.chapters.clone();
        chapters.remove(index);
        let pick = index.min(chapters.len() - 1);
        let next = chapters[pick].id.clone();
        self.commit(restructured(study, chapters, self.now))?;
        Ok(next)
    }

    fn move_chapter(&mut self, id: &str, chapter_id: &str, index: u32) -> Result<()> {
        let Some(study) = self.find(id).cloned() else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_STUDY_NO_LONGER_EXISTS,
            ));
        };
        let mut chapters = study.chapters.clone();
        let Some(from) = chapters.iter().position(|c| c.id == *chapter_id) else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_CHAPTER_NO_LONGER_EXISTS,
            ));
        };
        let to = (index as usize).min(chapters.len() - 1);
        if from != to {
            let moved = chapters.remove(from);
            chapters.insert(to, moved);
            self.commit(restructured(study, chapters, self.now))?;
        }
        Ok(())
    }

    fn restore_chapter(&mut self, id: &str, chapter: &StudyChapter, index: u32) -> Result<()> {
        let Some(study) = self.find(id).cloned() else {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_STUDY_NO_LONGER_EXISTS,
            ));
        };
        if study.chapter(&chapter.id).is_none() {
            if study.chapters.len() >= MAX_CHAPTERS || !kchess_domain::tree::valid_pgn(&chapter.pgn)
            {
                return Err(CoreError::new(
                    kchess_contracts::said::THAT_CHAPTER_CANNOT_BE_RESTORED,
                ));
            }
            let mut chapters = study.chapters.clone();
            chapters.insert((index as usize).min(chapters.len()), chapter.clone());
            self.commit(restructured(study, chapters, self.now))?;
        }
        Ok(())
    }
}

fn cloud_copy_name(name: &str) -> String {
    format!("{name} (cloud copy)")
}

fn offline(
    studies: &mut Studies,
    now: f64,
    account: &str,
    remote: &RemoteStudy,
    chapters: &[ChapterInput],
    modified: Option<f64>,
    result: &mut StudyCommandResult,
) -> Result<()> {
    let old = studies
        .items
        .iter()
        .filter_map(Stored::study)
        .find(|study| {
            study.cloud.as_ref().is_some_and(|cloud| {
                cloud.account.to_lowercase() == account.to_lowercase() && cloud.id == remote.id
            })
        })
        .cloned();
    let conflict = match &old {
        Some(study) => {
            let downloaded = study
                .cloud
                .as_ref()
                .map(|cloud| cloud.downloaded_pgn.as_str())
                .unwrap_or_default();
            !study_matches(study, downloaded)?
        }
        None => false,
    };
    let name = if conflict {
        cloud_copy_name(&remote.name)
    } else {
        remote.name.clone()
    };
    let old_id = old.filter(|_| !conflict).map(|study| study.id);
    let id = studies.save_chapters(&name, chapters, old_id.as_deref())?;
    let downloaded = chapters
        .iter()
        .map(|c| c.pgn.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let cloud = StudyCloud {
        account: account.to_string(),
        id: remote.id.clone(),
        downloaded_pgn: downloaded,
        structure_changed: false,
        downloaded_at: Some(now),
        lichess_modified: modified,
    };
    studies.mark_cloud(&id, cloud)?;
    result.id = Some(id);
    result.conflict = Some(conflict);
    Ok(())
}

fn study_matches(study: &Study, downloaded: &str) -> Result<bool> {
    let downloaded_chapters = split_pgn(downloaded);
    let renamed = downloaded_chapters
        .first()
        .and_then(|first| study_name(first))
        .is_some_and(|name| {
            clean_name(&name) != study.name && clean_name(&cloud_copy_name(&name)) != study.name
        });
    if renamed {
        return Ok(false);
    }
    let names = downloaded_chapters
        .iter()
        .enumerate()
        .map(|(index, pgn)| chapter_name(pgn, index))
        .collect::<Vec<_>>();
    if names.len() == study.chapters.len()
        && !study.chapters.iter().map(|c| &c.name).eq(names.iter())
    {
        return Ok(false);
    }
    let pairs: Vec<(&str, &str)> = study
        .chapters
        .iter()
        .map(|c| (c.name.as_str(), c.pgn.as_str()))
        .collect();
    kchess_domain::pgn::study_matches(&pairs, downloaded)
        .ok_or_else(|| CoreError::new(kchess_contracts::said::A_STUDY_CHAPTER_HOLDS_NO_GAME))
}

pub fn save_chapter(
    db: &Connection,
    into: Option<&str>,
    name: &str,
    pgn: &str,
    now: f64,
) -> Result<(StudyCommandResult, String, String)> {
    let unsaved = || CoreError::new(kchess_contracts::said::THE_STUDY_COULD_NOT_BE_SAVED);
    let Some(id) = non_empty(into) else {
        let command = StudyCommandFields::Save {
            name: name.to_string(),
            pgn: pgn.to_string(),
            id: None,
            chapter_id: None,
        };
        let result = study_command(db, &command, now, true)?;
        let id = result.id.clone().ok_or_else(unsaved)?;
        let chapter = result
            .studies
            .iter()
            .find(|study| study.id == id)
            .and_then(|study| study.chapters.first())
            .map(|chapter| chapter.id.clone())
            .ok_or_else(unsaved)?;
        return Ok((result, id, chapter));
    };
    migrate_studies(db)?;
    let original = read_study_rows(db, StudyBodies::Only(Some(id)))?;
    let mut chapter = None;
    let result = change_studies(db, original, now, true, |studies| {
        chapter = Some(studies.add_chapter(id, name, pgn)?);
        Ok(StudyCommandResult {
            id: Some(id.to_string()),
            ..StudyCommandResult::default()
        })
    })?;
    Ok((result, id.to_string(), chapter.ok_or_else(unsaved)?))
}

fn finish_studies(
    db: &Connection,
    studies: Studies,
    mut result: StudyCommandResult,
    original: &[Stored],
    incremental: bool,
) -> Result<StudyCommandResult> {
    let old: HashMap<&str, &Stored> = original.iter().map(|item| (item.id(), item)).collect();
    let changed: Vec<&Study> = studies
        .items
        .iter()
        .filter(|item| old.get(item.id()).copied() != Some(*item))
        .filter_map(Stored::study)
        .collect();
    let order: Vec<String> = studies
        .items
        .iter()
        .map(|item| item.id().to_string())
        .collect();
    let answer = |changed: Vec<&Study>, items: &[Stored]| -> Vec<Study> {
        if incremental {
            changed.into_iter().cloned().collect()
        } else {
            items.iter().filter_map(Stored::study).cloned().collect()
        }
    };
    if studies.items.as_slice() == original {
        result.studies = answer(changed, &studies.items);
        result.order = incremental.then_some(order);
        return Ok(result);
    }
    let encoded: HashMap<&str, (&Study, i64)> = studies
        .items
        .iter()
        .filter_map(Stored::study)
        .map(|study| {
            let units = utf16_len(&study_text(study)) as i64;
            (study.id.as_str(), (study, units))
        })
        .collect();
    let overhead = utf16_len("{\"version\":2,\"items\":}");
    if overhead + studies.text_size(&studies.items) > MAX_DOCUMENT {
        return Err(CoreError::new(
            kchess_contracts::said::THIS_STUDY_IS_TOO_LARGE_TO_SAVE,
        ));
    }
    let changed_ids: HashSet<&str> = changed.iter().map(|study| study.id.as_str()).collect();
    transaction(db, || {
        if read_document_text(db, STUDIES)?.is_none() {
            write_document(
                db,
                STUDIES,
                &json!({ "version": 3 }),
                &kchess_contracts::said::THE_STUDY_COULD_NOT_BE_SAVED,
            )?;
        }
        for item in original {
            if !studies.items.iter().any(|next| next.id() == item.id()) {
                db.execute("DELETE FROM studies WHERE id = ?1", params![item.id()])
                    .sql()?;
            }
        }
        for (position, item) in studies.items.iter().enumerate() {
            match encoded.get(item.id()) {
                Some((study, units)) if changed_ids.contains(item.id()) => {
                    store_study(db, study, position as i64, *units)?;
                }
                _ => {
                    db.execute(
                        "UPDATE studies SET position = ?2 WHERE id = ?1 AND position != ?2",
                        params![item.id(), position as i64],
                    )
                    .sql()?;
                }
            }
        }
        Ok(())
    })?;
    result.studies = answer(changed, &studies.items);
    result.order = incremental.then_some(order);
    Ok(result)
}

pub fn split_pgn(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let chars: Vec<char> = text.chars().collect();
    let count = chars.len();
    let mut pieces: Vec<String> = Vec::new();
    let mut start = 0;
    let mut indices = 0..count;
    let mut awaited_close: Option<char> = None;
    while let Some(index) = indices.next() {
        let at = chars[index];
        if let Some(close) = awaited_close {
            if at == '\\' && close == '"' {
                indices.next();
                continue;
            }
            if at == close {
                awaited_close = None;
            }
            if at != '\n' || awaited_close.is_some() {
                continue;
            }
        }
        match at {
            '{' => awaited_close = Some('}'),
            ';' => awaited_close = Some('\n'),
            '"' => awaited_close = Some('"'),
            _ => {}
        }
        if awaited_close.is_some() {
            continue;
        }
        if at == '\n' {
            let mut end = index + 1;
            while end < count && js::is_space(chars[end]) {
                end += 1;
            }
            if end < count && chars[end] == '[' && end - 1 > index && chars[end - 1] == '\n' {
                pieces.push(chars[start..index].iter().collect());
                start = end;
                indices = end..count;
            }
        }
    }
    pieces.push(chars[start..].iter().collect());
    pieces
        .into_iter()
        .map(|piece| js::trim(&piece).to_string())
        .filter(|piece| piece.starts_with('['))
        .collect()
}

pub fn study_name(pgn: &str) -> Option<String> {
    tag_value(pgn, "StudyName")
}

pub fn chapter_name(pgn: &str, index: usize) -> String {
    let name = tag_value(pgn, "ChapterName")
        .or_else(|| tag_value(pgn, "Event"))
        .unwrap_or_else(|| format!("Chapter {}", index + 1));
    js::slice_utf16(&name, 120).to_string()
}

pub fn tag_value(pgn: &str, name: &str) -> Option<String> {
    let prefix = format!("[{name} \"");
    pgn.lines().find_map(|line| {
        let mut chars = line.strip_prefix(&prefix)?.chars();
        let mut value = String::new();
        loop {
            match chars.next()? {
                '"' => return chars.as_str().starts_with(']').then_some(value),
                '\\' => match chars.next()? {
                    escaped @ ('"' | '\\') => value.push(escaped),
                    other => {
                        value.push('\\');
                        value.push(other);
                    }
                },
                other => value.push(other),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn database() -> Connection {
        let db = Connection::open_in_memory().expect("database");
        super::super::migrations::migrate(&db).expect("migrate");
        db
    }

    fn run(db: &Connection, command: Value) -> Result<Value> {
        let command = serde_json::from_value::<kchess_contracts::types::StudyCommand>(command)
            .expect("command")
            .into_inner();
        study_command(db, &command, 5.0, true).map(|answer| json!(answer))
    }

    fn all(db: &Connection) -> Vec<Value> {
        migrate_studies(db).expect("migrate");
        read_studies(db)
            .expect("studies")
            .into_iter()
            .map(|study| json!(study))
            .collect()
    }

    fn study(db: &Connection, id: &str) -> Value {
        all(db)
            .into_iter()
            .find(|study| study["id"] == id)
            .expect("study")
    }

    fn create(db: &Connection, name: &str, pgn: &str) -> String {
        run(db, json!({ "op": "save", "name": name, "pgn": pgn })).expect("create")["id"]
            .as_str()
            .expect("id")
            .to_string()
    }

    #[test]
    fn an_impossible_stored_size_is_damage_not_a_panic() {
        let db = database();
        let id = create(&db, "Openings", "1. e4 *");
        create(&db, "Endgames", "1. d4 *");
        for units in [-1_i64, i64::MAX] {
            db.execute(
                "UPDATE studies SET textUnits = ?1 WHERE id = ?2",
                params![units, id],
            )
            .expect("damage");
            let error = run(
                &db,
                json!({ "op": "save", "name": "Third", "pgn": "1. c4 *" }),
            )
            .expect_err("refused");
            assert_eq!(error.said, DAMAGED_STUDIES, "{units}");
        }
    }

    #[test]
    fn a_restore_whose_chapters_share_an_id_is_refused() {
        let db = database();
        let id = create(&db, "Openings", "1. e4 *");
        let mut twice = study(&db, &id);
        let chapter = twice["chapters"][0].clone();
        twice["chapters"] = json!([chapter.clone(), chapter.clone()]);
        twice["id"] = json!("restored");
        let refused = run(&db, json!({ "op": "restore", "study": twice }))
            .expect_err("a restore with one chapter id twice");
        assert_eq!(refused.message, "That study cannot be restored.");
    }

    #[test]
    fn chapters_moved_during_an_upload_keep_the_structure_changed() {
        let db = database();
        let id = create(&db, "Openings", "1. e4 *");
        let first = study(&db, &id)["chapters"][0]["id"].clone();
        let second = run(
            &db,
            json!({ "op": "duplicateChapter", "id": id, "chapterId": first }),
        )
        .expect("duplicate")["id"]
            .clone();
        let uploaded = json!([first, second]);
        let mark = |db: &Connection| {
            run(
                db,
                json!({
                    "op": "markCloud", "id": id, "account": "Alice", "remoteId": "abcdEFGH",
                    "baseline": "1. e4 *\n\n1. e4 *", "chapters": uploaded,
                }),
            )
            .expect("mark")
        };
        mark(&db);
        let changed = |db: &Connection| {
            study(db, &id)["cloud"]["structureChanged"]
                .as_bool()
                .unwrap_or(false)
        };
        assert!(!changed(&db));
        run(
            &db,
            json!({ "op": "moveChapter", "id": id, "chapterId": second, "index": 0 }),
        )
        .expect("move");
        mark(&db);
        assert!(changed(&db), "the move was forgotten");
    }

    #[test]
    fn a_study_holds_at_most_its_chapter_limit() {
        let db = database();
        let chapters: Vec<Value> = (0..MAX_CHAPTERS)
            .map(|i| json!({ "name": format!("C{i}"), "pgn": "*" }))
            .collect();
        let id = run(
            &db,
            json!({ "op": "saveChapters", "name": "Full", "chapters": chapters }),
        )
        .expect("save chapters")["id"]
            .as_str()
            .expect("id")
            .to_string();
        let first = study(&db, &id)["chapters"][0]["id"].clone();
        assert_eq!(
            run(
                &db,
                json!({ "op": "duplicateChapter", "id": id, "chapterId": first })
            )
            .expect_err("full")
            .message,
            "A study can contain up to 64 chapters."
        );
    }

    #[test]
    fn studies_are_renamed_duplicated_removed_and_restored() {
        let db = database();
        let a = create(&db, "A", "1. e4 *");
        let b = create(&db, "B", "1. d4 *");
        run(&db, json!({ "op": "rename", "id": a, "name": " Alpha " })).expect("rename");
        run(&db, json!({ "op": "rename", "id": a, "name": "" })).expect("empty rename");
        run(&db, json!({ "op": "rename", "id": "missing", "name": "X" })).expect("missing");
        assert_eq!(study(&db, &a)["name"], json!("Alpha"));

        let copy = run(&db, json!({ "op": "duplicate", "id": b })).expect("duplicate")["id"]
            .as_str()
            .expect("id")
            .to_string();
        assert_eq!(study(&db, &copy)["name"], json!("B (copy)"));
        assert_eq!(study(&db, &copy)["pgn"], json!("1. d4 *"));
        assert!(
            run(&db, json!({ "op": "duplicate", "id": "missing" }))
                .expect("missing")
                .get("id")
                .is_none()
        );

        let removed =
            run(&db, json!({ "op": "remove", "id": b })).expect("remove")["removed"].clone();
        assert_eq!(removed["name"], json!("B"));
        assert_eq!(all(&db).len(), 2);
        run(&db, json!({ "op": "restore", "study": removed })).expect("restore");
        run(&db, json!({ "op": "restore", "study": study(&db, &a) })).expect("present");
        let ids: Vec<Value> = all(&db).iter().map(|s| s["id"].clone()).collect();
        assert_eq!(ids.len(), 3);
        assert!(ids.contains(&json!(b)));

        let answer = run(&db, json!({ "op": "rename", "id": a, "name": "Again" })).expect("rename");
        assert_eq!(answer["studies"].as_array().map(Vec::len), Some(1));
        assert_eq!(answer["order"].as_array().map(Vec::len), Some(3));
        let unchanged = run(&db, json!({ "op": "rename", "id": "missing", "name": "X" }))
            .expect("a study no longer there");
        assert_eq!(unchanged["studies"], json!([]));
    }

    #[test]
    fn a_chapter_renamed_since_the_download_keeps_the_cloud_copy_beside_it() {
        let db = database();
        let pgn = "[Event \"Cloud: One\"]\n[ChapterName \"One\"]\n\n1. e4 *";
        let chapters = json!([{ "name": "One", "pgn": pgn }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let first = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline");
        let id = first["id"].as_str().expect("id").to_string();
        let again = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline unchanged");
        assert_eq!(
            again["conflict"],
            json!(false),
            "unchanged: replaced in place"
        );
        let chapter = study(&db, &id)["chapters"][0]["id"].clone();
        run(
            &db,
            json!({ "op": "renameChapter", "id": id, "chapterId": chapter, "name": "Mine" }),
        )
        .expect("rename");
        let conflict = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline after the rename");
        assert_eq!(conflict["conflict"], json!(true));
        assert_eq!(study(&db, &id)["chapters"][0]["name"], json!("Mine"));
    }

    #[test]
    fn an_offline_copy_keeps_when_lichess_said_it_changed() {
        let db = database();
        let pgn = "[Event \"Cloud: One\"]\n[ChapterName \"One\"]\n\n1. e4 *";
        let chapters = json!([{ "name": "One", "pgn": pgn }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let kept = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters,
                    "modified": 1_796_155_083_000_u64 }),
        )
        .expect("offline");
        let id = kept["id"].as_str().expect("id").to_string();
        assert_eq!(
            study(&db, &id)["cloud"]["lichessModified"],
            json!(1_796_155_083_000_f64)
        );
        run(
            &db,
            json!({ "op": "markCloud", "id": id, "account": "Alice", "remoteId": "abcdEFGH",
                    "baseline": pgn }),
        )
        .expect("mark cloud");
        assert_eq!(study(&db, &id)["cloud"].get("lichessModified"), None);
        let older = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline without a time");
        assert_eq!(older["id"].as_str(), Some(id.as_str()));
        assert_eq!(study(&db, &id)["cloud"].get("lichessModified"), None);
    }

    #[test]
    fn a_study_renamed_since_the_download_keeps_the_cloud_copy_beside_it() {
        let db = database();
        let pgn = "[Event \"Cloud: One\"]\n[StudyName \"Cloud\"]\n[ChapterName \"One\"]\n\n1. e4 *";
        let chapters = json!([{ "name": "One", "pgn": pgn }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let first = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline");
        let id = first["id"].as_str().expect("id").to_string();
        let again = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline unchanged");
        assert_eq!(
            again["conflict"],
            json!(false),
            "unchanged: replaced in place"
        );
        run(&db, json!({ "op": "rename", "id": id, "name": "Mine" })).expect("rename");
        let conflict = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline after the rename");
        assert_eq!(conflict["conflict"], json!(true));
        assert_eq!(study(&db, &id)["name"], json!("Mine"));
        let copy = conflict["id"].clone();
        let next = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline again");
        assert_eq!(
            (next["id"].clone(), next["conflict"].clone()),
            (copy, json!(false))
        );
    }

    #[test]
    fn a_cloud_copy_replaces_an_unchanged_study_and_sits_beside_a_changed_one() {
        let db = database();
        let chapters = json!([{ "name": "One", "pgn": "1. e4 *" }]);
        let remote = json!({ "id": "abcdEFGH", "name": "Cloud" });
        let first = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": chapters }),
        )
        .expect("offline");
        assert_eq!(first["conflict"], json!(false));
        let id = first["id"].as_str().expect("id").to_string();
        let stored = study(&db, &id);
        assert_eq!(stored["cloud"]["account"], json!("Alice"));
        assert_eq!(stored["cloud"]["downloadedPgn"], json!("1. e4 *"));

        let newer = json!([{ "name": "One", "pgn": "1. e4 e5 *" }]);
        let again = run(
            &db,
            json!({ "op": "offline", "account": "alice", "remote": remote, "chapters": newer }),
        )
        .expect("offline again");
        assert_eq!(
            (again["id"].as_str(), again["conflict"].clone()),
            (Some(id.as_str()), json!(false))
        );

        run(
            &db,
            json!({ "op": "save", "id": id, "name": "Cloud", "pgn": "1. d4 *" }),
        )
        .expect("edit");
        let conflict = run(
            &db,
            json!({ "op": "offline", "account": "Alice", "remote": remote, "chapters": newer }),
        )
        .expect("offline conflict");
        assert_eq!(conflict["conflict"], json!(true));
        assert_ne!(conflict["id"], json!(id));
        assert_eq!(
            study(&db, conflict["id"].as_str().expect("id"))["name"],
            json!("Cloud (cloud copy)")
        );

        let local = create(&db, "Local", "1. c4 *");
        run(
            &db,
            json!({ "op": "markCloud", "id": local, "account": "Alice", "remoteId": "wxyzWXYZ", "baseline": "1. c4 *" }),
        )
        .expect("mark");
        assert_eq!(study(&db, &local)["cloud"]["id"], json!("wxyzWXYZ"));
        run(
            &db,
            json!({ "op": "addChapter", "id": local, "name": "Two" }),
        )
        .expect("add");
        let first_chapter = study(&db, &local)["chapters"][0]["id"].clone();
        run(
            &db,
            json!({ "op": "removeChapter", "id": local, "chapterId": first_chapter }),
        )
        .expect("remove");
        assert_eq!(study(&db, &local)["cloud"]["structureChanged"], json!(true));
    }

    #[test]
    fn a_cloud_copy_belongs_to_its_account_and_cloud_study() {
        for incremental in [true, false] {
            let db = database();
            let chapters = json!([{ "name": "One", "pgn": "1. e4 *" }]);
            let download = |account: &str, remote: &str| -> String {
                let remote = json!({ "id": remote, "name": format!("{account} {remote}") });
                let command = serde_json::from_value::<kchess_contracts::types::StudyCommand>(
                    json!({ "op": "offline", "account": account, "remote": remote, "chapters": chapters }),
                )
                .expect("command")
                .into_inner();
                study_command(&db, &command, 5.0, incremental)
                    .expect("offline")
                    .id
                    .expect("id")
            };
            let first = download("Alice", "abcdEFGH");
            let other_study = download("Alice", "wxyzWXYZ");
            let other_account = download("Bob", "abcdEFGH");
            assert_ne!(other_study, first, "{incremental}");
            assert_ne!(other_account, first, "{incremental}");
            assert_ne!(other_account, other_study, "{incremental}");
            let mut names: Vec<Value> = all(&db).iter().map(|s| s["name"].clone()).collect();
            names.sort_by_key(|name| name.to_string());
            assert_eq!(
                names,
                [
                    json!("Alice abcdEFGH"),
                    json!("Alice wxyzWXYZ"),
                    json!("Bob abcdEFGH")
                ],
                "{incremental}"
            );
        }
    }

    fn stored_units(db: &Connection, id: &str) -> usize {
        db.query_row(
            "SELECT textUnits FROM studies WHERE id = ?1",
            params![id],
            |row| row.get::<_, i64>(0),
        )
        .expect("units") as usize
    }

    fn set_stored_units(db: &Connection, id: &str, units: usize) {
        db.execute(
            "UPDATE studies SET textUnits = ?1 WHERE id = ?2",
            params![units as i64, id],
        )
        .expect("size");
    }

    #[test]
    fn the_library_fills_its_document_to_the_last_unit() {
        let db = database();
        let big = create(&db, "Big", "1. e4 *");
        let small = create(&db, "Small", "1. d4 *");
        let spares = [
            create(&db, "Spare", "1. c4 *"),
            create(&db, "Other spare", "1. b3 *"),
        ];
        let overhead = utf16_len("{\"version\":2,\"items\":}");
        for (index, (past, kept)) in [(0, true), (1, false)].into_iter().enumerate() {
            let left: Vec<&String> = std::iter::once(&small)
                .chain(spares.iter().skip(index + 1))
                .collect();
            let others: usize = left.iter().map(|id| stored_units(&db, id)).sum();
            let size = MAX_DOCUMENT - overhead - (2 + left.len()) - others + past;
            set_stored_units(&db, &big, size);
            let answer = run(&db, json!({ "op": "remove", "id": spares[index] }));
            match answer {
                Ok(_) => assert!(kept, "{size} units are past the document"),
                Err(cause) => {
                    assert!(!kept, "{size} units fit: {}", cause.message);
                    assert_eq!(
                        cause.message,
                        "This study is too large to save automatically. Export a PGN copy."
                    );
                }
            }
        }
    }

    #[test]
    fn a_cloud_link_meets_the_librarys_own_limit_and_keeps_its_place() {
        let db = database();
        let big = create(&db, "Big", "1. e4 *");
        let small = create(&db, "Small", "1. d4 *");
        let link = |baseline: &str| {
            run(
                &db,
                json!({ "op": "markCloud", "id": big, "account": "Alice", "remoteId": "wxyzWXYZ", "baseline": baseline }),
            )
        };
        link("1. e4 *").expect("link");
        let order: Vec<String> = all(&db)
            .iter()
            .map(|study| study["id"].as_str().expect("id").to_string())
            .collect();
        assert_eq!(order, [small.clone(), big.clone()]);
        assert_eq!(study(&db, &big)["cloud"]["id"], "wxyzWXYZ");

        set_stored_units(
            &db,
            &small,
            STUDY_LIBRARY_MAX_TEXT - stored_units(&db, &big),
        );
        let refused = link("1. e4 e5 *").expect_err("past the library's limit");
        assert_eq!(
            refused.message,
            "The study library is full. Export and remove a study before saving another."
        );
        assert_eq!(study(&db, &big)["cloud"]["downloadedPgn"], "1. e4 *");
    }

    #[derive(Clone, Debug)]
    struct Model {
        id: Option<String>,
        name: String,
        chapters: Vec<ModelChapter>,
    }

    #[derive(Clone, Debug)]
    struct ModelChapter {
        id: Option<String>,
        name: String,
        pgn: String,
    }

    impl ModelChapter {
        fn new(name: String, pgn: &str) -> ModelChapter {
            ModelChapter {
                id: None,
                name,
                pgn: pgn.to_string(),
            }
        }

        fn id(&self) -> &str {
            self.id.as_deref().expect("a chapter the store has saved")
        }
    }

    impl Model {
        fn id(&self) -> &str {
            self.id.as_deref().expect("a study the store has saved")
        }
    }

    enum Expected {
        Library(Vec<Model>),
        Refused,
    }

    fn copy_name(name: &str) -> String {
        format!("{} (copy)", name.chars().take(113).collect::<String>())
    }

    fn changed(mut library: Vec<Model>, index: usize, study: Model) -> Expected {
        library.remove(index);
        library.insert(0, study);
        Expected::Library(library)
    }

    fn next_command(
        rng: &mut kchess_testkit::random::Rng,
        step: usize,
        library: &[Model],
        removed: &[ModelChapter],
    ) -> (Value, Expected) {
        const PGNS: [&str; 4] = ["*", "1. e4 *", "1. d4 d5 *", "1. e4 e5 2. Nf3 *"];
        let pgn = *rng.pick(&PGNS).expect("a game");
        let kind = if library.is_empty() { 0 } else { rng.below(11) };
        if kind == 0 || (kind == 9 && library.len() >= 6) {
            let name = format!("Study {step}");
            let mut next = library.to_vec();
            next.insert(
                0,
                Model {
                    id: None,
                    name: name.clone(),
                    chapters: vec![ModelChapter::new(name.clone(), pgn)],
                },
            );
            let command = json!({ "op": "save", "name": name, "pgn": pgn });
            return (command, Expected::Library(next));
        }
        let at = rng.below(library.len());
        let mut study = library[at].clone();
        let id = study.id().to_string();
        let count = study.chapters.len();
        let place = rng.below(count);
        let missing = rng.chance(10);
        let chapter_id = if missing {
            "missing".to_string()
        } else {
            study.chapters[place].id().to_string()
        };
        let library = library.to_vec();
        match kind {
            1 => {
                let target = if rng.chance(30) {
                    None
                } else {
                    Some(chapter_id)
                };
                let mut command = json!({ "op": "save", "id": id, "name": study.name, "pgn": pgn });
                if let Some(target) = &target {
                    command["chapterId"] = json!(target);
                }
                if missing && target.is_some() {
                    return (command, Expected::Refused);
                }
                study.chapters[if target.is_some() { place } else { 0 }].pgn = pgn.to_string();
                (command, changed(library, at, study))
            }
            2 => {
                let name = format!("Chapter {step}");
                study.chapters.push(ModelChapter::new(name.clone(), "*"));
                let command = json!({ "op": "addChapter", "id": id, "name": name });
                (command, changed(library, at, study))
            }
            3 => {
                let blank = rng.chance(15);
                let name = if blank {
                    "  ".to_string()
                } else {
                    format!("Renamed {step}")
                };
                let command = json!({ "op": "renameChapter", "id": id, "chapterId": chapter_id, "name": name });
                if blank {
                    return (command, Expected::Library(library));
                }
                if !missing {
                    study.chapters[place].name = name;
                }
                (command, changed(library, at, study))
            }
            4 => {
                let command =
                    json!({ "op": "duplicateChapter", "id": id, "chapterId": chapter_id });
                if missing || count >= MAX_CHAPTERS {
                    return (command, Expected::Refused);
                }
                let original = study.chapters[place].clone();
                study
                    .chapters
                    .push(ModelChapter::new(copy_name(&original.name), &original.pgn));
                (command, changed(library, at, study))
            }
            5 => {
                let command = json!({ "op": "removeChapter", "id": id, "chapterId": chapter_id });
                if missing || count == 1 {
                    return (command, Expected::Refused);
                }
                study.chapters.remove(place);
                (command, changed(library, at, study))
            }
            6 => {
                let index = rng.below(count + 2);
                let command = json!({ "op": "moveChapter", "id": id, "chapterId": chapter_id, "index": index });
                if missing {
                    return (command, Expected::Refused);
                }
                let to = index.min(count - 1);
                if to == place {
                    return (command, Expected::Library(library));
                }
                let moved = study.chapters.remove(place);
                study.chapters.insert(to, moved);
                (command, changed(library, at, study))
            }
            7 if !removed.is_empty() => {
                let chapter = rng.pick(removed).expect("a removed chapter").clone();
                let index = rng.below(count + 2);
                let command = json!({
                    "op": "restoreChapter",
                    "id": id,
                    "chapter": { "id": chapter.id(), "name": chapter.name, "pgn": chapter.pgn },
                    "index": index,
                });
                if study.chapters.iter().any(|c| c.id == chapter.id) {
                    return (command, Expected::Library(library));
                }
                if count >= MAX_CHAPTERS {
                    return (command, Expected::Refused);
                }
                study.chapters.insert(index.min(count), chapter);
                (command, changed(library, at, study))
            }
            8 => {
                let blank = rng.chance(15);
                let name = if blank {
                    "  ".to_string()
                } else {
                    format!("Named {step}")
                };
                let command = json!({ "op": "rename", "id": id, "name": name });
                if blank {
                    return (command, Expected::Library(library));
                }
                study.name = name;
                (command, changed(library, at, study))
            }
            9 => {
                let copy = Model {
                    id: None,
                    name: copy_name(&study.name),
                    chapters: study
                        .chapters
                        .iter()
                        .map(|c| ModelChapter::new(c.name.clone(), &c.pgn))
                        .collect(),
                };
                let mut next = library;
                next.insert(0, copy);
                (
                    json!({ "op": "duplicate", "id": id }),
                    Expected::Library(next),
                )
            }
            _ => {
                let mut next = library;
                next.remove(at);
                (json!({ "op": "remove", "id": id }), Expected::Library(next))
            }
        }
    }

    fn compare(db: &Connection, context: &str, expected: &mut [Model]) {
        let stored = all(db);
        let names: Vec<&str> = stored.iter().filter_map(|s| s["name"].as_str()).collect();
        let wanted: Vec<&str> = expected.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, wanted, "{context}: the studies in order");
        for (study, model) in stored.iter().zip(expected.iter_mut()) {
            let id = study["id"].as_str().expect("id").to_string();
            assert_eq!(*model.id.get_or_insert(id.clone()), id, "{context}");
            let chapters = study["chapters"].as_array().expect("chapters");
            assert_eq!(
                chapters.len(),
                model.chapters.len(),
                "{context}: {}",
                model.name
            );
            for (chapter, model) in chapters.iter().zip(model.chapters.iter_mut()) {
                let chapter_id = chapter["id"].as_str().expect("chapter id").to_string();
                assert_eq!(
                    *model.id.get_or_insert(chapter_id.clone()),
                    chapter_id,
                    "{context}"
                );
                assert_eq!(chapter["name"], model.name, "{context}");
                assert_eq!(chapter["pgn"], model.pgn, "{context}");
            }
            assert_eq!(
                study["pgn"], model.chapters[0].pgn,
                "{context}: its first game"
            );
            let rows: Vec<(String, i64)> = db
                .prepare(
                    "SELECT id, position FROM study_chapters WHERE study = ?1 ORDER BY position",
                )
                .expect("rows")
                .query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))
                .expect("rows")
                .collect::<std::result::Result<_, _>>()
                .expect("rows");
            let places: Vec<(String, i64)> = (0_i64..)
                .zip(&model.chapters)
                .map(|(place, chapter)| (chapter.id().to_string(), place))
                .collect();
            assert_eq!(rows, places, "{context}: the chapter rows");
        }
        let orphans: i64 = db
            .query_row(
                "SELECT count(*) FROM study_chapters WHERE study NOT IN (SELECT id FROM studies)",
                [],
                |row| row.get(0),
            )
            .expect("orphans");
        assert_eq!(orphans, 0, "{context}: rows of a removed study's chapters");
    }

    #[test]
    fn random_commands_leave_the_library_its_model_expects() {
        kchess_testkit::random::check(16, |rng| {
            let db = database();
            let mut library: Vec<Model> = Vec::new();
            let mut removed: Vec<ModelChapter> = Vec::new();
            for step in 0..80 {
                let (command, expected) = next_command(rng, step, &library, &removed);
                let context = format!("step {step}, {command}");
                let answer = run(&db, command.clone());
                let mut next = match expected {
                    Expected::Refused => {
                        assert!(answer.is_err(), "{context}: refused");
                        library.clone()
                    }
                    Expected::Library(next) => {
                        if let Err(cause) = answer {
                            panic!("{context}: {}", cause.message);
                        }
                        next
                    }
                };
                compare(&db, &context, &mut next);
                if command["op"] == "removeChapter" {
                    let chapter = command["chapterId"].as_str();
                    removed.extend(
                        library
                            .iter()
                            .flat_map(|study| &study.chapters)
                            .filter(|c| c.id.as_deref() == chapter)
                            .cloned(),
                    );
                }
                library = next;
            }
        });
    }
}
