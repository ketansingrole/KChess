use kchess_contracts::types::{
    Drill, JoinedTournament, Library, PlayedGame, RepertoireMisses, RepertoireSchedule,
    SessionDocument, SessionKind, Sessions, Study,
};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::sync::Arc;

use super::StoreContext;
use super::documents::{
    DAMAGED_STUDIES, damaged_studies, decode_archived_game_text, decode_mistakes_text, parse_text,
    read_document, read_document_text, stored_studies, write_document,
};
use super::library::{JOINED, MISSES, MISTAKES, SCHEDULE, STUDIES};
use super::sql::{Sql as _, transaction};
use super::studies::{Stored, study_text};
use crate::host::{Host, Level};
use kchess_contracts::error::Result;
use kchess_domain::js::utf16_len;
use kchess_domain::library::MAX_STUDIES;

pub fn migrate_studies(db: &Connection) -> Result<()> {
    let Some(body) = read_document_text(db, STUDIES)? else {
        return Ok(());
    };
    let migrated = parse_text(&body).and_then(|doc| super::documents::version(&doc)) == Some(3.0);
    if migrated {
        return Ok(());
    }
    let items = stored_studies(&body)?;
    let work = || {
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM studies", [], |row| row.get(0))
            .sql()?;
        if count != 0 {
            return Err(damaged_studies());
        }
        for (position, study) in items.iter().enumerate() {
            let units = utf16_len(&study_text(study)) as i64;
            super::studies::store_study(db, study, position as i64, units)?;
        }
        write_document(
            db,
            STUDIES,
            &json!({ "version": 3 }),
            &kchess_contracts::said::THE_STUDY_COULD_NOT_BE_SAVED,
        )?;
        Ok(())
    };
    if db.is_autocommit() {
        transaction(db, work)
    } else {
        work()
    }
}

pub(crate) fn read_studies(db: &Connection) -> Result<Vec<Study>> {
    migrate_studies(db)?;
    Ok(read_study_rows(db, StudyBodies::All)?
        .into_iter()
        .filter_map(Stored::into_study)
        .collect())
}

pub enum StudyBodies<'a> {
    All,
    Only(Option<&'a str>),
}

pub fn read_study_rows(db: &Connection, bodies: StudyBodies) -> Result<Vec<Stored>> {
    let (all, target) = match bodies {
        StudyBodies::All => (true, None),
        StudyBodies::Only(target) => (false, target),
    };
    let mut statement = db
        .prepare(
            "SELECT id, CASE WHEN ?1 OR id = ?2 THEN body ELSE NULL END FROM studies
             ORDER BY position",
        )
        .sql()?;
    let rows = statement
        .query_map(params![all, target], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })
        .sql()?;
    let mut items = Vec::new();
    for row in rows {
        let (id, body) = row.sql()?;
        items.push(match body {
            Some(body) => Stored::Read(decode_study_row(db, &id, &body)?),
            None => Stored::Unread(id),
        });
    }
    if items.len() > MAX_STUDIES {
        return Err(damaged_studies());
    }
    Ok(items)
}

fn decode_study_row(db: &Connection, id: &str, body: &str) -> Result<Study> {
    let damaged = || damaged_studies();
    let mut raw = parse_text(body).ok_or_else(damaged)?;
    if let Some(fields) = raw.as_object_mut()
        && !fields.contains_key("chapters")
    {
        let mut statement = db
            .prepare_cached("SELECT body FROM study_chapters WHERE study = ?1 ORDER BY position")
            .sql()?;
        let chapters = statement
            .query_map(params![id], |row| row.get::<_, String>(0))
            .sql()?
            .map(|chapter| {
                let chapter = chapter.sql()?;
                parse_text(&chapter).ok_or_else(damaged)
            })
            .collect::<Result<Vec<Value>>>()?;
        fields.insert("chapters".into(), Value::Array(chapters));
    }
    let study = kchess_domain::library::decode_study(&raw).ok_or_else(damaged)?;
    if study.id != id {
        return Err(damaged());
    }
    Ok(study)
}

pub fn read_mistakes(db: &Connection) -> Result<Vec<Drill>> {
    Ok(read_document_text(db, MISTAKES)?
        .and_then(|body| decode_mistakes_text(&body))
        .unwrap_or_default())
}

pub(crate) fn read_misses(host: &dyn Host, db: &Connection) -> Result<RepertoireMisses> {
    let raw = read_document(host, db, MISSES)?.unwrap_or(Value::Null);
    Ok(kchess_domain::misc::documents::decode_repertoire_misses(
        &raw,
    ))
}

pub(crate) fn read_schedule_lines(host: &dyn Host, db: &Connection) -> Result<RepertoireSchedule> {
    let raw = read_document(host, db, SCHEDULE)?.unwrap_or(Value::Null);
    Ok(kchess_domain::training::repetition::decode_schedule(&raw))
}

pub(crate) fn read_joined(host: &dyn Host, db: &Connection) -> Result<Vec<JoinedTournament>> {
    let raw = read_document(host, db, JOINED)?.unwrap_or(Value::Null);
    Ok(kchess_domain::misc::documents::decode_joined_tournaments(
        &raw,
    ))
}

pub fn read_session(
    host: &dyn Host,
    db: &Connection,
    kind: SessionKind,
) -> Result<Option<SessionDocument>> {
    let stored = read_document(host, db, &super::library::session_key(kind))?;
    Ok(stored.and_then(|stored| SessionDocument::from_stored(kind, &stored)))
}

pub(crate) fn read_games(host: &dyn Host, db: &Connection) -> Result<Vec<PlayedGame>> {
    let mut statement = db
        .prepare("SELECT id, body FROM archived_games ORDER BY seq DESC")
        .sql()?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .sql()?;
    let mut games = Vec::new();
    for row in rows {
        let (id, body) = row.sql()?;
        match decode_archived_game_text(&body) {
            Some(game) => games.push(game),
            None => host.log(
                Level::Debug,
                "library",
                &format!("Skipped an archived game that does not replay: id={id}"),
            ),
        }
    }
    Ok(games)
}

pub fn cached_library(ctx: &StoreContext, now: f64) -> Result<Library> {
    let mut snapshot = with_library(ctx, Library::clone)?;
    snapshot
        .joined_tournaments
        .retain(|entry| entry.until > now);
    Ok(snapshot)
}

pub fn with_library<T>(ctx: &StoreContext, work: impl FnOnce(&Library) -> T) -> Result<T> {
    let snapshot = match ctx.cache.library(ctx.db) {
        Some(snapshot) => snapshot,
        None => {
            let snapshot = Arc::new(library(ctx.host, ctx.db, f64::NEG_INFINITY)?);
            ctx.cache.remember_library(ctx.db, Arc::clone(&snapshot));
            snapshot
        }
    };
    Ok(work(&snapshot))
}

pub fn library(host: &dyn Host, db: &Connection, now: f64) -> Result<Library> {
    let mut sessions = Sessions::default();
    for &kind in SessionKind::ALL {
        if let Some(session) = read_session(host, db, kind)? {
            sessions.insert(kind, session);
        }
    }
    let mut joined = read_joined(host, db)?;
    joined.retain(|entry| entry.until > now);
    let (studies, study_error) = match read_studies(db) {
        Ok(studies) => (studies, None),
        Err(error) if error.kind == Some(kchess_contracts::ErrorKind::Damaged) => {
            host.log(Level::Warn, "library", &DAMAGED_STUDIES.to_string());
            (Vec::new(), Some(error.said))
        }
        Err(error) => return Err(error),
    };
    Ok(Library {
        studies,
        games: read_games(host, db)?,
        mistakes: read_mistakes(db)?,
        sessions,
        joined_tournaments: joined,
        repertoire_misses: read_misses(host, db)?,
        repertoire_schedule: read_schedule_lines(host, db)?,
        study_error,
    })
}
